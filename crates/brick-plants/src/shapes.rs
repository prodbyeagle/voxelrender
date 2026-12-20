//! Every plant there is, and how it is drawn. Sizes are in tiny voxels, see
//! `Scale::PART_METERS`.

use crate::canvas::{Canvas, Paint, Point};
use brick_world::{Voxel, materials::*};
use std::f32::consts::TAU;

/// Stands for the color of the ground that a plant grows on, so that grass fits in everywhere.
pub const TINT: Voxel = 0xFF;

/// Where a plant grows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Habitat {
    Land,
    /// Right at the water's edge.
    Shore,
    /// Floating on shallow water.
    Water,
}

pub struct Shape {
    /// As in `assets/biomes.cfg`.
    pub name: &'static str,
    /// Of the whole model, a multiple of 32.
    pub height: usize,
    /// How far the wind can bend the top.
    pub bend: f32,
    pub habitat: Habitat,
    /// Whether it grows in groups rather than everywhere.
    pub clusters: bool,
    /// Draws one of the variants.
    pub draw: fn(&mut Canvas, usize),
}

const GREEN: Paint = Paint(TINT, 128);
const STALK: Paint = Paint(STEM, 128);

const fn shape(
    name: &'static str,
    height: usize,
    bend: f32,
    draw: fn(&mut Canvas, usize),
) -> Shape {
    Shape {
        name,
        height,
        bend,
        habitat: Habitat::Land,
        clusters: true,
        draw,
    }
}

const fn everywhere(shape: Shape) -> Shape {
    Shape {
        clusters: false,
        ..shape
    }
}

const fn at(habitat: Habitat, shape: Shape) -> Shape {
    Shape { habitat, ..shape }
}

pub const SHAPES: &[Shape] = &[
    everywhere(shape("grass", 32, 2.5, grass)),
    shape("tall_grass", 64, 4.0, tall_grass),
    shape("clover", 32, 1.0, clover),
    shape("fern", 32, 2.0, fern),
    shape("daisy", 32, 2.5, daisy),
    shape("tulip", 32, 2.0, tulip),
    shape("poppy", 64, 3.5, poppy),
    shape("cornflower", 64, 3.5, cornflower),
    shape("lavender", 64, 3.0, lavender),
    shape("sunflower", 64, 2.0, sunflower),
    shape("rose", 32, 1.0, rose),
    shape("bluebell", 32, 2.5, bluebell),
    shape("mushroom", 32, 0.0, red_mushroom),
    shape("brown_mushroom", 32, 0.0, brown_mushroom),
    shape("berry_bush", 32, 1.0, berry_bush),
    shape("petals", 32, 0.0, fallen_petals),
    shape("fallen_leaves", 32, 0.0, fallen_leaves),
    shape("snowdrop", 32, 1.5, snowdrop),
    shape("frost_grass", 32, 1.5, frost_grass),
    shape("dead_bush", 32, 1.0, dead_bush),
    shape("aloe", 32, 0.0, aloe),
    shape("barrel_cactus", 32, 0.0, barrel_cactus),
    shape("moonbell", 64, 3.0, moonbell),
    shape("crystal_flower", 32, 1.0, crystal_flower),
    shape("curly_fern", 64, 2.5, curly_fern),
    shape("glow_mushroom", 32, 0.0, glow_mushroom),
    shape("puffball", 64, 3.0, puffball),
    at(Habitat::Shore, shape("reed", 64, 3.0, reed)),
    at(Habitat::Water, shape("lily", 32, 0.0, lily)),
];

/// Grass around the foot of something.
fn tuft(c: &mut Canvas, count: u32, length: (f32, f32), reach: f32) {
    let turn = c.random(0.0, TAU);
    for i in 0..count {
        let angle = turn + i as f32 * TAU * 0.381_966 + c.random(-0.3, 0.3);
        let from = c.random(0.0, reach * 0.45);
        let foot = [angle.cos() * from, 0.0, angle.sin() * from];
        let size = (
            c.random(length.0, length.1),
            c.random(reach * 0.2, reach * 0.8),
        );
        let shade = GREEN.lighter(c.random(0.88, 1.12));
        c.blade(foot, angle, size, 2.0, shade);
    }
}

