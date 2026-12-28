//! Turns everything that plays into what comes out of the speakers.

use crate::engine::{Command, Meter};
use crate::filter::{Filter, Tuning, one_pole};
use crate::reverb::Reverb;
use crate::space::{LONGEST_DELAY, Listener, Place};
use crate::{BUSES, RATE};
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::Instant;

/// Sounds at the same time. More push out the quietest one that does not loop. If all of them do, the
/// new one is not played.
const VOICES: usize = 96;
/// Samples between updates of everything that changes slowly.
const CHUNK: usize = 128;
/// Long enough for the delay between the ears.
const LINE: usize = 64;
/// How quickly volumes follow, in seconds. Slow enough not to click.
const GLIDE: f32 = 0.015;
/// Voices quieter than this that are meant to end are over.
const SILENT: f32 = 1e-4;
/// The loudest sample that comes out.
const CEILING: f32 = 0.92;
/// How fast the limiter lets go again, in seconds.
const RELEASE: f32 = 0.25;

/// A sound. The samples stay in memory for as long as the program runs, so that the mixer never has
/// to free them.
#[derive(Clone, Copy, Debug)]
pub struct Clip {
    pub samples: &'static [f32],
    /// Whether it starts over at its end.
    pub looped: bool,
}

/// How a clip is played. All of it may change while it does.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Params {
    pub place: Place,
    pub gain: f32,
    /// 1 is the original, 2 an octave above.
    pub pitch: f32,
    /// Higher sounds than this do not get through, in hertz.
    pub cutoff: f32,
    /// How much of it echoes, where there is an echo.
    pub echo: f32,
    /// Which group it belongs to.
    pub bus: usize,
    /// Leaves out the filter over the whole world.
    pub direct: bool,
}

impl Default for Params {
    fn default() -> Self {
        Self {
            place: Place::Here,
            gain: 1.0,
            pitch: 1.0,
            cutoff: 20_000.0,
            echo: 1.0,
            bus: 0,
            direct: false,
        }
    }
}

/// What applies to all sounds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Scene {
    pub listener: Listener,
    pub volume: f32,
    pub buses: [f32; BUSES],
    /// Higher sounds than this do not get through, in hertz. For being under water.
    pub cutoff: f32,
    /// How loud echoes are, and how many seconds they take to fade.
    pub echo: f32,
    pub echo_seconds: f32,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            listener: Listener::default(),
            volume: 1.0,
            buses: [1.0; BUSES],
            cutoff: 20_000.0,
            echo: 0.0,
            echo_seconds: 1.0,
        }
    }
}

struct Voice {
    key: u64,
    clip: Clip,
    position: f64,
    params: Params,
    /// `None` until it is asked to stop. Then, the share of its volume it keeps per second.
    ending: Option<f32>,
    fade: f32,
    /// Where the smoothed values are: for each ear its gain, delay in samples, and shade.
    ears: [[f32; 3]; 2],
    dull: f32,
    low: [f32; 2],
    shaded: [f32; 2],
    line: [f32; LINE],
    head: usize,
}

impl Voice {
    /// What the smoothed values should be.
    fn goal(&self, scene: &Scene) -> ([[f32; 3]; 2], f32) {
        let ears = self.params.place.ears(&scene.listener);
        let gain = self.params.gain * scene.buses[self.params.bus] * self.fade;
        let ears = ears.map(|ear| [ear.gain * gain, ear.delay * RATE, one_pole(ear.shade)]);
        (ears, one_pole(self.params.cutoff))
    }

    /// After something went wrong: forgets all it remembers, and fades in again. Numbers that
    /// cannot be played make way for silence until the game sends others.
    fn start_over(&mut self, scene: &Scene) {
        if !self.position.is_finite() {
            self.position = 0.0;
        }
        let (ears, dull) = self.goal(scene);
        let is_finite = ears.iter().flatten().all(|x| x.is_finite())
            && [dull, self.params.pitch, self.params.echo]
                .iter()
                .all(|x| x.is_finite());
        if !is_finite {
            self.params = Params {
                gain: 0.0,
                bus: self.params.bus,
                direct: self.params.direct,
                ..Params::default()
            };
        }
        (self.ears, self.dull) = self.goal(scene);
        self.ears.iter_mut().for_each(|ear| ear[0] = 0.0);
        (self.low, self.shaded, self.line) = ([0.0; 2], [0.0; 2], [0.0; LINE]);
    }

