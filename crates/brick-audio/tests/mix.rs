//! Lets the mixer play into memory and looks at what comes out.

use brick_audio::tools::{Filter, Rng, Tuning, make};
use brick_audio::{Clip, Engine, Listener, Mixer, Params, Place, SAMPLE_RATE, Scene};
use std::f32::consts::TAU;

fn clip(samples: Vec<f32>, looped: bool) -> Clip {
    Clip {
        samples: samples.leak(),
        looped,
    }
}

fn tone(hz: f32, looped: bool) -> Clip {
    clip(make(1.0, |t| (TAU * hz * t).sin() * 0.3), looped)
}

fn noise() -> Clip {
    let mut rng = Rng::new(1);
    clip(make(2.0, |_| rng.noise() * 0.3), true)
}

fn run(mixer: &mut Mixer, seconds: f32) -> Vec<[f32; 2]> {
    let mut out = vec![[0.0; 2]; (seconds * SAMPLE_RATE as f32) as usize];
    // Devices ask for all kinds of sizes.
    out.chunks_mut(441).for_each(|part| mixer.render(part));
    out
}

fn power(out: &[[f32; 2]]) -> [f32; 2] {
    [0, 1].map(|side| {
        let sum: f32 = out.iter().map(|frame| frame[side] * frame[side]).sum();
        (sum / out.len() as f32).sqrt()
    })
}

/// How loud the part above some frequency is.
fn power_above(out: &[[f32; 2]], hz: f32) -> f32 {
    let tuning = Tuning::new(hz, 0.7);
    let [mut first, mut second] = [Filter::default(); 2];
    let high = |frame: &[f32; 2]| [second.high(first.high(frame[0], &tuning), &tuning); 2];
    power(&out.iter().map(high).collect::<Vec<_>>())[0]
}

fn largest_jump(out: &[[f32; 2]]) -> f32 {
    let jump = |w: &[[f32; 2]]| (w[1][0] - w[0][0]).abs().max((w[1][1] - w[0][1]).abs());
    out.windows(2).map(jump).fold(0.0, f32::max)
}

fn at(point: [f32; 3]) -> Params {
    Params {
        place: Place::At {
            point,
            near: 2.0,
            far: 100.0,
        },
        ..Params::default()
    }
}

#[test]
fn left_sounds_left_and_turning_around_swaps_sides() {
    let (mut engine, mut mixer) = Engine::new();
    engine.play(noise(), at([-5.0, 0.0, 0.0]));
    let [left, right] = power(&run(&mut mixer, 0.5));
    assert!(left > right * 2.0, "{left} and {right}");
    engine.set_scene(Scene {
        listener: Listener {
            right: [-1.0, 0.0, 0.0],
            ahead: [0.0, 0.0, 1.0],
            ..Listener::default()
        },
        ..Scene::default()
    });
    run(&mut mixer, 0.2);
    let [left, right] = power(&run(&mut mixer, 0.5));
    assert!(right > left * 2.0, "{left} and {right}");
}

#[test]
fn sounds_get_quieter_with_distance_and_end_at_their_reach() {
    let heard = |distance: f32| {
        let (mut engine, mut mixer) = Engine::new();
        engine.play(noise(), at([0.0, 0.0, -distance]));
        run(&mut mixer, 0.1);
        power(&run(&mut mixer, 0.4))[0]
    };
    let levels = [1.0, 4.0, 10.0, 30.0, 60.0, 90.0].map(heard);
    assert!(levels.windows(2).all(|w| w[0] > w[1]), "{levels:?}");
    assert!(levels[4] > 1e-3, "{levels:?}");
    assert_eq!(heard(101.0), 0.0);
}

#[test]
fn nothing_clips_however_much_plays() {
    let (mut engine, mut mixer) = Engine::new();
    for i in 0..300 {
        engine.play(tone(100.0 + i as f32 * 13.0, true), Params::default());
    }
    let out = run(&mut mixer, 1.0);
    assert!(
        out.iter()
            .flatten()
            .all(|x| x.is_finite() && x.abs() <= 1.0)
    );
    let levels = engine.levels();
    assert!(levels.voices == 96 && levels.limit < 1.0, "{levels:?}");
}

