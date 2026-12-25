//! Pictures of all trees, for looking at changes without starting the game:
//!
//! ```sh
//! PREVIEW_OUT=/some/folder cargo test --release -p brick-trees preview -- --ignored --nocapture
//! ```
//!
//! `PREVIEW_VOXEL` is the size of voxels in centimeters, and `PREVIEW_KINDS` a list of names.

use crate::random::{Random, hash};
use crate::{Library, SIZES, colors, parse_trees};
use brick_core::{Vec3, math::vec3};
use brick_world::{DEFAULT_MATERIALS, Material, Scale, Voxel, materials, parse_materials};
use std::path::PathBuf;
use std::time::Instant;

type World<'a> = dyn Fn([i32; 3]) -> Voxel + Sync + 'a;

/// The first voxel that a ray hits, the side it enters through, and how far that is.
fn trace(
    world: &World,
    from: Vec3,
    way: Vec3,
    reach: f32,
    top: i32,
) -> Option<([i32; 3], Vec3, f32)> {
    let (from, way) = (from.to_array(), way.to_array());
    let mut at = from.map(|c| c.floor() as i32);
    let step = way.map(|w| if w > 0.0 { 1 } else { -1 });
    let delta = way.map(|w| (1.0 / w).abs().min(1e9));
    let mut next: [f32; 3] = std::array::from_fn(|a| {
        let edge = if way[a] > 0.0 { at[a] + 1 } else { at[a] } as f32;
        ((edge - from[a]) / way[a]).abs().min(1e9)
    });
    loop {
        let axis = (0..3).min_by(|a, b| next[*a].total_cmp(&next[*b]))?;
        let distance = next[axis];
        if distance > reach || at[1] > top && way[1] >= 0.0 {
            return None;
        }
        at[axis] += step[axis];
        next[axis] += delta[axis];
        if world(at) != materials::AIR {
            let mut normal = [0.0; 3];
            normal[axis] = -step[axis] as f32;
            let [x, y, z] = normal;
            return Some((at, vec3(x, y, z), distance));
        }
    }
}

fn shade(
    (world, top): (&World, i32),
    table: &[Material],
    eye: Vec3,
    way: Vec3,
    random: &mut Random,
) -> [f32; 3] {
    let sky = [0.42, 0.6, 0.86];
    let Some((at, normal, distance)) = trace(world, eye, way, 4000.0, top) else {
        return sky;
    };
    let hit = eye + way * distance + normal * 0.01;
    let sun = vec3(0.45, 0.75, 0.5).normalized();
    let facing = normal.dot(sun).max(0.0);
    let is_lit = facing > 0.0 && trace(world, hit, sun, 600.0, top).is_none();
    let mut open = 0.0;
    const RAYS: usize = 5;
    for _ in 0..RAYS {
        let ball = vec3(
            random.between(-1.0, 1.0),
            random.between(-1.0, 1.0),
            random.between(-1.0, 1.0),
        );
        let way = (normal * 1.05 + ball.normalized()).normalized();
        open += f32::from(trace(world, hit, way, 40.0, top).is_none()) / RAYS as f32;
    }
    let material = table[usize::from(world(at))];
    let spread = 0.82 + 0.36 * hash(5, at);
    let light = if is_lit { facing * 2.6 } else { 0.0 };
    std::array::from_fn(|i| {
        let warm = [1.0, 0.94, 0.82][i];
        let arriving = light * warm + open * sky[i] * 0.9 + 0.05;
        material.albedo[i] * spread * (arriving + material.emission)
    })
}

