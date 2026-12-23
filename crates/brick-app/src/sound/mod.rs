//! What the game sounds like: follows the player through the world and tells the engine in
//! `brick-audio` what to play.
//!
//! - `bank.rs` holds all sounds, which are in `assets/sounds`.
//! - `survey.rs` knows what lies within 54 m, from the generator.
//! - `room.rs` knows what is close by, from the voxels: caves, walls and lava.
//! - `body.rs` turns the player's movement into steps, jumps and strokes.
//! - `panel.rs` shows all of that in the debug menu.

mod bank;
mod body;
mod head;
mod panel;
mod room;
mod survey;

pub use bank::{Sound, step_on};
pub use body::{Body, Event, Footing};
pub use panel::{Debug, show_controls, show_panel};

use bank::Bank;
use brick_audio::tools::{Drift, Rng};
use brick_audio::{BUSES, Engine, Key, Levels, Listener, Params, Place, Scene, loudness};
use brick_core::{Config, info};
use brick_gen::{Biome, Terrain};
use brick_render::Camera;
use brick_ui::Feedback;
use brick_world::{Voxel, materials::WATER};
use room::{Room, distance};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, channel};
use survey::{Cell, Heard, Kind, SEA, SEA_ENOUGH, Surveyor, gather};

/// Groups of sounds with a volume of their own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bus {
    World,
    Water,
    Body,
    Menu,
}

/// Everything that plays all the time, as loud as it fits.
const BEDS: [Sound; 11] = [
    Sound::Surf,
    Sound::Stream,
    Sound::Lapping,
    Sound::Leaves,
    Sound::Needles,
    Sound::Sand,
    Sound::Wind,
    Sound::Howl,
    Sound::Rush,
    Sound::Lava,
    Sound::UnderWater,
];
/// How quickly beds follow, per second.
const BED_SPEED: f32 = 2.5;
/// Beds quieter than this do not play.
const SILENT: f32 = 0.002;
/// What is left to be heard of the world in water, and in water this deep it is a lot less.
const WATER_CUTOFF: f32 = 620.0;
const WATER_DEPTH: f32 = 9.0;
/// The head has to be in or out of the water for this long for it to make a sound, in seconds.
const DIP: f32 = 0.35;
/// Sounds in the debug panel are shown for this long, in seconds.
const SHOWN: f32 = 2.5;

impl Sound {
    fn bus(self) -> Bus {
        use Sound::*;
        match self {
            Surf | Stream | Lapping | Wave | Wade | Splash | Stroke | Emerge | Bubbles | Drip
            | UnderWater => Bus::Water,
            StepGrass | StepDirt | StepStone | StepSand | StepSnow | StepIce | StepWood
            | StepLeaves | StepMushroom | StepCrystal | Rustle | Jump | Thud | Rush => Bus::Body,
            Press | SwitchOn | SwitchOff | Tick => Bus::Menu,
            _ => Bus::World,
        }
    }
}

/// Where something lives.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Habitat {
    Ground,
    Trees,
    Shore,
    Coast,
}

/// What can be heard now and then: where, when, how close it comes, and how far it carries.
struct Call {
    sound: Sound,
    habitat: Habitat,
    /// How much of it there is by day and at night.
    day: f32,
    night: f32,
    near: f32,
    far: f32,
}

const fn call(
    sound: Sound,
    habitat: Habitat,
    [day, night]: [f32; 2],
    [near, far]: [f32; 2],
) -> Call {
    Call {
        sound,
        habitat,
        day,
        night,
        near,
        far,
    }
}

const CALLS: [Call; 10] = [
    call(Sound::Bird, Habitat::Trees, [1.0, 0.0], [4.0, 45.0]),
    call(Sound::Cuckoo, Habitat::Trees, [1.0, 0.0], [8.0, 54.0]),
    call(Sound::Gull, Habitat::Coast, [1.0, 0.0], [6.0, 50.0]),
    call(Sound::Cicada, Habitat::Ground, [1.0, 0.0], [4.0, 35.0]),
    call(Sound::Owl, Habitat::Trees, [0.0, 1.0], [8.0, 54.0]),
    call(Sound::Cricket, Habitat::Ground, [0.0, 1.0], [2.5, 22.0]),
    call(Sound::Frog, Habitat::Shore, [0.1, 1.0], [3.0, 25.0]),
    call(Sound::Creak, Habitat::Trees, [0.5, 1.0], [3.5, 30.0]),
    call(Sound::Sparkle, Habitat::Ground, [0.7, 1.0], [3.0, 24.0]),
    call(Sound::Blub, Habitat::Ground, [1.0, 1.0], [2.5, 22.0]),
];

