use super::*;
use brick_audio::Mixer;
use brick_audio::tools::{Filter, Tuning};
use brick_core::math::vec3;
use brick_world::materials::{AIR, STONE};

struct Scenery {
    sounds: Sounds,
    mixer: Mixer,
    terrain: Arc<Terrain>,
    config: Config,
    camera: Camera,
}

impl Scenery {
    fn new() -> Self {
        let (engine, mixer) = Engine::new();
        let (ready, loading) = channel();
        ready.send(Bank::new(&bank::files())).unwrap();
        let terrain = Arc::new(Terrain::with_seed(1));
        let [x, z] = terrain.find_spot([0, 0], None).unwrap();
        let height = f64::from(terrain.height(x, z)) + 8.0;
        Self {
            sounds: Sounds::with_engine(engine, channel().1, loading),
            mixer,
            terrain,
            config: Config::default(),
            camera: Camera {
                position: [f64::from(x), height, f64::from(z)],
                yaw: 0.0,
                pitch: 0.0,
                fov: 1.2,
            },
        }
    }

    /// Lets some seconds pass and returns how loud it was, and how loud its high part.
    fn listen(
        &mut self,
        world: impl Fn([i32; 3]) -> Option<Voxel>,
        running: bool,
        seconds: f32,
    ) -> [f32; 2] {
        let tuning = Tuning::new(2500.0, 0.7);
        let mut filters = [Filter::default(); 2];
        let mut sums = [0.0f32; 2];
        let mut out = [[0.0f32; 2]; 800];
        let frames = (seconds * 60.0) as usize;
        for _ in 0..frames {
            self.sounds.update(&Moment {
                seconds: 1.0 / 60.0,
                config: &self.config,
                terrain: &self.terrain,
                camera: &self.camera,
                world: &world,
                footing: None,
                speed: 0.0,
                running,
                volume: 1.0,
                active: true,
            });
            self.mixer.render(&mut out);
            for [left, _] in out {
                let high = filters[0].high(left, &tuning);
                let high = filters[1].high(high, &tuning);
                assert!(left.is_finite() && left.abs() <= 1.0);
                sums[0] += left * left;
                sums[1] += high * high;
            }
            // The surveyor needs real time.
            if self.sounds.surveyor.survey.cells.is_empty() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
        }
        sums.map(|sum| (sum / (frames * 800) as f32).sqrt())
    }
}

fn air(_: [i32; 3]) -> Option<Voxel> {
    Some(AIR)
}

#[test]
fn water_muffles_the_world() {
    let mut scenery = Scenery::new();
    scenery.config.wind = 12.0;
    scenery.listen(air, true, 3.0);
    let above = scenery.listen(air, false, 4.0);
    scenery.listen(|_| Some(WATER), false, 2.0);
    let below = scenery.listen(|_| Some(WATER), false, 4.0);
    println!("above {above:?}, below {below:?}");
    assert!(above[0] > 0.005 && below[0] > 0.005, "silence");
    let share = |[all, high]: [f32; 2]| high / all;
    assert!(share(below) < share(above) * 0.1);
}

#[test]
fn caves_keep_the_wind_out_and_drip() {
    let mut scenery = Scenery::new();
    scenery.config.wind = 20.0;
    scenery.listen(air, true, 4.0);
    let wind = |scenery: &Scenery| {
        let beds = &scenery.sounds.beds;
        beds.iter()
            .find(|b| b.sound == Sound::Wind)
            .unwrap()
            .now
            .heard
            .gain
    };
    let outside = wind(&scenery);
    let middle = scenery.camera.voxel();
    let cave = |at: [i32; 3]| {
        let square = |i: usize| (at[i] - middle[i]).pow(2);
        let inside = square(0) + square(1) + square(2) < 60 * 60;
        Some(if inside { AIR } else { STONE })
    };
    // The number of the last version that was played. No sound has this many, so it changes with the
    // first drop.
    const NONE: usize = 1000;
    scenery.sounds.last[Sound::Drip as usize] = NONE;
    // About one drop in six seconds, by chance.
    scenery.listen(cave, true, 60.0);
    let inside = wind(&scenery);
    assert!(inside < outside * 0.2, "{inside} and {outside}");
    assert!(
        scenery.sounds.last[Sound::Drip as usize] != NONE,
        "no drops"
    );
    assert!(scenery.sounds.impression.echo_seconds > 0.5);
}

#[test]
fn silence_is_possible() {
    let mut scenery = Scenery::new();
    scenery.config.volume = 0.0;
    scenery.listen(air, true, 2.0);
    assert!(scenery.listen(air, true, 1.0)[0] < 1e-4);
}

#[test]
fn every_sound_of_a_biome_exists_and_every_call_is_used() {
    let terrain = Terrain::with_seed(1);
    assert_eq!(check_names(terrain.biomes()), Vec::<String>::new());
    for call in &CALLS {
        let name = call.sound.recipe().name;
        let uses = |biome: &Biome| biome.sounds.iter().any(|(n, _)| n == name);
        assert!(terrain.biomes().iter().any(uses), "{name}");
    }
}

#[test]
fn nights_are_dark_and_days_are_not() {
    assert_eq!([0.0, 12.0, 23.0].map(night), [1.0, 0.0, 1.0]);
    assert!((0.1..0.9).contains(&night(6.0)));
}

/// What following the game costs on the main thread.
#[test]
fn following_the_game_is_quick() {
    let mut scenery = Scenery::new();
    scenery.listen(air, true, 1.0);
    scenery.camera.move_by(vec3(1.0, 0.0, 0.0));
    let start = std::time::Instant::now();
    for _ in 0..1000 {
        scenery.sounds.update(&Moment {
            seconds: 1.0 / 240.0,
            config: &scenery.config,
            terrain: &scenery.terrain,
            camera: &scenery.camera,
            world: &air,
            footing: None,
            speed: 0.0,
            running: true,
            volume: 1.0,
            active: true,
        });
    }
    let average = start.elapsed().as_micros() as f32 / 1000.0;
    println!("{average:.0} µs per frame");
    assert!(average < 1000.0);
}
