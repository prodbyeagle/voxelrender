//! Pictures of the map without the game:
//!
//! `PREVIEW_OUT=folder cargo test -p brick-map pictures -- --ignored`

use crate::{Block, Light, Map, Scene, View};
use brick_core::{math::vec3, png};
use brick_gen::Terrain;
use brick_gpu::Device;
use brick_sys::AutoreleasePool;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

const SIZE: (usize, usize) = (1600, 1000);

struct Shot {
    name: &'static str,
    view: View,
    /// Height of the sun, from -1 to 1.
    sun: f32,
    risen: f32,
    /// Whether only some land is known.
    has_fog: bool,
}

#[test]
#[ignore = "writes pictures"]
fn pictures() {
    let _pool = AutoreleasePool::new();
    let folder = PathBuf::from(std::env::var("PREVIEW_OUT").expect("PREVIEW_OUT is a folder"));
    let device = Device::system_default().expect("a GPU");
    let queue = device.new_queue();
    let mut map = Map::new(&device).unwrap();
    let terrain = Arc::new(Terrain::with_seed(1));
    map.set_terrain(terrain.clone());
    let meters = f64::from(terrain.settings().scale.meters());
    let biome = |name: &str| {
        let number = terrain
            .biomes()
            .iter()
            .position(|b| b.name.starts_with(name));
        let spot = terrain.find_spot([0, 0], number);
        if spot.is_none() {
            println!("no {name} anywhere near");
        }
        spot.unwrap_or_default().map(|c| f64::from(c) * meters)
    };
    let shot = |name, focus, width, yaw: f32, pitch: f32, sun| Shot {
        name,
        view: View {
            focus,
            height: 0.0,
            width,
            yaw: yaw.to_radians(),
            pitch: pitch.to_radians(),
        },
        sun,
        risen: 1.0,
        has_fog: false,
    };
    let mut shots = vec![
        shot("far", [0.0, 0.0], 9000.0, 0.0, 55.0, 0.8),
        shot("country", [300.0, 200.0], 2600.0, 25.0, 48.0, 0.8),
        shot("region", [300.0, 200.0], 900.0, 25.0, 42.0, 0.8),
        shot("valley", biome("Kirsch"), 320.0, 25.0, 42.0, 0.8),
        shot("near", biome("Wald"), 110.0, 25.0, 40.0, 0.8),
        shot("closest", biome("Kirsch"), 45.0, 25.0, 38.0, 0.8),
        shot("mushrooms", biome("Pilz"), 130.0, 60.0, 35.0, 0.3),
        shot("desert", biome("Savanne"), 420.0, 200.0, 35.0, 0.5),
        shot("dusk", [900.0, -800.0], 1300.0, -40.0, 38.0, 0.08),
        shot("night", [900.0, -800.0], 700.0, -40.0, 42.0, -0.6),
        shot("above", [0.0, 0.0], 3000.0, 0.0, 85.0, 0.8),
    ];
    let mut rising = shot("rising", [300.0, 200.0], 900.0, 25.0, 42.0, 0.8);
    rising.risen = 0.55;
    shots.push(rising);
    // The place of the player's own screenshot, with a mountain right in front.
    shots.push(shot("mountain", [21.0, -20.0], 60.0, 180.0, 38.0, 0.1));
    for (name, width) in [("fog", 330.0), ("fog_far", 2600.0), ("fog_near", 110.0)] {
        let mut shot = shot(name, [40.0, -40.0], width, 25.0, 45.0, 0.6);
        shot.has_fog = true;
        shots.push(shot);
    }
    for i in 0..60 {
        let t = f64::from(i) * 0.1;
        map.explored
            .reveal([20.0 + 45.0 * t, -20.0 - 60.0 * (t * 0.9).sin()], 55.0);
    }
    map.explored.settle();
    for shot in shots {
        map.set_fog(shot.has_fog);
        let mut view = shot.view;
        for _ in 0..4000 {
            map.update(&view, &view, 0.05);
            if map.is_settled(&view) {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        view.height = map.ground(view.focus) * 0.8;
        map.update(&view, &view, 0.0);
        let side = view.width as f32 * 0.008;
        let ground = f64::from(map.height(view.focus));
        let block = Block {
            at: [view.focus[0], ground + f64::from(side) * 8.0, view.focus[1]],
            size: [side; 3],
            yaw: 0.6,
            color: [0.95, 0.2, 0.35, 1.0],
            glow: 0.7,
        };
        let beam = Block {
            at: [
                view.focus[0],
                ground + f64::from(side) * 12.0,
                view.focus[1],
            ],
            size: [side * 0.35, side * 12.0, side * 0.35],
            glow: 1.0,
            color: [0.95, 0.35, 0.5, 0.8],
            ..block
        };
        let output = device.new_readable_texture(SIZE.0, SIZE.1);
        let mut commands = queue.new_commands();
        let across = (1.0 - shot.sun * shot.sun).sqrt();
        map.draw(
            &mut commands,
            &output,
            &Scene {
                view,
                light: Light::new(vec3(-0.75 * across, shot.sun, -0.66 * across)),
                seconds: 12.0,
                risen: shot.risen,
                backdrop: 1.0,
                cleared: 1.0,
                blocks: &[block],
                beams: &[beam],
            },
        );
        let ms = commands.commit().wait().unwrap();
        println!("{}: {ms:.2} ms", shot.name);
        let path = folder.join(format!("{}.png", shot.name));
        png::write(&path, SIZE.0, &output.read()).unwrap();
    }
}