/// Reports sounds of biomes that do not exist, or that nobody would ever hear.
fn check_names(biomes: &[Biome]) -> Vec<String> {
    let known = |name: &str| CALLS.iter().any(|call| call.sound.recipe().name == name);
    let wrong = |biome: &Biome| {
        let names = biome.sounds.iter().map(|(name, _)| name);
        let wrong = names.filter(|name| !known(name));
        let explain = |name| format!("{}: there is no sound `{name}`", biome.name);
        wrong.map(explain).collect::<Vec<_>>()
    };
    biomes.iter().flat_map(wrong).collect()
}

/// What the game tells in every frame.
pub struct Moment<'a, W: Fn([i32; 3]) -> Option<Voxel>> {
    /// Since the last one.
    pub seconds: f32,
    pub config: &'a Config,
    pub terrain: &'a Arc<Terrain>,
    pub camera: &'a Camera,
    pub world: &'a W,
    /// `None` while flying.
    pub footing: Option<Footing>,
    /// Of the camera, in m/s.
    pub speed: f32,
    /// Whether time passes. If not, nothing new happens.
    pub running: bool,
    /// How loud everything but the menu is, for covering it.
    pub volume: f32,
    /// Whether the player is looking at the game, and not at another app.
    pub active: bool,
}

/// How a bed should sound right now.
#[derive(Clone, Copy)]
struct Goal {
    heard: Heard,
    cutoff: f32,
    pitch: f32,
    echo: f32,
    direct: bool,
}

impl Goal {
    /// From all around.
    fn around(gain: f32) -> Self {
        Self {
            heard: Heard {
                gain,
                spread: 1.0,
                ..Heard::default()
            },
            cutoff: 18_000.0,
            pitch: 1.0,
            echo: 0.2,
            direct: false,
        }
    }
}

struct Bed {
    sound: Sound,
    /// Two of the same, from different moments. Together they can be as wide as needed.
    keys: [Option<Key>; 2],
    now: Goal,
}

/// Something that could be heard recently, for the debug panel.
#[derive(Clone, Copy, Debug)]
struct Note {
    sound: Sound,
    /// Relative to the listener, in meters.
    at: [f32; 3],
    gain: f32,
    cutoff: f32,
    /// Seconds since then. Beds are noted anew in every frame.
    age: f32,
}

/// What the panel shows of the surroundings.
#[derive(Clone, Copy, Debug, Default)]
struct Impression {
    closed: f32,
    size: f32,
    echo_seconds: f32,
    under_water: bool,
    depth: f32,
    night: f32,
    wind: f32,
    ground: Option<Sound>,
    /// Where the ears point, like the yaw of a camera.
    yaw: f32,
    /// How far the head is turned to the right of the screen, in radians, if it is followed.
    turned: Option<f32>,
}

pub struct Sounds {
    engine: Engine,
    problem: Receiver<String>,
    loading: Receiver<Bank>,
    bank: Option<Bank>,
    /// Which version of each sound was played last.
    last: Vec<usize>,
    rng: Rng,
    beds: [Bed; BEDS.len()],
    surveyor: Surveyor,
    room: Room,
    body: Body,
    gust: Drift,
    listener: Listener,
    head: head::Tracker,
    /// Whether the head is in water, for how long that has been so, and whether it was heard.
    under_water: bool,
    dip: f32,
    /// The world whose names of sounds were checked.
    checked: Option<Arc<Terrain>>,
    preview: Option<(Key, f32)>,
    notes: Vec<Note>,
    impression: Impression,
    levels: Levels,
    pub debug: Debug,
}

