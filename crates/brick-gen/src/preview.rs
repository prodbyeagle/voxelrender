//! Pictures of the land, for looking at changes to its shape without starting the game:
//!
//! ```sh
//! PREVIEW_OUT=/some/folder cargo test --release -p brick-gen preview -- --ignored --nocapture
//! ```
//!
//! `PREVIEW_SETTINGS` changes settings, like `seed=7,voxel=15,mountain_height=120`, and
//! `PREVIEW_CENTER` the middle of the maps, in meters, like `1200,-300`. Maps are drawn with light
//! from the north west. The view looks at the highest place on the widest map.

use crate::{Terrain, WorldSettings, included};
use brick_world::Scale;
use std::path::PathBuf;

fn settings() -> WorldSettings {
    let mut settings = WorldSettings::default();
    let text = std::env::var("PREVIEW_SETTINGS").unwrap_or_default();
    for (key, value) in text.split(',').filter_map(|pair| pair.split_once('=')) {
        let value: f32 = value.trim().parse().expect("settings are numbers");
        let shape = &mut settings.shape;
        let field = match key.trim() {
            "seed" => {
                settings.seed = value as u32;
                continue;
            }
            "voxel" => {
                settings.scale = Scale::from_centimeters(value);
                continue;
            }
            "biome_size" => &mut settings.biome_size,
            "land_size" => &mut shape.land_size,
            "cliffs" => &mut shape.cliffs,
            "mesas" => &mut shape.mesas,
            "continent_size" => &mut shape.continent_size,
            "ocean" => &mut shape.ocean,
            "land_height" => &mut shape.land_height,
            "warp" => &mut shape.warp,
            "mountain_height" => &mut shape.mountain_height,
            "mountain_share" => &mut shape.mountain_share,
            "mountain_size" => &mut shape.mountain_size,
            "ridges" => &mut shape.ridges,
            "erosion" => &mut shape.erosion,
            "peaks" => &mut shape.peaks,
            "terraces" => &mut shape.terraces,
            "hill_height" => &mut shape.hill_height,
            "hill_size" => &mut shape.hill_size,
            "plains" => &mut shape.plains,
            "valleys" => &mut shape.valleys,
            "rivers" => &mut shape.rivers,
            "meanders" => &mut shape.meanders,
            "river_width" => &mut shape.river_width,
            "beaches" => &mut shape.beaches,
            "lakes" => &mut shape.lakes,
            other => panic!("unknown setting {other}"),
        };
        *field = value;
    }
    settings
}

fn out(name: &str) -> PathBuf {
    let folder = std::env::var("PREVIEW_OUT").unwrap_or_else(|_| ".".into());
    PathBuf::from(folder).join(format!("{name}.png"))
}

/// Heights in meters on a square grid, row by row from north to south.
fn heights(terrain: &Terrain, middle: [f32; 2], side: usize, spacing: f32) -> Vec<f32> {
    let voxel = terrain.settings().scale.meters();
    let half = side as f32 * 0.5;
    let rows: Vec<usize> = (0..side).collect();
    std::thread::scope(|scope| {
        let jobs: Vec<_> = rows
            .chunks(side.div_ceil(10))
            .map(|rows| {
                scope.spawn(move || {
                    let mut heights = Vec::with_capacity(rows.len() * side);
                    for &row in rows {
                        for column in 0..side {
                            let x = middle[0] + (column as f32 - half) * spacing;
                            let z = middle[1] + (row as f32 - half) * spacing;
                            let [x, z] = [x, z].map(|m| (m / voxel) as i32);
                            heights.push(terrain.height(x, z) as f32 * voxel);
                        }
                    }
                    heights
                })
            })
            .collect();
        let parts = jobs
            .into_iter()
            .map(|job| job.join().expect("a job panicked"));
        parts.flatten().collect()
    })
}

fn pixel(color: [f32; 3]) -> [u8; 4] {
    let [r, g, b] = color.map(|c| (c.clamp(0.0, 1.0) * 255.0) as u8);
    [r, g, b, 255]
}