fn leaves(c: &mut Canvas, paint: Paint, count: u32, (length, lean): (f32, f32), width: f32) {
    let turn = c.random(0.0, TAU);
    for i in 0..count {
        let angle = turn + i as f32 * TAU / count as f32;
        let length = length * c.random(0.8, 1.2);
        c.blade([0.0; 3], angle, (length, lean), width, paint);
    }
}

fn grass(c: &mut Canvas, variant: usize) {
    let (count, length) = [(9, (7.0, 14.0)), (11, (9.0, 18.0)), (8, (6.0, 11.0))][variant];
    tuft(c, count, length, 10.0);
}

fn tall_grass(c: &mut Canvas, variant: usize) {
    tuft(c, 8, (14.0, 26.0), 10.0);
    for i in 0..3 + variant {
        let angle = i as f32 * 2.4 + c.random(0.0, 1.0);
        let size = (c.random(28.0, 42.0), c.random(3.0, 7.0));
        let [x, y, z] = c.blade([0.0; 3], angle, size, 1.0, GREEN);
        // The ear.
        c.ball([x, y - 2.0, z], [1.2, 4.0, 1.2], Paint(TINT, 178));
    }
}

fn clover(c: &mut Canvas, variant: usize) {
    for i in 0..9 {
        let angle = i as f32 * 2.4;
        let from = 1.5 + i as f32 * 0.95;
        let (x, z) = (angle.cos() * from, angle.sin() * from);
        let y = c.random(2.0, 6.0);
        c.stem([x, 0.0, z], [x, y, z], 1.0, STALK);
        if i % 4 == variant {
            c.ball([x, y + 2.0, z], [1.8; 3], Paint(PETAL_WHITE, 120));
        } else {
            c.petals([x, y, z], 3, (2.6, 2.6, 0.0), GREEN.lighter(1.05));
        }
    }
}

fn fern(c: &mut Canvas, variant: usize) {
    let count = 6 + variant as u32;
    for i in 0..count {
        let angle = i as f32 * TAU / count as f32 + c.random(-0.2, 0.2);
        let (sin, cos) = angle.sin_cos();
        let (length, lean) = (c.random(17.0, 23.0), c.random(10.0, 12.5));
        for step in 0..24 {
            let t = step as f32 / 24.0;
            let out = 1.0 + lean * t.powf(1.3);
            let up = length * (t - 0.55 * t * t);
            // Leaflets on both sides, shorter towards the tip.
            let half = 3.6 * (1.0 - t).powf(0.7) * (0.5 + t).min(1.0);
            let shade = GREEN.lighter(0.65 + 0.45 * t);
            let leaflet = if step % 2 == 0 && step > 2 { half } else { 0.4 };
            let mut side = -leaflet;
            while side <= leaflet {
                let droop = side.abs() * 0.25;
                let at = [cos * out - sin * side, up - droop, sin * out + cos * side];
                c.dot(at, shade);
                side += 0.5;
            }
        }
    }
}

fn daisy(c: &mut Canvas, variant: usize) {
    tuft(c, 5, (5.0, 9.0), 8.0);
    for i in 0..2 + variant as u32 {
        let angle = i as f32 * TAU / (2 + variant) as f32 + 0.5;
        let size = (c.random(13.0, 22.0), c.random(4.0, 7.5));
        let [x, y, z] = c.blade([0.0; 3], angle, size, 1.0, STALK);
        c.petals([x, y, z], 8, (4.2, 1.5, 0.6), Paint(PETAL_WHITE, 140));
        c.ball([x, y + 0.8, z], [1.5, 1.0, 1.5], Paint(FLOWER, 140));
    }
}

fn tulip(c: &mut Canvas, variant: usize) {
    let petal = Paint([FLOWER_RED, FLOWER, PETAL_PINK][variant], 132);
    leaves(c, STALK, 3, (14.0, 5.0), 3.0);
    for i in 0..2 {
        let angle = i as f32 * 3.0 + c.random(0.0, 1.0);
        let size = (19.0 - 4.0 * i as f32, 2.0 + 3.0 * i as f32);
        let [x, y, z] = c.blade([0.0; 3], angle, size, 1.2, STALK);
        // A cup that opens into points.
        c.ball([x, y + 2.5, z], [2.8, 3.6, 2.8], petal);
        for k in 0..6 {
            let (sin, cos) = (k as f32 * TAU / 6.0).sin_cos();
            let tip = 6.0 + (k % 2) as f32 * 1.6;
            let (from, to) = (
                [x + cos * 2.2, y + 3.0, z + sin * 2.2],
                [x + cos * 2.8, y + tip, z + sin * 2.8],
            );
            c.stem(from, to, 1.0, petal.lighter(1.12));
        }
    }
}