    /// Adds up to [`CHUNK`] samples. Returns whether there is more to come.
    fn mix(&mut self, scene: &Scene, world: &mut [Frame], direct: &mut [Frame]) -> bool {
        let frames = world.len();
        if let Some(keep) = self.ending {
            self.fade *= keep.powf(frames as f32 / RATE);
        }
        let (goal, dull) = self.goal(scene);
        let share = 1.0 - (-(frames as f32) / (RATE * GLIDE)).exp();
        let per_sample = share / frames as f32;
        let steps: [[f32; 3]; 2] = std::array::from_fn(|side| {
            std::array::from_fn(|i| (goal[side][i] - self.ears[side][i]) * per_sample)
        });
        let dull_step = (dull - self.dull) * per_sample;
        let pitch = f64::from(self.params.pitch.clamp(0.1, 8.0));
        let samples = self.clip.samples;
        let length = samples.len();
        let target = if self.params.direct { direct } else { world };
        let mut goes_on = true;
        for frame in target {
            let index = self.position as usize;
            let part = (self.position - index as f64) as f32;
            let next = match index + 1 {
                next if next < length => samples[next],
                _ if self.clip.looped => samples[0],
                _ => 0.0,
            };
            let x = samples[index] + (next - samples[index]) * part;
            self.position += pitch;
            if self.position >= length as f64 {
                if !self.clip.looped {
                    goes_on = false;
                    self.position = 0.0;
                }
                self.position %= length as f64;
            }

            self.dull += dull_step;
            self.low[0] += (x - self.low[0]) * self.dull;
            self.low[1] += (self.low[0] - self.low[1]) * self.dull;
            self.head = (self.head + 1) % LINE;
            self.line[self.head] = self.low[1];
            for side in 0..2 {
                let ear = &mut self.ears[side];
                for (value, step) in ear.iter_mut().zip(steps[side]) {
                    *value += step;
                }
                let [gain, delay, shade] = *ear;
                let whole = delay as usize;
                let part = delay - whole as f32;
                let at = |back: usize| self.line[(self.head + LINE - back) % LINE];
                let heard = at(whole) + (at(whole + 1) - at(whole)) * part;
                self.shaded[side] += (heard - self.shaded[side]) * shade;
                let out = self.shaded[side] * gain;
                frame.sides[side] += out;
                frame.echo += out * self.params.echo;
            }
            if !goes_on {
                break;
            }
        }
        goes_on && !(self.ending.is_some() && self.fade < SILENT)
    }
}

#[derive(Clone, Copy, Default)]
struct Frame {
    sides: [f32; 2],
    echo: f32,
}

/// Plays all sounds. Lives on the thread of the sound device, or in a test.
pub struct Mixer {
    commands: Receiver<Command>,
    meter: Arc<Meter>,
    voices: Vec<Voice>,
    scene: Scene,
    reverb: Reverb,
    /// Two in a row for each ear, for being under water, and how far their frequency has come.
    filters: [[Filter; 2]; 2],
    cutoff: f32,
    echo: f32,
    volume: f32,
    limit: f32,
}