/// A map from above. Returns a line about how steep and high the land is.
fn map(terrain: &Terrain, name: &str, middle: [f32; 2], side: usize, spacing: f32) -> String {
    let heights = heights(terrain, middle, side, spacing);
    let at = |x: usize, z: usize| heights[x.min(side - 1) + z.min(side - 1) * side];
    let (mut sloped, mut steep, mut sea) = (0, 0, 0);
    let mut pixels = Vec::with_capacity(side * side);
    for z in 0..side {
        for x in 0..side {
            let height = at(x, z);
            let dx = (at(x + 1, z) - at(x.saturating_sub(1), z)) / (2.0 * spacing);
            let dz = (at(x, z + 1) - at(x, z.saturating_sub(1))) / (2.0 * spacing);
            let slope = dx.hypot(dz);
            let shade = ((dx + dz) * 0.5 + 0.7) / (dx * dx + dz * dz + 1.0).sqrt();
            let color = if height < 0.0 {
                sea += 1;
                let deep = (-height / 20.0).clamp(0.0, 1.0);
                [0.15 - 0.1 * deep, 0.45 - 0.25 * deep, 0.65 - 0.2 * deep]
            } else {
                sloped += usize::from(slope > 0.58);
                steep += usize::from(slope > 0.9);
                let t = (height / 80.0).clamp(0.0, 1.0);
                let ground: [f32; 3] = if t < 0.5 {
                    [0.35 + 0.4 * t, 0.55 - 0.1 * t, 0.25 + 0.2 * t]
                } else {
                    [0.15 + 0.77 * t, 0.08 + 0.84 * t, -0.25 + 1.2 * t]
                };
                let rock = (slope - 0.8).clamp(0.0, 1.0);
                ground.map(|c| (c + (0.45 - c) * rock) * (0.35 + 0.75 * shade.clamp(0.0, 1.0)))
            };
            pixels.push(pixel(color));
        }
    }
    brick_core::png::write(&out(name), side, &pixels).expect("the map can be saved");
    let mut sorted = heights;
    sorted.sort_by(f32::total_cmp);
    let share = |count: usize| count as f32 * 100.0 / sorted.len() as f32;
    format!(
        "{name}: {:.0} m wide, sea {:.0} %, over 30° {:.1} %, over 42° {:.1} %, \
         median {:.1} m, highest {:.1} m",
        side as f32 * spacing,
        share(sea),
        share(sloped),
        share(steep),
        sorted[sorted.len() / 2],
        sorted[sorted.len() - 1],
    )
}

/// The land as seen from a point above it, drawn column by column like old flight games did.
fn view(terrain: &Terrain, name: &str, eye: [f32; 3], yaw: f32) {
    const WIDTH: usize = 1280;
    const HEIGHT: usize = 560;
    const SPACING: f32 = 1.5;
    const REACH: f32 = 2400.0;
    let side = (2.0 * REACH / SPACING) as usize;
    let corner = [eye[0] - REACH, eye[2] - REACH];
    let heights = heights(terrain, [eye[0], eye[2]], side, SPACING);
    let at = |x: f32, z: f32| {
        let last = side as f32 - 2.0;
        let i = ((x - corner[0]) / SPACING).clamp(0.0, last);
        let j = ((z - corner[1]) / SPACING).clamp(0.0, last);
        let (i0, j0) = (i as usize, j as usize);
        let (fi, fj) = (i - i0 as f32, j - j0 as f32);
        let h = |a: usize, b: usize| heights[a + b * side];
        let top = h(i0, j0) + (h(i0 + 1, j0) - h(i0, j0)) * fi;
        let bottom = h(i0, j0 + 1) + (h(i0 + 1, j0 + 1) - h(i0, j0 + 1)) * fi;
        top + (bottom - top) * fj
    };
    let horizon = HEIGHT as f32 * 0.42;
    let focal = WIDTH as f32 * 0.5 / 0.6f32.tan();
    let mut pixels: Vec<[u8; 4]> = (0..WIDTH * HEIGHT)
        .map(|i| {
            let t = ((i / WIDTH) as f32 / horizon).min(1.0);
            pixel([0.45 + 0.35 * t, 0.62 + 0.25 * t, 0.9 + 0.05 * t])
        })
        .collect();
    for column in 0..WIDTH {
        let offset = (column as f32 - WIDTH as f32 * 0.5) / focal;
        let (sin, cos) = (yaw + offset.atan()).sin_cos();
        let stretch = offset.hypot(1.0);
        let mut lowest = HEIGHT as f32;
        let mut distance = 1.0;
        while distance < REACH * 0.98 && lowest > 0.0 {
            let [x, z] = [eye[0] + sin * distance, eye[2] - cos * distance];
            let ground = at(x, z);
            let screen = horizon + (eye[1] - ground.max(0.0)) / (distance / stretch) * focal;
            if screen < lowest {
                let dx = (at(x + 0.75, z) - at(x - 0.75, z)) / 1.5;
                let dz = (at(x, z + 0.75) - at(x, z - 0.75)) / 1.5;
                let slope = dx.hypot(dz);
                let shade = ((dx * 0.5 + 0.8 + dz * 0.4) / (dx * dx + 1.0 + dz * dz).sqrt())
                    .clamp(0.15, 1.0);
                let color = match ground {
                    g if g < 0.0 => [0.12, 0.32, 0.5],
                    g if g < 0.4 => [0.78, 0.72, 0.5],
                    g if g > 58.0 && slope < 1.2 => [0.92, 0.93, 0.96],
                    _ if slope > 0.8 => [0.45, 0.43, 0.41],
                    g => {
                        let t = (g / 60.0).clamp(0.0, 1.0);
                        [0.3 + 0.12 * t, 0.5 - 0.05 * t, 0.2 + 0.05 * t]
                    }
                };
                let fog = 1.0 - (-distance / 2200.0).exp();
                let sky = [0.75, 0.84, 0.95];
                let lit: [f32; 3] =
                    std::array::from_fn(|i| color[i] * (0.35 + 0.75 * shade) * (1.0 - fog));
                let color = std::array::from_fn(|i| lit[i] + sky[i] * fog);
                for y in (screen.max(0.0) as usize)..(lowest as usize) {
                    pixels[y * WIDTH + column] = pixel(color);
                }
                lowest = screen;
            }
            distance += 0.25 + distance * 0.004;
        }
    }
    brick_core::png::write(&out(name), WIDTH, &pixels).expect("the view can be saved");
}