fn poppy(c: &mut Canvas, variant: usize) {
    leaves(c, STALK, 5, (7.0, 6.0), 1.5);
    for i in 0..1 + variant as u32 {
        let angle = i as f32 * 2.2;
        let size = (c.random(22.0, 33.0), 2.0 + 2.5 * i as f32);
        let [x, y, z] = c.blade([0.0; 3], angle, size, 1.0, STALK);
        c.petals([x, y, z], 4, (4.8, 5.5, 2.4), Paint(FLOWER_RED, 135));
        c.ball([x, y + 1.0, z], [1.3, 1.2, 1.3], Paint(SEEDS, 60));
    }
}

fn cornflower(c: &mut Canvas, variant: usize) {
    leaves(c, STALK, 4, (12.0, 4.0), 1.2);
    for i in 0..2 + variant as u32 {
        let angle = i as f32 * 2.0 + 0.4;
        let size = (c.random(22.0, 34.0), c.random(3.0, 6.5));
        let [x, y, z] = c.blade([0.0; 3], angle, size, 1.0, STALK);
        c.ball([x, y - 0.5, z], [1.2, 1.5, 1.2], STALK);
        c.petals([x, y + 1.0, z], 9, (4.0, 1.0, 1.8), Paint(FLOWER_BLUE, 140));
        c.ball([x, y + 1.6, z], [1.3, 1.0, 1.3], Paint(PETAL_PURPLE, 105));
    }
}

fn lavender(c: &mut Canvas, variant: usize) {
    tuft(c, 6, (7.0, 12.0), 8.0);
    let count = 6 + variant as u32;
    for i in 0..count {
        let angle = i as f32 * TAU / count as f32;
        let size = (c.random(25.0, 36.0), c.random(3.0, 8.0));
        let [x, y, z] = c.blade([0.0; 3], angle, size, 1.0, STALK);
        // Rings of small blossoms along the upper part.
        for ring in 0..6 {
            let t = ring as f32 / 6.0;
            let down = t * 13.0;
            let back = t * size.1 * 0.55;
            let middle = [x - angle.cos() * back, y - down, z - angle.sin() * back];
            let radius = 1.0 + 0.8 * t;
            let shade = Paint(PETAL_PURPLE, 148).lighter(1.0 - 0.3 * t);
            c.ball(middle, [radius, 0.9, radius], shade);
        }
    }
}

fn sunflower(c: &mut Canvas, variant: usize) {
    let height = [50.0, 44.0, 53.0][variant];
    let top = c.stem([0.0; 3], [0.0, height, 0.0], 2.0, STALK);
    for (i, y) in [12.0, 20.0, 28.0, 35.0].into_iter().enumerate() {
        let angle = i as f32 * 2.3 + variant as f32;
        c.blade([0.0, y, 0.0], angle, (5.0, 8.5), 5.0, STALK.lighter(1.1));
    }
    // The face looks to the side and a little up.
    let [_, y, _] = top;
    for a in -20..=20 {
        for b in -20..=20 {
            let (side, up) = (a as f32 * 0.5, b as f32 * 0.5);
            let radius = side.hypot(up);
            let angle = up.atan2(side);
            let petal = 7.6 + 1.5 * (angle * 8.0).cos();
            let front = 2.0 - up * 0.35;
            let at = [front, y + up, side];
            if radius < 4.3 {
                let ring = if radius > 3.1 { 150 } else { 95 };
                c.dot(at, Paint(SEEDS, ring));
                c.dot([at[0] - 1.0, at[1], at[2]], STALK);
                c.dot([at[0] + 1.0, at[1], at[2]], Paint(SEEDS, ring));
            } else if radius < petal {
                let shade = if (angle * 8.0).cos() > 0.2 { 140 } else { 112 };
                c.dot(at, Paint(FLOWER, shade));
            }
        }
    }
}