impl Sounds {
    /// Starts to read all sounds in the background. They play as soon as they are ready.
    pub fn new() -> Self {
        let (engine, problem) = Engine::with_output();
        Self::with_engine(engine, problem, Self::load())
    }

    /// Follows the game without playing anything, to show what could be heard.
    pub fn silent() -> Self {
        let mut sounds = Self::with_engine(Engine::new().0, channel().1, Self::load());
        sounds.debug.visible = true;
        sounds
    }

    fn load() -> Receiver<Bank> {
        let (ready, loading) = channel();
        std::thread::spawn(move || {
            let start = std::time::Instant::now();
            let bank = Bank::new(&bank::files());
            info!("sounds ready in {} ms", start.elapsed().as_millis());
            let _ = ready.send(bank);
        });
        loading
    }

    fn with_engine(engine: Engine, problem: Receiver<String>, loading: Receiver<Bank>) -> Self {
        Self {
            engine,
            problem,
            loading,
            bank: None,
            last: vec![0; Sound::ALL.len()],
            rng: Rng::new(0xB41C),
            beds: BEDS.map(|sound| Bed {
                sound,
                keys: [None; 2],
                now: Goal::around(0.0),
            }),
            surveyor: Surveyor::new(),
            room: Room::default(),
            body: Body::default(),
            gust: Drift::with_rate(7, 0.45),
            listener: Listener::default(),
            head: head::Tracker::default(),
            under_water: false,
            dip: 0.0,
            checked: None,
            preview: None,
            notes: Vec::new(),
            impression: Impression::default(),
            levels: Levels::default(),
            debug: Debug::default(),
        }
    }

    /// Follows the game by one frame.
    pub fn update<W: Fn([i32; 3]) -> Option<Voxel>>(&mut self, moment: &Moment<W>) {
        if let Ok(e) = self.problem.try_recv() {
            info!("no sound: {e}");
        }
        if let Ok(bank) = self.loading.try_recv() {
            self.bank = Some(bank);
        }
        if !self
            .checked
            .as_ref()
            .is_some_and(|t| Arc::ptr_eq(t, moment.terrain))
        {
            self.checked = Some(moment.terrain.clone());
            for problem in check_names(moment.terrain.biomes()) {
                brick_core::error!("biomes.cfg: {problem}");
            }
        }
        // After a stall, do not make up for what was missed.
        let seconds = moment.seconds.min(0.1);
        self.notes.iter_mut().for_each(|note| note.age += seconds);
        self.notes
            .retain(|note| note.age < SHOWN && !BEDS.contains(&note.sound));

        let meters = moment.terrain.settings().scale.meters();
        let at = moment
            .camera
            .position
            .map(|p| (p * f64::from(meters)) as f32);
        let camera_right = moment.camera.right().to_array();
        let camera_ahead = moment.camera.forward().to_array();
        self.head.follow(self.debug.head);
        if std::mem::take(&mut self.debug.recentre) {
            self.head.recentre();
        }
        let followed = self.head.axes(camera_right, camera_ahead);
        let (right, ahead) = followed.unwrap_or((camera_right, camera_ahead));
        self.debug.head_status = self.head.status();
        self.listener = Listener { at, right, ahead };
        // The right ear also tells where a head points that looks straight up.
        let yaw = right[2].atan2(right[0]);
        self.impression.yaw = yaw;
        self.impression.turned = followed.map(|_| {
            let (sin, cos) = (yaw - moment.camera.yaw).sin_cos();
            sin.atan2(cos)
        });
        self.surveyor.follow(moment.terrain, [at[0], at[2]]);
        let eye = moment.camera.position;
        self.room.look(moment.world, eye, meters, seconds);
        if self.debug.cave {
            (self.room.closed, self.room.size) = (1.0, 12.0);
        }

        let head_in_water = (moment.world)(moment.camera.voxel()) == Some(WATER);
        let under_water = head_in_water || self.debug.water;
        let depth = if head_in_water {
            (-at[1]).max(0.0)
        } else {
            0.0
        };
        self.dive(under_water, moment, seconds);
        if moment.running {
            self.move_body(moment, seconds);
            self.let_things_happen(moment, seconds);
        }
        self.play_beds(moment, seconds);
        self.set_scene(moment, under_water, depth);
        self.play_requests(seconds);
    }