impl Mixer {
    pub(crate) fn new(commands: Receiver<Command>, meter: Arc<Meter>) -> Self {
        let scene = Scene::default();
        let mut reverb = Reverb::new();
        reverb.set_seconds(scene.echo_seconds);
        Self {
            commands,
            meter,
            voices: Vec::with_capacity(VOICES),
            scene,
            reverb,
            filters: Default::default(),
            cutoff: scene.cutoff,
            echo: scene.echo,
            volume: scene.volume,
            limit: 1.0,
        }
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Play {
                key,
                clip,
                params,
                start,
            } => {
                if self.voices.len() == VOICES {
                    let loud = |voice: &Voice| voice.ears[0][0] + voice.ears[1][0];
                    let quietest = self
                        .voices
                        .iter()
                        .enumerate()
                        .filter(|(_, v)| !v.clip.looped);
                    let quietest = quietest.min_by(|a, b| loud(a.1).total_cmp(&loud(b.1)));
                    match quietest.map(|(i, _)| i) {
                        Some(i) => drop(self.voices.swap_remove(i)),
                        None => return,
                    }
                }
                let mut voice = Voice {
                    key,
                    clip,
                    position: f64::from(start.clamp(0.0, 0.999)) * clip.samples.len() as f64,
                    params,
                    ending: None,
                    fade: 1.0,
                    ears: [[0.0; 3]; 2],
                    dull: 0.0,
                    low: [0.0; 2],
                    shaded: [0.0; 2],
                    line: [0.0; LINE],
                    head: 0,
                };
                (voice.ears, voice.dull) = voice.goal(&self.scene);
                if clip.looped {
                    // Loops fade in. Others keep their first moment.
                    voice.ears.iter_mut().for_each(|ear| ear[0] = 0.0);
                }
                self.voices.push(voice);
            }
            Command::Set { key, params } => {
                if let Some(voice) = self.voices.iter_mut().find(|v| v.key == key) {
                    voice.params = params;
                }
            }
            Command::Stop { key, seconds } => {
                if let Some(voice) = self.voices.iter_mut().find(|v| v.key == key) {
                    // 60 dB quieter after that time.
                    voice.ending = Some(0.001f32.powf(1.0 / seconds.max(0.005)));
                }
            }
            Command::Scene(scene) => {
                if scene.echo_seconds != self.scene.echo_seconds {
                    self.reverb.set_seconds(scene.echo_seconds);
                }
                self.scene = scene;
            }
        }
    }

    /// Fills a buffer with the next moments of sound.
    pub fn render(&mut self, out: &mut [[f32; 2]]) {
        let start = Instant::now();
        while let Ok(command) = self.commands.try_recv() {
            self.obey(command);
        }
        let mut peaks = [0.0f32; 2];
        for out in out.chunks_mut(CHUNK) {
            self.render_chunk(out);
            for frame in &*out {
                for (peak, x) in peaks.iter_mut().zip(frame) {
                    *peak = peak.max(x.abs());
                }
            }
        }
        let seconds = out.len() as f32 / RATE;
        let load = start.elapsed().as_secs_f32() / seconds.max(1e-6);
        self.meter
            .record(peaks, self.voices.len(), load, self.limit);
    }

    fn render_chunk(&mut self, out: &mut [[f32; 2]]) {
        debug_assert!(LONGEST_DELAY * RATE + 2.0 < LINE as f32);
        let mut world = [Frame::default(); CHUNK];
        let mut direct = [Frame::default(); CHUNK];
        let (world, direct) = (&mut world[..out.len()], &mut direct[..out.len()]);
        let mut i = 0;
        while i < self.voices.len() {
            if self.voices[i].mix(&self.scene, world, direct) {
                i += 1;
            } else {
                self.voices.swap_remove(i);
            }
        }

        let seconds = out.len() as f32 / RATE;
        let share = 1.0 - (-seconds / 0.05).exp();
        // Pitch is heard in steps of octaves, so filters move in those, too.
        self.cutoff *= (self.scene.cutoff / self.cutoff).powf(share);
        let tuning = Tuning::new(self.cutoff, 0.6);
        let echo_step = (self.scene.echo - self.echo) * share / out.len() as f32;
        let volume_step = (self.scene.volume - self.volume) * share / out.len() as f32;
        let release = 1.0 - (-1.0 / (RATE * RELEASE)).exp();
        for ((out, world), direct) in out.iter_mut().zip(world).zip(direct) {
            self.echo += echo_step;
            self.volume += volume_step;
            let echoes = self.reverb.process(world.echo + direct.echo);
            let sides: [f32; 2] = std::array::from_fn(|side| {
                let [first, second] = &mut self.filters[side];
                let x = world.sides[side] + echoes[side] * self.echo;
                let x = second.low(first.low(x, &tuning), &tuning);
                (x + direct.sides[side]) * self.volume
            });
            let peak = sides[0].abs().max(sides[1].abs());
            self.limit += (1.0 - self.limit) * release;
            if peak * self.limit > CEILING {
                self.limit = CEILING / peak;
            }
            *out = sides.map(|x| x * self.limit);
        }
        // Should something ever go wrong, be quiet for a moment, not forever.
        if out.iter().flatten().any(|x| !x.is_finite()) {
            out.fill([0.0; 2]);
            self.filters = Default::default();
            self.reverb.clear();
            // Whoever plays a loop still holds its key, and only tells it how to sound.
            self.voices.retain(|voice| voice.clip.looped);
            for voice in &mut self.voices {
                voice.start_over(&self.scene);
            }
            let start = Scene::default();
            (self.cutoff, self.echo, self.volume) = (start.cutoff, start.echo, start.volume);
            self.limit = 1.0;
        }
    }
}