/// A bush of small leaves, with gaps that let light through.
fn bush(c: &mut Canvas, (radius, height): (f32, f32), paint: Paint) {
    c.stem(
        [0.0; 3],
        [0.0, height * 0.5, 0.0],
        2.0,
        Paint(DEAD_WOOD, 110),
    );
    for _ in 0..(radius * height * 3.2) as u32 {
        let angle = c.random(0.0, TAU);
        let up = c.random(-0.75, 1.0);
        let out = (1.0 - up * up).sqrt() * radius * c.random(0.75, 1.0);
        let at = [
            angle.cos() * out,
            height * (0.5 + 0.5 * up),
            angle.sin() * out,
        ];
        let shade = paint.lighter((0.8 + 0.3 * up) * c.random(0.88, 1.12));
        c.ball(at, [1.5, 1.0, 1.5], shade);
    }
}

fn rose(c: &mut Canvas, variant: usize) {
    bush(c, (9.0, 17.0), Paint(STEM, 105));
    let petal = Paint([FLOWER_RED, PETAL_PINK, PETAL_WHITE][variant], 128);
    for i in 0..6 {
        let angle = i as f32 * 2.4;
        let up = 0.95 - i as f32 * 0.13;
        let out = (1.0 - up * up).sqrt() * 8.5;
        let [x, y, z] = [angle.cos() * out, 9.0 + 9.0 * up, angle.sin() * out];
        c.ball([x, y, z], [2.6, 2.2, 2.6], petal.lighter(0.85));
        c.petals([x, y + 1.2, z], 5, (2.8, 2.4, 1.0), petal.lighter(1.1));
        c.dot([x, y + 2.4, z], petal.lighter(0.6));
    }
}

fn bluebell(c: &mut Canvas, variant: usize) {
    leaves(c, STALK, 5, (13.0, 6.0), 1.8);
    for i in 0..2 + variant as u32 % 2 {
        let angle = i as f32 * 2.1 + 0.3;
        let (height, lean) = (c.random(22.0, 27.0), 7.0);
        c.blade([0.0; 3], angle, (height, lean), 1.0, STALK);
        for bell in 0..4 {
            let t = 0.62 + bell as f32 * 0.12;
            let out = lean * t * t + 1.0;
            let up = height * (t - 0.35 * lean / height * t * t) - 2.0;
            let at = [angle.cos() * out, up, angle.sin() * out];
            c.ball(at, [1.5, 1.9, 1.5], Paint(FLOWER_BLUE, 130));
        }
    }
}

fn toadstool(c: &mut Canvas, foot: Point, (height, radius): (f32, f32), cap: Paint, spots: Paint) {
    let [x, _, z] = foot;
    let width = (radius * 0.45).max(1.0).round();
    c.stem(foot, [x, height, z], width, Paint(MUSHROOM_STEM, 125));
    let reach = radius.ceil() as i32;
    for dy in 0..=reach {
        for dz in -reach..=reach {
            for dx in -reach..=reach {
                let [dx, dy, dz] = [dx, dy, dz].map(|d| d as f32);
                let inside =
                    (dx * dx + dz * dz) / (radius * radius) + (dy / (radius * 0.75)).powi(2);
                if inside > 1.0 {
                    continue;
                }
                // Fixed places for the spots, evenly spread.
                let spotted = inside > 0.6 && {
                    let turn = dz.atan2(dx) * 2.5 + dy * 1.1;
                    turn.sin() > 0.72 || (dx.abs() < 1.1 && dz.abs() < 1.1 && radius > 3.0)
                };
                let paint = if spotted { spots } else { cap };
                let paint = paint.lighter(0.85 + 0.35 * dy / radius);
                c.dot([x + dx, height + dy, z + dz], paint);
            }
        }
    }
}

fn red_mushroom(c: &mut Canvas, variant: usize) {
    let (cap, spots) = (Paint(MUSHROOM_RED, 130), Paint(PETAL_WHITE, 135));
    tuft(c, 4, (4.0, 7.0), 9.0);
    toadstool(c, [0.0; 3], (11.0 + variant as f32, 6.0), cap, spots);
    if variant != 1 {
        toadstool(c, [7.0, 0.0, 3.0], (6.0, 3.4), cap, spots);
    }
}