    /// Answers what the player did in a menu.
    pub fn answer(&mut self, feedback: Feedback) {
        let sound = match feedback {
            Feedback::Pressed => Sound::Press,
            Feedback::SwitchedOn => Sound::SwitchOn,
            Feedback::SwitchedOff => Sound::SwitchOff,
            Feedback::Moved => Sound::Tick,
        };
        self.play(sound, Place::Here, 1.0, 0.0, true);
    }

    /// Plays one of the versions of a sound.
    fn play(
        &mut self,
        sound: Sound,
        place: Place,
        gain: f32,
        vary: f32,
        direct: bool,
    ) -> Option<Key> {
        let versions = self.bank.as_ref()?.versions(sound);
        // Never the same one twice in a row.
        let last = &mut self.last[sound as usize];
        if versions.len() > 1 {
            *last = (*last + 1 + self.rng.below(versions.len() - 1)) % versions.len();
        }
        let version = *versions.get(*last)?;
        let (offset, cutoff, gets_through, heard) = match place {
            Place::At { point, near, far } => {
                let offset: [f32; 3] = std::array::from_fn(|i| point[i] - self.listener.at[i]);
                let distance = distance(point, self.listener.at);
                let direction = offset.map(|o| o / distance.max(1e-3));
                let blocked = self.room.blocks(direction).max(self.room.closed * 0.9);
                // What is close by is in here, too.
                let blocked = blocked * ((distance - 4.0) / 8.0).clamp(0.0, 1.0);
                (
                    offset,
                    dull(distance) * (1.0 - 0.85 * blocked),
                    1.0 - 0.6 * blocked,
                    loudness(distance, near, far),
                )
            }
            _ => ([0.0; 3], 20_000.0, 1.0, 1.0),
        };
        let gain = gain * gets_through;
        let params = Params {
            place,
            gain,
            pitch: 1.0 + self.rng.noise() * vary,
            cutoff,
            echo: if sound.bus() == Bus::Menu { 0.0 } else { 1.0 },
            bus: sound.bus() as usize,
            direct,
        };
        if sound.bus() != Bus::Menu {
            self.notes.push(Note {
                sound,
                at: offset,
                gain: gain * heard,
                cutoff,
                age: 0.0,
            });
        }
        self.engine.play(version, params)
    }

    /// Goes into the water with the head, or comes out of it.
    fn dive<W: Fn([i32; 3]) -> Option<Voxel>>(
        &mut self,
        under_water: bool,
        moment: &Moment<W>,
        seconds: f32,
    ) {
        self.dip += seconds;
        if under_water == self.under_water {
            return;
        }
        self.under_water = under_water;
        // Waves and bobbing up and down are not worth a sound.
        let heard = self.dip > DIP && moment.running;
        self.dip = 0.0;
        if !heard {
            return;
        }
        if under_water {
            self.play(Sound::Bubbles, Place::Here, 0.8, 0.1, true);
            if moment.footing.is_none() {
                let force = (moment.speed / 8.0).clamp(0.3, 1.0);
                self.play(Sound::Splash, Place::Here, force, 0.1, true);
            }
        } else {
            self.play(Sound::Emerge, Place::Here, 0.8, 0.08, true);
        }
    }

