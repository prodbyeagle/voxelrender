//! Pictures of the land, for looking at changes to its shape without starting the game:
//!
//! ```sh
//! PREVIEW_OUT=/some/folder cargo test --release -p brick-gen preview -- --ignored --nocapture
//! ```
//!
//! `PREVIEW_SETTINGS` changes settings, like `seed=7,voxel_size=15,mountain_height=120`, and
//! `PREVIEW_CENTER` the middle of the maps, in meters, like `1200,-300`. Maps are drawn with light
//! from the north west. The view looks at the highest place on the widest map.

use crate::{Terrain, WorldSettings, included};
use brick_core::Config;
use std::path::PathBuf;

fn settings() -> WorldSettings {
    let mut config = Config::default();
    let text = std::env::var("PREVIEW_SETTINGS").unwrap_or_default();
    for setting in text.split(',').filter(|setting| !setting.is_empty()) {
        config.assign(setting).expect("the settings are valid");
    }
    WorldSettings::from(&config)
}

/// The place that `PREVIEW_CENTER` asks for.
fn center() -> Option<[f32; 2]> {
    let text = std::env::var("PREVIEW_CENTER").ok()?;
    let numbers: Vec<f32> = text.split(',').map(|n| n.trim().parse().unwrap()).collect();
    Some([numbers[0], numbers[1]])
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
    let middle = center().unwrap_or_else(|| {
        let [x, z] = terrain.find_spot([0, 0], None).expect("there is land");
        [x, z].map(|c| c as f32 * voxel)
    });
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
    println!("{}", map(&terrain, "peak", peak, 1024, 0.4));
    for (name, away) in [
        ("view_foot", 110.0),
        ("view_near", 350.0),
        ("view", 1300.0),
        ("view_far", 2600.0),
    ] {
        let spot = (0..16)
            .map(|turn| turn as f32 * 0.4)
            .map(|angle| [peak[0] - away * angle.cos(), peak[1] - away * angle.sin()])
            .find(|spot| height(*spot) > 0.0)
            .unwrap_or([peak[0] - away, peak[1]]);
        let yaw = (peak[0] - spot[0]).atan2(spot[1] - peak[1]);
        let eye = height(spot).max(0.0) * voxel + if away < 1000.0 { 4.0 } else { 25.0 };
        if away >= 1000.0 {
            view(&terrain, name, [spot[0], eye, spot[1]], yaw);
        }
        let pitch = ((height(peak) * voxel * 0.6 - eye) / away).atan();
        // The same for the game, in voxels and degrees.
        println!(
            "{name}: --camera {},{},{},{:.0},{:.0}",
            (spot[0] / voxel) as i32,
            (eye / voxel) as i32,
            (spot[1] / voxel) as i32,
            yaw.to_degrees(),
            pitch.to_degrees()
        );
    }
}

/// A color of its own for every biome. Hues go round by the golden ratio, so that neighbors in the
/// list differ, and three strengths keep later rounds apart.
fn biome_color(index: usize) -> [f32; 3] {
    let hue = (index as f32 * 0.618_034).fract() * 6.0;
    let [value, saturation] = [[0.95, 0.75], [0.65, 0.9], [0.98, 0.35]][index % 3];
    [0.0, 4.0, 2.0].map(|shift| {
        let part = (((hue + shift) % 6.0 - 3.0).abs() - 1.0).clamp(0.0, 1.0);
        value * (1.0 - saturation + saturation * part)
    })
}

#[test]
fn every_biome_has_its_own_color() {
    let (biomes, _) = included();
    let colors: std::collections::HashSet<_> =
        (0..biomes.len()).map(|i| pixel(biome_color(i))).collect();
    assert_eq!(colors.len(), biomes.len());
}