#[test]
#[ignore]
fn preview() {
    let (biomes, trees) = included();
    let terrain = Terrain::new(settings(), biomes, &trees);
    let voxel = terrain.settings().scale.meters();
    let height = |[x, z]: [f32; 2]| terrain.height((x / voxel) as i32, (z / voxel) as i32) as f32;
    let middle = match std::env::var("PREVIEW_CENTER") {
        Ok(text) => {
            let numbers: Vec<f32> = text.split(',').map(|n| n.trim().parse().unwrap()).collect();
            [numbers[0], numbers[1]]
        }
        Err(_) => {
            let [x, z] = terrain.find_spot([0, 0], None).expect("there is land");
            [x, z].map(|c| c as f32 * voxel)
        }
    };
    println!("middle {middle:?}");
    println!("{}", map(&terrain, "wide", middle, 1024, 12.0));
    println!("{}", map(&terrain, "near", middle, 1024, 2.0));
    println!("{}", map(&terrain, "close", middle, 768, 0.5));

    // The highest place on the wide map, from a spot on land some way off.
    let peak = (0..128 * 128)
        .map(|i| [i % 128, i / 128].map(|c| (c as f32 - 64.0) * 90.0))
        .map(|[dx, dz]| [middle[0] + dx, middle[1] + dz])
        .max_by(|a, b| height(*a).total_cmp(&height(*b)))
        .expect("there are places");
    println!("{}", map(&terrain, "mountain", peak, 1024, 3.0));
    for (name, away) in [("view", 1300.0), ("view_far", 2600.0)] {
        let spot = (0..16)
            .map(|turn| turn as f32 * 0.4)
            .map(|angle| [peak[0] - away * angle.cos(), peak[1] - away * angle.sin()])
            .find(|spot| height(*spot) > 0.0)
            .unwrap_or([peak[0] - away, peak[1]]);
        let yaw = (peak[0] - spot[0]).atan2(spot[1] - peak[1]);
        let eye = height(spot).max(0.0) * voxel + 25.0;
        view(&terrain, name, [spot[0], eye, spot[1]], yaw);
        // The same for the game, in voxels and degrees.
        println!(
            "{name}: --camera {},{},{},{:.0},0",
            (spot[0] / voxel) as i32,
            (eye / voxel) as i32,
            (spot[1] / voxel) as i32,
            yaw.to_degrees()
        );
    }
}