    fn move_body<W: Fn([i32; 3]) -> Option<Voxel>>(&mut self, moment: &Moment<W>, seconds: f32) {
        let Some(footing) = &moment.footing else {
            self.body.leave();
            self.impression.ground = None;
            return;
        };
        self.impression.ground = footing.ground;
        let mut events = [None; 4];
        let mut count = 0;
        self.body.follow(footing, seconds, |event| {
            if let Some(slot) = events.get_mut(count) {
                *slot = Some(event);
                count += 1;
            }
        });
        // One's own feet are below, not at a distance that matters.
        let feet = footing.soles.map(|c| c as f32);
        let feet = Place::At {
            point: feet,
            near: 4.0,
            far: 50.0,
        };
        let under_water = self.under_water;
        for event in events.into_iter().flatten() {
            match event {
                Event::Step { sound, force } => {
                    self.play(sound, feet, 0.75 * force, 0.06, false);
                }
                Event::Rustle { force } => {
                    self.play(Sound::Rustle, feet, 0.6 * force, 0.1, false);
                }
                Event::Jump => {
                    self.play(Sound::Jump, feet, 0.7, 0.08, false);
                }
                Event::Land { sound, force } => {
                    self.play(sound, feet, (0.7 + 0.4 * force).min(1.8), 0.06, false);
                    let weight = (0.45 * force).min(1.4);
                    self.play(Sound::Thud, feet, weight, 0.08, false);
                }
                Event::Splash { force } => {
                    self.play(Sound::Splash, feet, (0.75 * force).min(1.5), 0.12, false);
                }
                Event::Stroke { force } => {
                    self.play(Sound::Stroke, feet, 0.7 * force, 0.1, under_water);
                }
            };
        }
    }

    /// Animals call, waves break, and water drips.
    fn let_things_happen<W: Fn([i32; 3]) -> Option<Voxel>>(
        &mut self,
        moment: &Moment<W>,
        seconds: f32,
    ) {
        let config = moment.config;
        let chance = |per_second: f32| per_second * seconds;
        let cells = self.surveyor.survey.cells.len();
        if cells > 0 {
            // Which biome gets its turn depends on how much of it is around.
            let biome = self.surveyor.survey.cells[self.rng.below(cells)].biome;
            let night = night(config.time);
            let calm = 1.0 - 0.85 * config.storm;
            let sounds = moment.terrain.biomes().get(biome).map(|b| &b.sounds[..]);
            for (name, per_minute) in sounds.unwrap_or_default() {
                let Some(call) = CALLS.iter().find(|c| c.sound.recipe().name == name) else {
                    continue;
                };
                let share = call.day + (call.night - call.day) * night;
                if self.rng.unit() < chance(per_minute / 60.0 * share * calm) {
                    self.call(call, biome);
                }
            }
            let sea = self.beds[0].now.heard.gain;
            let wind = force(wind(config));
            if self.rng.unit() < chance(sea.sqrt() * (0.35 + 0.35 * wind))
                && let Some(at) = self.find_place(|cell| cell.coast, 30.0)
            {
                let place = Place::At {
                    point: at,
                    near: 5.0,
                    far: SEA.1,
                };
                self.play(Sound::Wave, place, 0.55 + 0.7 * wind, 0.12, false);
            }
        }
        let closed = self.room.closed;
        if self.rng.unit() < chance(0.35 * closed * closed) {
            let i = self.rng.below(64);
            if let Some(offset) = self.room.ceiling(i) {
                let point = std::array::from_fn(|i| self.listener.at[i] + offset[i]);
                let place = Place::At {
                    point,
                    near: 2.0,
                    far: 20.0,
                };
                let gain = self.rng.range(0.4, 1.0);
                self.play(Sound::Drip, place, gain, 0.15, false);
            }
        }
        if self.under_water && self.rng.unit() < chance(0.22) {
            let gain = self.rng.range(0.2, 0.6);
            self.play(Sound::Bubbles, Place::Here, gain, 0.2, true);
        }
    }

    fn call(&mut self, call: &Call, biome: usize) {
        let lives_there = |cell: &Cell| {
            let is_home = match call.habitat {
                Habitat::Ground => !cell.is_water,
                Habitat::Trees => cell.trees > 0.04,
                Habitat::Shore => cell.shore,
                Habitat::Coast => cell.coast,
            };
            is_home && cell.biome == biome
        };
        let Some(mut point) = self.find_place(lives_there, call.far * 0.75) else {
            return;
        };
        point[1] += match call.habitat {
            Habitat::Trees => 3.5,
            Habitat::Coast => 7.0,
            _ => 0.1,
        };
        let place = Place::At {
            point,
            near: call.near,
            far: call.far,
        };
        let gain = self.rng.range(0.6, 1.0);
        self.play(call.sound, place, gain, 0.05, false);
    }

