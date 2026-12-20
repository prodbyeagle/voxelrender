//! The side of the engine that the game sees.

use crate::mixer::{Clip, Mixer, Params, Scene};
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};

/// Messages that may wait for the mixer. With more, sounds are left out.
const QUEUE: usize = 4096;

/// A sound that plays. Nothing happens if it is over by the time it is used.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key(u64);

pub(crate) enum Command {
    Play {
        key: u64,
        clip: Clip,
        params: Params,
        start: f32,
    },
    Set {
        key: u64,
        params: Params,
    },
    Stop {
        key: u64,
        seconds: f32,
    },
    Scene(Scene),
}

/// Numbers that the mixer leaves for the game.
#[derive(Default)]
pub(crate) struct Meter {
    peaks: [AtomicU32; 2],
    voices: AtomicU32,
    load: AtomicU32,
    limit: AtomicU32,
    late: AtomicU32,
}

impl Meter {
    pub fn record(&self, peaks: [f32; 2], voices: usize, load: f32, limit: f32) {
        // The bits of positive numbers are in the same order as the numbers.
        for (stored, peak) in self.peaks.iter().zip(peaks) {
            stored.fetch_max(peak.to_bits(), Relaxed);
        }
        self.voices.store(voices as u32, Relaxed);
        self.load.fetch_max(load.to_bits(), Relaxed);
        self.limit.store(limit.to_bits(), Relaxed);
        self.late.fetch_add(u32::from(load > 1.0), Relaxed);
    }
}

/// What the mixer is doing.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Levels {
    /// The loudest samples since the last look, left and right, up to 1.
    pub peaks: [f32; 2],
    pub voices: usize,
    /// The largest share of the available time that mixing took since the last look.
    pub load: f32,
    /// How much the limiter turns everything down. 1 is not at all.
    pub limit: f32,
    /// How many times mixing took too long, which can be heard as a gap.
    pub late: u32,
}

/// Plays sounds. Never waits for the mixer.
pub struct Engine {
    commands: SyncSender<Command>,
    meter: Arc<Meter>,
    next: u64,
    /// The sound output stops when this is dropped.
    _running: Option<Sender<()>>,
}

impl Engine {
    /// An engine, and the mixer that does what it says.
    pub fn new() -> (Self, Mixer) {
        let (commands, receiver) = sync_channel(QUEUE);
        let meter = Arc::new(Meter::default());
        let engine = Self {
            commands,
            meter: meter.clone(),
            next: 0,
            _running: None,
        };
        (engine, Mixer::new(receiver, meter))
    }

    /// An engine that plays through the speakers. Returns right away, as the device may take its
    /// time. If there is none, the receiver says why, and sounds go nowhere.
    pub fn with_output() -> (Self, Receiver<String>) {
        let (mut engine, mut mixer) = Self::new();
        let (running, stopped) = channel::<()>();
        let (report, problem) = channel();
        engine._running = Some(running);
        std::thread::spawn(move || {
            match brick_sys::audio::Output::open(move |out| mixer.render(out)) {
                // Keeps the output until the engine is gone.
                Ok(_output) => drop(stopped.recv()),
                Err(e) => drop(report.send(e)),
            }
        });
        (engine, problem)
    }

    /// Starts a clip, `start` of the way into it. Returns `None` if the mixer cannot keep up.
    pub fn play_from(&mut self, clip: Clip, params: Params, start: f32) -> Option<Key> {
        if clip.samples.is_empty() {
            return None;
        }
        self.next += 1;
        let key = self.next;
        let play = Command::Play {
            key,
            clip,
            params,
            start,
        };
        self.commands.try_send(play).ok().map(|()| Key(key))
    }

    pub fn play(&mut self, clip: Clip, params: Params) -> Option<Key> {
        self.play_from(clip, params, 0.0)
    }

    pub fn set(&mut self, Key(key): Key, params: Params) {
        // If the queue is full, the next frame tries again.
        let _ = self.commands.try_send(Command::Set { key, params });
    }

    /// Fades a sound out over some seconds. Returns whether the mixer will do so.
    pub fn stop(&mut self, Key(key): Key, seconds: f32) -> bool {
        let stop = Command::Stop { key, seconds };
        self.commands.try_send(stop).is_ok()
    }

    pub fn set_scene(&mut self, scene: Scene) {
        let _ = self.commands.try_send(Command::Scene(scene));
    }

    pub fn levels(&self) -> Levels {
        let read = |value: &AtomicU32| f32::from_bits(value.load(Relaxed));
        let take = |value: &AtomicU32| f32::from_bits(value.swap(0, Relaxed));
        let meter = &*self.meter;
        Levels {
            peaks: [take(&meter.peaks[0]), take(&meter.peaks[1])],
            voices: meter.voices.load(Relaxed) as usize,
            load: take(&meter.load),
            limit: read(&meter.limit),
            late: meter.late.load(Relaxed),
        }
    }
}