fn brown_mushroom(c: &mut Canvas, variant: usize) {
    let cap = Paint(BROWN_MUSHROOM, 125);
    for i in 0..3 + variant {
        let angle = i as f32 * 2.4;
        let from = 2.0 + i as f32 * 1.7;
        let foot = [angle.cos() * from, 0.0, angle.sin() * from];
        let size = (c.random(4.0, 10.0), c.random(2.4, 4.4));
        toadstool(c, foot, size, cap, cap.lighter(1.1));
    }
}

fn berry_bush(c: &mut Canvas, variant: usize) {
    bush(c, (10.0, 18.0), GREEN.lighter(0.9));
    let berry = Paint([FLOWER_RED, FLOWER_BLUE, FLOWER_RED][variant], 125);
    for i in 0..16 {
        let up = 0.9 - i as f32 * 0.09;
        let angle = i as f32 * 2.4;
        let out = (1.0 - up * up).max(0.0).sqrt() * 10.4;
        let at = [angle.cos() * out, 9.0 + 9.6 * up, angle.sin() * out];
        c.ball(at, [1.2; 3], berry);
    }
}

/// Flat bits on the ground.
fn litter(c: &mut Canvas, count: u32, size: f32, paints: &[Paint]) {
    for i in 0..count {
        let (angle, from) = (i as f32 * 2.4, (i as f32 / count as f32).sqrt() * 12.0);
        let at = [angle.cos() * from, c.random(0.0, 1.6), angle.sin() * from];
        let paint = paints[i as usize % paints.len()].lighter(c.random(0.85, 1.15));
        let (a, b) = (c.random(size * 0.6, size), c.random(size * 0.4, size * 0.8));
        c.ball(at, [a, 0.6, b], paint);
    }
}

fn fallen_petals(c: &mut Canvas, variant: usize) {
    litter(c, 9 + 4 * variant as u32, 1.5, &[Paint(BLOSSOM, 140)]);
}

fn fallen_leaves(c: &mut Canvas, variant: usize) {
    let paints = [AUTUMN_RED, AUTUMN_ORANGE, AUTUMN_YELLOW].map(|m| Paint(m, 118));
    litter(c, 8 + 4 * variant as u32, 2.3, &paints);
}

fn snowdrop(c: &mut Canvas, variant: usize) {
    leaves(c, STALK, 4, (10.0, 4.0), 1.5);
    for i in 0..2 + variant as u32 {
        let angle = i as f32 * 2.1;
        let [x, y, z] = c.blade([0.0; 3], angle, (16.0, 5.5), 1.0, STALK);
        c.ball([x, y - 2.0, z], [1.6, 2.3, 1.6], Paint(PETAL_WHITE, 140));
    }
}

fn frost_grass(c: &mut Canvas, _: usize) {
    let turn = c.random(0.0, TAU);
    for i in 0..9 {
        let size = (c.random(8.0, 17.0), c.random(2.0, 7.0));
        let shade = Paint(PINE_LEAVES, 150);
        let tip = c.blade([0.0; 3], turn + i as f32 * 2.4, size, 1.4, shade);
        c.ball(tip, [1.0, 1.4, 1.0], Paint(SNOW, 128));
    }
}

fn dead_bush(c: &mut Canvas, variant: usize) {
    let wood = Paint(DEAD_WOOD, 130);
    for i in 0..6 + variant {
        let angle = i as f32 * 2.4;
        let size = (c.random(11.0, 20.0), c.random(4.0, 10.0));
        let [x, y, z] = c.blade([0.0; 3], angle, size, 1.3, wood);
        for fork in [-0.8, 0.8] {
            let from = [x * 0.6, y * 0.72, z * 0.6];
            c.blade(from, angle + fork, (6.0, 4.0), 1.0, wood);
        }
    }
}

fn aloe(c: &mut Canvas, variant: usize) {
    for (count, length, lean) in [(8, 8.0, 12.0), (6, 13.0, 8.0), (4, 16.0, 3.0)] {
        for i in 0..count {
            let angle = (i as f32 + lean * 0.1) * TAU / count as f32;
            c.blade([0.0; 3], angle, (length, lean), 3.6, Paint(CACTUS, 150));
        }
    }
    if variant == 0 {
        let top = c.stem([0.0; 3], [0.0, 24.0, 0.0], 1.0, STALK);
        c.ball(top, [1.8, 5.0, 1.8], Paint(AUTUMN_ORANGE, 135));
    }
}