    /// A random place around the listener that fits.
    fn find_place(&mut self, fits: impl Fn(&Cell) -> bool, reach: f32) -> Option<[f32; 3]> {
        let cells = &self.surveyor.survey.cells;
        if cells.is_empty() {
            return None;
        }
        for _ in 0..80 {
            let cell = &cells[self.rng.below(cells.len())];
            let [x, y, z] = cell.at;
            // Anywhere in the cell.
            let at = [x + self.rng.noise() * 1.5, y, z + self.rng.noise() * 1.5];
            if fits(cell) && distance(at, self.listener.at) < reach {
                return Some(at);
            }
        }
        None
    }

    fn play_beds<W: Fn([i32; 3]) -> Option<Voxel>>(&mut self, moment: &Moment<W>, seconds: f32) {
        let config = moment.config;
        let ear = self.listener.at;
        let survey = &self.surveyor.survey;
        let hear = |kind: Kind, reach: (f32, f32), enough: f32| {
            let sources = survey.sources.iter().filter(|s| s.kind == kind);
            let sources = sources.map(|s| (s.at, s.strength));
            gather(sources, ear, reach, enough)
        };
        let lava = self.room.spots.iter().map(|spot| (spot.at, 1.0));
        let lava = gather(lava, ear, (2.0, 16.0), 1.5);
        // Trees are only heard from close by.
        let leaves = hear(Kind::Leaves, (7.0, 30.0), 30.0);
        let needles = hear(Kind::Needles, (7.0, 30.0), 25.0);
        let here = survey.cells.iter().min_by(|a, b| {
            let flat = |cell: &Cell| (cell.at[0] - ear[0]).hypot(cell.at[2] - ear[2]);
            flat(a).total_cmp(&flat(b))
        });
        let above_ground = here.map_or(0.0, |cell| ear[1] - cell.at[1]);
        let trees = here.map_or(0.0, |cell| cell.trees);

        let speed = wind(config);
        let force = force(speed);
        let gust = 0.55 + 0.75 * self.gust.advance(seconds);
        let exposed = smoothstep(3.0, 25.0, above_ground) + 0.5 * smoothstep(20.0, 45.0, ear[1]);
        let night = night(config.time);
        let outside = 1.0 - 0.94 * self.room.closed;
        let blows = f32::from(speed > 0.0);

        let closed = self.room.closed;
        let goal = |sound: Sound| {
            // What is outside, at its distance, and around whatever is in the way.
            let far_away = |heard: Heard, gain: f32| {
                let blocked = self.room.blocks(heard.direction) * (1.0 - heard.spread);
                let blocked = blocked.max(closed);
                let gain = heard.gain * gain * outside * (1.0 - 0.45 * blocked);
                Goal {
                    heard: Heard { gain, ..heard },
                    cutoff: dull(heard.distance) * (1.0 - 0.85 * blocked),
                    ..Goal::around(0.0)
                }
            };
            let close = |heard: Heard| Goal {
                heard,
                cutoff: dull(heard.distance),
                echo: 0.8,
                ..Goal::around(0.0)
            };
            let in_trees = |heard| far_away(heard, (0.1 + 1.1 * force) * gust);
            match sound {
                Sound::Surf => far_away(hear(Kind::Sea, SEA, SEA_ENOUGH), 0.6 + 0.6 * force),
                Sound::Stream => far_away(hear(Kind::River, (2.5, 18.0), 5.0), 0.8),
                Sound::Lapping => far_away(hear(Kind::Lake, (2.0, 10.0), 2.5), 0.7 + 0.5 * force),
                Sound::Leaves => in_trees(leaves),
                Sound::Needles => in_trees(needles),
                Sound::Sand => {
                    let blown = smoothstep(2.0, 14.0, speed) * gust;
                    far_away(hear(Kind::Sand, (7.0, 35.0), 40.0), blown)
                }
                Sound::Wind => {
                    let shelter = 1.0 - 0.4 * trees * (1.0 - exposed.min(1.0));
                    let gain = (0.08 + force) * (0.75 + 0.5 * exposed) * shelter;
                    Goal {
                        cutoff: (900.0 + 5000.0 * force * gust) * (1.0 - 0.6 * closed),
                        pitch: 0.9 + 0.25 * force,
                        ..Goal::around(gain * gust * blows * outside)
                    }
                }
                Sound::Howl => {
                    // The taiga at night howls a little even when there is hardly any wind.
                    let spooky = 0.14 * night * needles.gain;
                    let storm = smoothstep(8.0, 24.0, speed) * gust * gust;
                    let gain = (storm * (0.5 + 0.5 * exposed) + spooky * gust) * blows;
                    Goal::around(gain * (1.0 - 0.6 * closed))
                }
                Sound::Rush => {
                    let share = ((moment.speed - 4.0) / 32.0).clamp(0.0, 1.0);
                    Goal {
                        cutoff: 700.0 + 6000.0 * share,
                        pitch: 0.8 + 0.6 * share,
                        echo: 0.0,
                        ..Goal::around(share.powf(0.8))
                    }
                }
                Sound::Lava => close(lava),
                _ => Goal {
                    direct: true,
                    echo: 0.0,
                    ..Goal::around(f32::from(self.under_water))
                },
            }
        };
        let goals = BEDS.map(goal);
        self.impression = Impression {
            closed,
            size: self.room.size,
            night,
            wind: speed,
            ground: self.impression.ground,
            ..self.impression
        };
        let Some(bank) = &self.bank else { return };
        let follow = 1.0 - (-BED_SPEED * seconds).exp();
        for (bed, goal) in self.beds.iter_mut().zip(goals) {
            let quick = match bed.sound {
                Sound::UnderWater | Sound::Rush => 1.0 - (-8.0 * seconds).exp(),
                _ => follow,
            };
            bed.approach(&goal, quick);
            bed.play(&mut self.engine, bank, &self.listener, &mut self.rng);
            let heard = &bed.now.heard;
            if heard.gain > SILENT {
                let reach = heard.distance * (1.0 - heard.spread);
                self.notes.push(Note {
                    sound: bed.sound,
                    at: heard.direction.map(|d| d * reach),
                    gain: heard.gain,
                    cutoff: bed.now.cutoff,
                    age: 0.0,
                });
            }
        }
    }