/// Renders a world, with a camera at a place that looks at another.
fn render(
    world: (&World, i32),
    table: &[Material],
    [width, height]: [usize; 2],
    (eye, target): (Vec3, Vec3),
    zoom: f32,
) -> Vec<[u8; 4]> {
    let forward = (target - eye).normalized();
    let right = forward.cross(vec3(0.0, 1.0, 0.0)).normalized();
    let up = right.cross(forward);
    let rows: Vec<usize> = (0..height).collect();
    std::thread::scope(|scope| {
        let jobs: Vec<_> = rows
            .chunks(height.div_ceil(10))
            .map(|rows| {
                scope.spawn(move || {
                    let mut pixels = Vec::new();
                    for &row in rows {
                        let mut random = Random::new(row as u32 + 1);
                        for column in 0..width {
                            let mut sum = [0.0; 3];
                            for i in 0..4 {
                                let sub = [i & 1, i >> 1].map(|s| s as f32 * 0.5 + 0.25);
                                let x = column as f32 + sub[0] - width as f32 * 0.5;
                                let y = height as f32 * 0.5 - row as f32 - sub[1];
                                let scale = 1.0 / (width as f32 * zoom);
                                let way = forward + right * (x * scale) + up * (y * scale);
                                let color = shade(world, table, eye, way.normalized(), &mut random);
                                (0..3).for_each(|a| sum[a] += color[a] * 0.25);
                            }
                            let [r, g, b] = sum.map(|c| {
                                let c = c / (1.0 + c * 0.35);
                                (c.clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8
                            });
                            pixels.push([r, g, b, 255]);
                        }
                    }
                    pixels
                })
            })
            .collect();
        jobs.into_iter()
            .flat_map(|job| job.join().expect("a job panicked"))
            .collect()
    })
}

fn out(name: &str) -> PathBuf {
    let folder = std::env::var("PREVIEW_OUT").unwrap_or_else(|_| ".".into());
    PathBuf::from(folder).join(format!("{name}.png"))
}

fn library() -> Library {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/trees.cfg");
    let text = std::fs::read_to_string(path).expect("there are trees");
    let kinds = parse_trees(&text).expect("the trees are valid");
    let voxel = std::env::var("PREVIEW_VOXEL").map_or(7.5, |v| v.parse().expect("a number"));
    let scale = Scale::from_centimeters(voxel);
    Library::new(kinds, scale, scale.levels(3.2))
}

fn chosen(library: &Library) -> Vec<usize> {
    let names = std::env::var("PREVIEW_KINDS").unwrap_or_default();
    let is_chosen = |name: &str| names.is_empty() || names.split(',').any(|n| n == name);
    let kinds = library.kinds().iter().enumerate();
    kinds
        .filter(|(_, kind)| is_chosen(&kind.name))
        .map(|(i, _)| i)
        .collect()
}

/// Trees of a kind next to each other: their sizes, or one at every level of detail.
#[test]
#[ignore]
fn preview() {
    let library = library();
    let mut table = parse_materials(DEFAULT_MATERIALS).unwrap();
    // The ground should not distract.
    table[usize::from(materials::GRASS)].albedo = [0.2, 0.3, 0.1];
    let meters = library.scale.meters();
    let size = [900, 420];
    let mut sheets: [Vec<[u8; 4]>; 2] = Default::default();
    for kind in chosen(&library) {
        let description = &library.kinds()[kind];
        let start = Instant::now();
        let models: Vec<_> = (0..SIZES).map(|size| library.model(kind, size)).collect();
        println!(
            "{:<14} {:.1} ms each, {} KB in total",
            description.name,
            start.elapsed().as_secs_f32() * 1000.0 / SIZES as f32,
            models.iter().map(|m| m.size()).sum::<usize>() / 1024
        );
        for (is_levels, sheet) in [false, true].into_iter().zip(&mut sheets) {
            let count = if is_levels { library.levels as i32 } else { 5 };
            let wide = (description.width[1] / meters * 1.15) as i32 / 2 * 2 + 8;
            let world = |[x, y, z]: [i32; 3]| {
                let slot = (x + wide / 2).div_euclid(wide);
                if y >= 0 && (0..count).contains(&slot) {
                    let (size, level) = if is_levels {
                        (5, slot as usize)
                    } else {
                        ([0, 2, 4, 6, 7][slot as usize], 0)
                    };
                    let foot = [(slot * wide) >> level, 0, 0];
                    let at = [(x >> level) - foot[0], y >> level, z >> level];
                    let part = models[size].part(level, at, 0);
                    if part != 0 {
                        return colors(description, slot as f32 * 0.21)[usize::from(part)];
                    }
                }
                if y < 0 {
                    materials::GRASS
                } else {
                    materials::AIR
                }
            };
            let middle = (count - 1) as f32 * wide as f32 * 0.5;
            let high = description.height[1] / meters;
            let far = ((count * wide) as f32 * 1.35).max(high * 2.6);
            let eye = vec3(middle + far * 0.12, high * 0.42, far);
            let target = vec3(middle, high * 0.46, 0.0);
            let world = (&world as &World, (high * 1.2) as i32);
            sheet.extend(render(world, &table, size, (eye, target), 1.5));
        }
    }
    for (name, sheet) in ["sizes", "levels"].into_iter().zip(&sheets) {
        brick_core::png::write(&out(name), size[0], sheet).expect("the picture can be saved");
    }
}

/// How long it takes to make all models, and how much room they need.
#[test]
#[ignore]
fn timing() {
    let library = library();
    let (mut all, mut bytes) = (0.0, 0);
    for kind in chosen(&library) {
        let start = Instant::now();
        let size: usize = (0..SIZES)
            .map(|size| library.model(kind, size).size())
            .sum();
        let time = start.elapsed().as_secs_f32() * 1000.0;
        let name = &library.kinds()[kind].name;
        println!(
            "{name:<20} {:>6.1} ms each, {} KB",
            time / SIZES as f32,
            size / 1024
        );
        all += time;
        bytes += size;
    }
    println!("all: {all:.0} ms, {} MB", bytes >> 20);
}