fn barrel_cactus(c: &mut Canvas, variant: usize) {
    let radius = 6.0 + variant as f32;
    for y in 0..(radius * 1.9) as i32 {
        let up = (y as f32 - radius * 0.8) / radius;
        let half = (1.0 - (up / 1.12).powi(2)).max(0.0).sqrt() * radius;
        for i in 0..160 {
            let angle = i as f32 * TAU / 160.0;
            // Ribs, with pale spines on them.
            let rib = (angle * 10.0).cos();
            let at = |r: f32| [angle.cos() * r, y as f32, angle.sin() * r];
            let mut r = 0.0;
            while r < half + 0.6 * rib {
                c.dot(at(r), Paint(CACTUS, if rib > 0.0 { 140 } else { 88 }));
                r += 0.5;
            }
            if rib > 0.95 && y % 3 == 0 {
                c.dot(at(half + 1.3), Paint(PETAL_WHITE, 115));
            }
        }
    }
    if variant != 1 {
        let top = [0.0, radius * 1.85, 0.0];
        c.petals(top, 6, (3.4, 2.0, 2.0), Paint(PETAL_PINK, 140));
        c.dot([0.0, radius * 1.85 + 1.0, 0.0], Paint(FLOWER, 140));
    }
}

fn moonbell(c: &mut Canvas, variant: usize) {
    leaves(c, GREEN.lighter(1.15), 5, (11.0, 8.0), 2.6);
    let height = [38.0, 44.0, 32.0][variant];
    // The stem bends over, and the lantern hangs from it.
    let angle = c.random(0.0, TAU);
    let (sin, cos) = angle.sin_cos();
    for i in 0..=80 {
        let t = i as f32 / 80.0;
        let bow = (t - 0.7).max(0.0) / 0.3;
        let out = 2.0 * t + 6.5 * bow;
        let up = height * t - 7.0 * bow * bow;
        let paint = Paint(MAGIC_WOOD, 150).lighter(0.7 + 0.5 * t);
        c.dot([cos * out, up, sin * out], paint);
    }
    let [x, y, z] = [cos * 8.5, height - 10.0, sin * 8.5];
    c.ball([x, y, z], [2.9, 3.6, 2.9], Paint(MAGIC_GLOW, 135));
    c.petals(
        [x, y - 3.0, z],
        5,
        (3.6, 2.2, -1.5),
        Paint(MAGIC_LEAVES, 150),
    );
    c.ball([x, y - 3.5, z], [1.0, 1.6, 1.0], Paint(FLOWER_GLOW, 150));
}

fn crystal_flower(c: &mut Canvas, variant: usize) {
    leaves(c, GREEN.lighter(1.15), 4, (8.0, 7.0), 2.4);
    for i in 0..1 + variant {
        let angle = i as f32 * 2.4;
        let height = 17.0 - 3.5 * i as f32;
        let [x, y, z] = c.blade(
            [0.0; 3],
            angle,
            (height, 5.5 * i as f32),
            1.2,
            GREEN.lighter(1.15),
        );
        let petal = Paint(PETAL_PURPLE, 150);
        c.petals([x, y, z], 6, (6.0, 3.0, 2.5), petal.lighter(0.8));
        c.petals([x, y + 1.0, z], 5, (4.0, 2.6, 3.5), petal.lighter(1.15));
        c.ball([x, y + 2.2, z], [1.3, 2.2, 1.3], Paint(FLOWER_GLOW, 140));
    }
}