/// A map of the biomes, as the game picks them, with how often they change along the rows.
fn biome_map(terrain: &Terrain, name: &str, middle: [f32; 2], side: usize, spacing: f32) -> String {
    let voxel = terrain.settings().scale.meters();
    let half = side as f32 * 0.5;
    let mut picked = Vec::with_capacity(side * side);
    for row in 0..side {
        for column in 0..side {
            let x = middle[0] + (column as f32 - half) * spacing;
            let z = middle[1] + (row as f32 - half) * spacing;
            let [x, z] = [x, z].map(|c| (c / voxel) as i32);
            picked.push(terrain.site(x, z, 0.0).biome);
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
        .map(|&index| pixel(biome_color(index)))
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
    let middle = center().unwrap_or([0.0, 0.0]);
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

/// How far from a summit the ways up begin, in meters.
const FOOT: f32 = 110.0;

/// The highest places of mountains within 3 km of the middle of the world.
fn summits(terrain: &Terrain) -> Vec<[f32; 2]> {
    const SIDE: usize = 500;
    const SPACING: f32 = 12.0;
    let heights = heights(terrain, [0.0, 0.0], SIDE, SPACING);
    let reach = (FOOT / SPACING) as usize;
    let lowest = terrain.settings().shape.mountain_height * 0.5;
    let mut summits = Vec::new();
    for row in reach..SIDE - reach {
        for column in reach..SIDE - reach {
            let here = heights[column + row * SIDE];
            let mut around = (row - reach..=row + reach).flat_map(|row| {
                &heights[row * SIDE + column - reach..=row * SIDE + column + reach]
            });
            if here > lowest && around.all(|height| *height <= here) {
                let place = |c: usize| (c as f32 - SIDE as f32 * 0.5) * SPACING;
                summits.push([place(column), place(row)]);
            }
        }
    }
    summits
}

/// The share of straight ways up to these summits, from all sides, on which no step is higher than
/// this many voxels.
fn straight_ways(terrain: &Terrain, summits: &[[f32; 2]], most: i32) -> f32 {
    const WAYS: usize = 24;
    let voxel = terrain.settings().scale.meters();
    let steps = (FOOT / voxel) as usize;
    let mut open = 0;
    for [x, z] in summits {
        for way in 0..WAYS {
            let (sin, cos) = (way as f32 / WAYS as f32 * std::f32::consts::TAU).sin_cos();
            let mut before = i32::MAX;
            open += usize::from((0..=steps).all(|step| {
                let away = FOOT - step as f32 * voxel;
                let [x, z] = [x + cos * away, z + sin * away].map(|c| (c / voxel) as i32);
                let height = terrain.height(x, z);
                let is_low = height.saturating_sub(before) <= most;
                before = height;
                is_low
            }));
        }
    }
    open as f32 / (summits.len() * WAYS) as f32
}

/// Whether one gets from the land around a summit to its top, along any way whose steps are at most so
/// many voxels high.
fn is_reachable(terrain: &Terrain, summit: [f32; 2], most: i32) -> bool {
    const SIDE: usize = 3200;
    let voxel = terrain.settings().scale.meters();
    let heights = heights(terrain, summit, SIDE, voxel);
    let heights: Vec<i32> = heights.iter().map(|h| (h / voxel).round() as i32).collect();
    let top = heights[SIDE / 2 + SIDE / 2 * SIDE];
    let mut seen = vec![false; SIDE * SIDE];
    let mut open: Vec<usize> = (0..SIDE * SIDE).filter(|&i| heights[i] < top / 5).collect();
    open.iter().for_each(|&i| seen[i] = true);
    while let Some(i) = open.pop() {
        if heights[i] >= top - 12 {
            return true;
        }
        let (column, row) = (i % SIDE, i / SIDE);
        let mut go = |to: usize| {
            if !seen[to] && heights[to] - heights[i] <= most {
                seen[to] = true;
                open.push(to);
            }
        };
        if column > 0 {
            go(i - 1);
        }
        if column + 1 < SIDE {
            go(i + 1);
        }
        if row > 0 {
            go(i - SIDE);
        }
        if row + 1 < SIDE {
            go(i + SIDE);
        }
    }
    false
}

/// The highest steps that the player takes while walking, and with a jump, in voxels.
const STEPS: [i32; 2] = [2, 6];

/// One once could walk up any mountain. Now one has to look for a way.
#[test]
fn mountains_cannot_be_walked_straight_up() {
    let (biomes, trees) = included();
    let share = |steepness: f32| {
        let mut settings = WorldSettings::default();
        settings.shape.steepness = steepness;
        let terrain = Terrain::new(settings, biomes.clone(), &trees);
        let summits: Vec<_> = summits(&terrain).into_iter().step_by(4).collect();
        assert!(summits.len() > 5, "only {} summits", summits.len());
        STEPS.map(|most| straight_ways(&terrain, &summits, most))
    };
    let [walked, jumped] = share(WorldSettings::default().shape.steepness);
    assert!(
        walked < 0.02 && jumped < 0.05,
        "{walked}, with jumps {jumped}"
    );
    let [_, jumped] = share(0.0);
    assert!(jumped > 0.3, "only {jumped} of the ways up round mountains");
}

/// How many ways there are up the mountains of some worlds.
#[test]
#[ignore]
fn climbs() {
    let (biomes, trees) = included();
    for seed in [1, 2, 3] {
        let settings = WorldSettings { seed, ..settings() };
        let terrain = Terrain::new(settings, biomes.clone(), &trees);
        let summits = summits(&terrain);
        let [walked, jumped] = STEPS.map(|most| 100.0 * straight_ways(&terrain, &summits, most));
        let some: Vec<_> = summits.iter().step_by(1 + summits.len() / 16).collect();
        let [on_foot, with_jumps] = STEPS.map(|most| {
            let open = some.iter().filter(|at| is_reachable(&terrain, ***at, most));
            open.count()
        });
        println!(
            "seed {seed}: {} summits. {walked:.0} % of straight ways can be walked, {jumped:.0} % \
             with jumps. Of {} summits, {on_foot} have any way up, {with_jumps} with jumps",
            summits.len(),
            some.len(),
        );
    }
}