/// A map of the biomes, as the game picks them, with how often they change along the rows.
fn biome_map(terrain: &Terrain, name: &str, middle: [f32; 2], side: usize, spacing: f32) -> String {
    const COLORS: [[f32; 3]; 10] = [
        [0.55, 0.85, 0.35],
        [0.1, 0.45, 0.15],
        [0.95, 0.6, 0.75],
        [0.85, 0.45, 0.1],
        [0.2, 0.4, 0.45],
        [0.95, 0.97, 1.0],
        [0.9, 0.8, 0.3],
        [0.85, 0.7, 0.45],
        [0.45, 0.2, 0.7],
        [0.9, 0.35, 0.55],
    ];
    let voxel = terrain.settings().scale.meters();
    let half = side as f32 * 0.5;
    let mut picked = Vec::with_capacity(side * side);
    for row in 0..side {
        for column in 0..side {
            let x = middle[0] + (column as f32 - half) * spacing;
            let z = middle[1] + (row as f32 - half) * spacing;
            let biome = terrain.biome_at((x / voxel) as i32, (z / voxel) as i32);
            let index = terrain
                .biomes()
                .iter()
                .position(|b| std::ptr::eq(b, biome))
                .expect("the biome is one of the world's");
            picked.push(index);
        }
    }
    let mut counts = vec![0usize; terrain.biomes().len()];
    for &index in &picked {
        counts[index] += 1;
    }
    let mut runs: Vec<f32> = Vec::new();
    for row in picked.chunks(side) {
        let mut length = 0;
        for (i, &index) in row.iter().enumerate() {
            if i > 0 && index == row[i - 1] {
                length += 1;
            } else {
                if i > 0 {
                    runs.push(length as f32 * spacing);
                }
                length = 1;
            }
        }
        runs.push(length as f32 * spacing);
    }
    let pixels: Vec<[u8; 4]> = picked
        .iter()
        .map(|&index| pixel(COLORS[index % COLORS.len()]))
        .collect();
    brick_core::png::write(&out(name), side, &pixels).expect("the map can be saved");
    let short = runs.iter().filter(|r| **r < 40.0).count();
    runs.sort_by(f32::total_cmp);
    let km = side as f32 * spacing / 1000.0;
    let shares: Vec<String> = terrain
        .biomes()
        .iter()
        .zip(&counts)
        .map(|(biome, count)| {
            format!(
                "{} {:.0} %",
                biome.name,
                *count as f32 * 100.0 / picked.len() as f32
            )
        })
        .collect();
    format!(
        "{name}: {km:.1} km, {:.1} runs per km along rows, median run {:.0} m, \
         runs under 40 m {:.0} %\n  {}",
        runs.len() as f32 / (side as f32 * km),
        runs[runs.len() / 2],
        short as f32 * 100.0 / runs.len() as f32,
        shares.join(", ")
    )
}

#[test]
#[ignore]
fn biome_maps() {
    let (biomes, trees) = included();
    let terrain = Terrain::new(settings(), biomes, &trees);
    let middle = match std::env::var("PREVIEW_CENTER") {
        Ok(text) => {
            let numbers: Vec<f32> = text.split(',').map(|n| n.trim().parse().unwrap()).collect();
            [numbers[0], numbers[1]]
        }
        Err(_) => [0.0, 0.0],
    };
    println!("{}", biome_map(&terrain, "biomes_wide", middle, 1024, 30.0));
    println!("{}", biome_map(&terrain, "biomes_near", middle, 1024, 6.0));
}

/// Which trees stand around the closest spot in every biome.
#[test]
#[ignore]
fn census() {
    let (biomes, trees) = included();
    let terrain = Terrain::new(settings(), biomes, &trees);
    let voxel = terrain.settings().scale.meters();
    for (i, biome) in terrain.biomes().iter().enumerate() {
        let Some(at) = terrain.find_spot([0, 0], Some(i)) else {
            println!("{}: no place", biome.name);
            continue;
        };
        let count = |found: Vec<(usize, [i32; 3])>| {
            let all = found.len();
            let kinds = trees.iter().enumerate().filter_map(|(kind, tree)| {
                let mut of_kind = found.iter().filter(|(k, _)| *k == kind);
                let example = of_kind.next()?.1;
                Some(format!("{} {} {example:?}", tree.name, of_kind.count() + 1))
            });
            format!("{all}: {}", kinds.collect::<Vec<_>>().join(", "))
        };
        let [near, shrubs] = terrain.census(at, (120.0 / voxel) as i32).map(count);
        println!(
            "{} at {at:?}\n  trees {near}\n  shrubs {shrubs}",
            biome.name
        );
    }
}