fn curly_fern(c: &mut Canvas, variant: usize) {
    for i in 0..4 + variant {
        let angle = i as f32 * TAU / (4 + variant) as f32;
        let (sin, cos) = angle.sin_cos();
        let height = c.random(18.0, 32.0);
        let lean = c.random(3.0, 6.0);
        for step in 0..60 {
            let t = step as f32 / 60.0;
            let at = [cos * lean * t * t, height * t, sin * lean * t * t];
            c.ball(at, [0.8; 3], GREEN.lighter(0.75 + 0.45 * t));
        }
        // It ends in a spiral, with a bright tip inside.
        let middle = (lean + 3.6, height);
        for step in 0..70 {
            let turn = step as f32 * 0.14;
            let radius = 3.6 * (1.0 - step as f32 / 80.0);
            let out = middle.0 - turn.cos() * radius;
            let up = middle.1 + turn.sin() * radius;
            let paint = match step {
                60.. => Paint(MAGIC_GLOW, 140),
                _ => GREEN.lighter(1.2),
            };
            c.ball([cos * out, up, sin * out], [0.7; 3], paint);
        }
    }
}

fn glow_mushroom(c: &mut Canvas, variant: usize) {
    let cap = Paint(
        [MUSHROOM_GLOW, MUSHROOM_PURPLE, MUSHROOM_GLOW][variant],
        115,
    );
    let spots = Paint(MUSHROOM_GLOW, 170);
    for i in 0..4 {
        let angle = i as f32 * 2.4 + variant as f32;
        let from = 1.0 + i as f32 * 2.6;
        let foot = [angle.cos() * from, 0.0, angle.sin() * from];
        let size = (c.random(5.0, 15.0), c.random(2.6, 4.6));
        toadstool(c, foot, size, cap, spots);
    }
}

fn puffball(c: &mut Canvas, variant: usize) {
    for i in 0..3 + variant {
        let angle = i as f32 * 2.4;
        let size = (c.random(16.0, 40.0), c.random(3.0, 8.0));
        let [x, y, z] = c.blade([0.0; 3], angle, size, 1.0, Paint(MUSHROOM_STEM, 120));
        c.ball([x, y, z], [2.2; 3], Paint(PETAL_WHITE, 120));
        // Seeds that stand out all around.
        for k in 0..14 {
            let up = 1.0 - k as f32 / 6.5;
            let out = (1.0 - up * up).max(0.0).sqrt();
            let turn = k as f32 * 2.4;
            let at = [
                x + turn.cos() * out * 3.8,
                y + up * 3.8,
                z + turn.sin() * out * 3.8,
            ];
            c.dot(at, Paint(PETAL_PINK, 160));
        }
    }
}

fn reed(c: &mut Canvas, variant: usize) {
    for i in 0..7 {
        let size = (c.random(26.0, 44.0), c.random(2.0, 8.0));
        c.blade([0.0; 3], i as f32 * 2.4, size, 1.8, Paint(REED, 130));
    }
    for i in 0..2 + variant {
        let angle = i as f32 * 2.2 + 0.7;
        let (x, z) = (angle.cos() * 4.5, angle.sin() * 4.5);
        let top = c.random(38.0, 54.0);
        c.stem([x * 0.4, 0.0, z * 0.4], [x, top, z], 1.0, Paint(REED, 115));
        c.ball([x, top - 7.0, z], [1.7, 5.0, 1.7], Paint(SEEDS, 125));
    }
}

fn lily(c: &mut Canvas, variant: usize) {
    let pads = [(0.0, 0.0, 9.0), (7.0, 7.0, 4.5), (-8.0, 6.0, 4.0)];
    for (x, z, radius) in pads.into_iter().take(1 + variant) {
        for i in -20..=20 {
            for k in -20..=20 {
                let (dx, dz) = (i as f32 * 0.5, k as f32 * 0.5);
                let r = dx.hypot(dz);
                let angle = dz.atan2(dx);
                // A notch, and veins from the middle.
                if r > radius || angle.abs() < 0.32 {
                    continue;
                }
                let vein = (angle * 5.0).cos().abs() > 0.96 || r > radius - 1.0;
                let shade = if vein { 150 } else { 120 };
                c.dot([x + dx, 0.0, z + dz], Paint(LILY_PAD, shade));
            }
        }
    }
    if variant != 1 {
        c.petals([-1.0, 1.0, 0.0], 8, (4.6, 2.2, 1.8), Paint(PETAL_PINK, 128));
        c.petals(
            [-1.0, 1.5, 0.0],
            6,
            (3.2, 2.0, 3.0),
            Paint(PETAL_WHITE, 140),
        );
        c.ball([-1.0, 2.5, 0.0], [1.0; 3], Paint(FLOWER, 140));
    }
}