    fn set_scene<W: Fn([i32; 3]) -> Option<Voxel>>(
        &mut self,
        moment: &Moment<W>,
        under_water: bool,
        depth: f32,
    ) {
        let config = moment.config;
        // Half the way on a slider should sound about half as loud.
        let volume = |setting: f32| setting * setting;
        let mut buses = [0.0; BUSES];
        for (bus, setting) in [
            (Bus::World, config.volume_world),
            (Bus::Water, config.volume_water),
            (Bus::Body, config.volume_body),
            (Bus::Menu, config.volume_menu),
        ] {
            let cover = match bus {
                Bus::Menu => 1.0,
                // Little of the world gets into the water.
                Bus::World if under_water => 0.6 * moment.volume,
                _ => moment.volume,
            };
            let i = bus as usize;
            let silenced = self.debug.muted[i] || self.debug.solo > 0 && self.debug.solo != i + 1;
            buses[i] = if silenced {
                0.0
            } else {
                volume(setting) * cover
            };
        }
        let closed = self.room.closed;
        let cave_seconds = (0.45 + 0.17 * self.room.size).min(4.5);
        let (echo, echo_seconds) = if under_water {
            (0.2, 1.4)
        } else {
            (0.4 * closed, cave_seconds)
        };
        // In steps, as the mixer has some work to do with each change.
        let echo_seconds = (echo_seconds * 10.0).round() / 10.0;
        self.impression.echo_seconds = if echo > 0.01 { echo_seconds } else { 0.0 };
        self.impression.under_water = under_water;
        self.impression.depth = depth;
        let heard = moment.active || config.sound_in_background > 0.0;
        self.engine.set_scene(Scene {
            listener: self.listener,
            volume: if heard { volume(config.volume) } else { 0.0 },
            buses,
            cutoff: if under_water {
                WATER_CUTOFF * (0.4 + 0.6 * (-depth / WATER_DEPTH).exp())
            } else {
                20_000.0
            },
            echo,
            echo_seconds,
        });
    }