#[test]
fn starting_moving_and_stopping_do_not_click() {
    let (mut engine, mut mixer) = Engine::new();
    let smooth = {
        let key = engine.play(tone(200.0, true), Params::default()).unwrap();
        run(&mut mixer, 0.3);
        let usual = largest_jump(&run(&mut mixer, 0.3));
        engine.stop(key, 0.1);
        run(&mut mixer, 0.5);
        usual
    };
    assert_eq!(engine.levels().voices, 0);
    let key = engine.play(tone(200.0, true), Params::default()).unwrap();
    let mut out = run(&mut mixer, 0.3);
    for x in [-30.0, 30.0, -1.0, 80.0] {
        engine.set(key, at([x, 0.0, -1.0]));
        out.extend(run(&mut mixer, 0.2));
    }
    engine.stop(key, 0.05);
    out.extend(run(&mut mixer, 0.5));
    let jump = largest_jump(&out);
    assert!(jump < smooth * 1.6, "{jump}, usually {smooth}");
    assert!(out[out.len() - 1].iter().all(|x| x.abs() < 1e-9));
}

#[test]
fn being_under_water_takes_away_the_highs_without_a_click() {
    let (mut engine, mut mixer) = Engine::new();
    engine.play(noise(), Params::default());
    run(&mut mixer, 0.3);
    let above = run(&mut mixer, 0.5);
    let scene = Scene {
        cutoff: 500.0,
        ..Scene::default()
    };
    engine.set_scene(scene);
    let change = run(&mut mixer, 0.5);
    let below = run(&mut mixer, 0.5);
    let lost = power_above(&below, 2000.0) / power_above(&above, 2000.0);
    assert!(lost < 0.02, "{lost} of the highs are left");
    assert!(power(&below)[0] > power(&above)[0] * 0.05);
    assert!(largest_jump(&change) <= largest_jump(&above) * 1.1);
    // What is meant to be heard in the water gets through.
    engine.play(
        tone(4000.0, true),
        Params {
            direct: true,
            ..Params::default()
        },
    );
    let direct = run(&mut mixer, 0.5);
    assert!(power_above(&direct, 2000.0) > power_above(&above, 2000.0) * 0.3);
}

#[test]
fn caves_echo_and_open_land_does_not() {
    let tail = |echo: f32, echo_seconds: f32| {
        let (mut engine, mut mixer) = Engine::new();
        engine.set_scene(Scene {
            echo,
            echo_seconds,
            ..Scene::default()
        });
        run(&mut mixer, 0.5);
        let mut rng = Rng::new(1);
        engine.play(
            clip(make(0.1, |_| rng.noise() * 0.3), false),
            Params::default(),
        );
        run(&mut mixer, 0.4);
        power(&run(&mut mixer, 0.5))[0]
    };
    assert_eq!(tail(0.0, 2.0), 0.0);
    let (small, large) = (tail(0.5, 0.5), tail(0.5, 3.0));
    assert!(small > 0.0 && large > small * 3.0, "{small} and {large}");
    assert!(large < 0.1, "{large}");
}

#[test]
fn volumes_apply_to_their_group() {
    let (mut engine, mut mixer) = Engine::new();
    let mut scene = Scene::default();
    scene.buses[3] = 0.0;
    engine.set_scene(scene);
    engine.play(
        noise(),
        Params {
            bus: 3,
            ..Params::default()
        },
    );
    assert_eq!(power(&run(&mut mixer, 0.3)), [0.0; 2]);
    engine.play(noise(), Params::default());
    assert!(power(&run(&mut mixer, 0.3))[0] > 0.01);
}

#[test]
fn loops_go_on_after_something_went_wrong() {
    let (mut engine, mut mixer) = Engine::new();
    let key = engine.play(noise(), Params::default()).unwrap();
    run(&mut mixer, 0.2);
    let broken = Params {
        gain: f32::NAN,
        ..Params::default()
    };
    engine.set(key, broken);
    let out = run(&mut mixer, 0.2);
    assert!(out.iter().flatten().all(|x| x.is_finite()));
    engine.set(key, Params::default());
    assert!(power(&run(&mut mixer, 0.3))[0] > 0.01);
}

#[test]
fn an_engine_without_a_mixer_does_not_wait() {
    let (mut engine, mixer) = Engine::new();
    let tone = tone(100.0, false);
    for _ in 0..10_000 {
        engine.set_scene(Scene::default());
        engine.play(tone, Params::default());
    }
    drop(mixer);
    assert!(engine.play(tone, Params::default()).is_none());
}

#[test]
fn mixing_leaves_most_of_the_time_to_others() {
    let (mut engine, mut mixer) = Engine::new();
    for i in 0..40 {
        engine.play(noise(), at([i as f32, 0.0, 3.0]));
    }
    let start = std::time::Instant::now();
    run(&mut mixer, 5.0);
    let share = start.elapsed().as_secs_f32() / 5.0;
    println!("40 voices take {:.2} % of a core", share * 100.0);
    // The budget is 5 %. Machines that run tests may be busy.
    assert!(share < 0.25, "{share}");
}