    /// Plays what was chosen in the debug menu.
    fn play_requests(&mut self, seconds: f32) {
        if let Some((key, left)) = &mut self.preview {
            *left -= seconds;
            if *left <= 0.0 && self.engine.stop(*key, 0.5) {
                self.preview = None;
            }
        }
        let Some(sound) = self.debug.play.take() else {
            return;
        };
        if let Some((key, _)) = self.preview.take() {
            self.engine.stop(key, 0.2);
        }
        let key = self.play(sound, Place::Here, 1.0, 0.0, true);
        // Loops would go on forever.
        self.preview = key.filter(|_| sound.recipe().looped).map(|key| (key, 4.0));
    }
}

impl Bed {
    fn approach(&mut self, goal: &Goal, share: f32) {
        let now = &mut self.now;
        let mix = |a: f32, b: f32| a + (b - a) * share;
        // Out of nowhere, there is nothing to come from.
        let starts = now.heard.gain < SILENT;
        let [a, b] = [now.heard, goal.heard];
        now.heard = Heard {
            gain: mix(a.gain, b.gain),
            ..if b.gain < SILENT * 0.5 {
                a
            } else if starts {
                b
            } else {
                Heard {
                    direction: std::array::from_fn(|i| mix(a.direction[i], b.direction[i])),
                    spread: mix(a.spread, b.spread),
                    distance: mix(a.distance, b.distance),
                    ..b
                }
            }
        };
        now.cutoff = mix(now.cutoff, goal.cutoff);
        now.pitch = mix(now.pitch, goal.pitch);
        (now.echo, now.direct) = (goal.echo, goal.direct);
    }

    fn play(&mut self, engine: &mut Engine, bank: &Bank, listener: &Listener, rng: &mut Rng) {
        let Some(clip) = bank.versions(self.sound).first().copied() else {
            return;
        };
        let start = rng.unit();
        for (i, key) in self.keys.iter_mut().enumerate() {
            if self.now.heard.gain < SILENT {
                if key.is_some_and(|key| engine.stop(key, 0.3)) {
                    *key = None;
                }
                continue;
            }
            let params = self.now.params(i, listener, self.sound.bus());
            match key {
                Some(key) => engine.set(*key, params),
                None => {
                    let start = (start + 0.41 * i as f32) % 1.0;
                    *key = engine.play_from(clip, params, start);
                }
            }
        }
    }
}

impl Goal {
    /// For one of the two voices of a bed.
    fn params(&self, voice: usize, listener: &Listener, bus: Bus) -> Params {
        let heard = &self.heard;
        // What is all around has its sides left and right, wherever one looks.
        let [x, z] = [0, 2]
            .map(|i| heard.direction[i] * (1.0 - heard.spread) + listener.ahead[i] * heard.spread);
        let length = x.hypot(z).max(1e-4);
        let turn = heard.spread * if voice == 0 { 1.45 } else { -1.45 };
        let (sin, cos) = turn.sin_cos();
        let [x, z] = [x / length, z / length];
        Params {
            place: Place::Toward {
                direction: [x * cos - z * sin, 0.0, x * sin + z * cos],
                spread: 0.2 * heard.spread,
            },
            gain: heard.gain * std::f32::consts::FRAC_1_SQRT_2,
            pitch: self.pitch * if voice == 0 { 1.0 } else { 0.97 },
            cutoff: self.cutoff,
            echo: self.echo,
            bus: bus as usize,
            direct: self.direct,
        }
    }
}

/// The highest frequency that is left after some meters of air, grass and trees.
fn dull(distance: f32) -> f32 {
    18_000.0 / (1.0 + distance / 28.0)
}

/// In m/s, with what storms add.
fn wind(config: &Config) -> f32 {
    config.wind * (1.0 + 2.0 * config.storm)
}

/// From calm, at 0, to a storm, at 1.
fn force(speed: f32) -> f32 {
    1.0 - (-speed.max(0.0) / 11.0).exp()
}

/// From 0, by day, to 1, at night. `time` is in hours.
fn night(time: f32) -> f32 {
    let height = ((time - 6.0) / 12.0 * std::f32::consts::PI).sin();
    smoothstep(0.12, -0.1, height)
}

/// Goes from 0 to 1 between the edges, which may be in either order.
fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests;
