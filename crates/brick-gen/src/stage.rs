//! The testing ground: a flat world with everything in one place that particles have to get along with.
//! There is a wall to hide behind, a roof to be dry under, a pool, stairs, a tree, a dark room and a
//! strip of every kind of ground. Effects are shown on stands in front of a dark wall.
//!
//! All lengths are in meters. Looking along -z, +x is to the right.

use brick_world::{BRICK_SIZE, Voxel, Voxels, materials::*};

/// Height of the ground, and of the bottom of the pool.
const FLOOR: f32 = 0.3;
const POOL_FLOOR: f32 = -0.9;
/// Nothing is higher or further away.
const TOP: f32 = 7.0;
const REACH: f32 = 18.0;
/// Effects stand this far apart, on stands this wide and high.
const STAND_GAP: f32 = 1.7;
const STAND: f32 = 0.6;
const STANDS: usize = 7;

/// From where one sees all stands: a place for the feet.
pub const START: [f32; 3] = [0.0, FLOOR, 4.4];

/// The middle of the top of every stand, from left to right.
pub fn stands() -> [[f32; 3]; STANDS] {
    std::array::from_fn(|i| {
        let aside = i as f32 - (STANDS / 2) as f32;
        [aside * STAND_GAP, FLOOR + STAND * 0.5, -1.0]
    })
}

enum Shape {
    /// Two corners.
    Box([f32; 3], [f32; 3]),
    /// The middle and the radius.
    Ball([f32; 3], f32),
}

impl Shape {
    fn contains(&self, at: [f32; 3]) -> bool {
        match self {
            Self::Box(from, to) => (0..3).all(|a| (from[a]..to[a]).contains(&at[a])),
            Self::Ball(middle, radius) => {
                let square: f32 = (0..3).map(|a| (at[a] - middle[a]).powi(2)).sum();
                square < radius * radius
            }
        }
    }
}

pub(crate) struct Stage {
    /// Later ones replace earlier ones. Air carves.
    parts: Vec<(Shape, Voxel)>,
}

impl Stage {
    pub fn new() -> Self {
        let mut parts = Vec::new();
        let mut block = |from, to, material| parts.push((Shape::Box(from, to), material));
        // Behind the stands. Things that glow need something dark behind them.
        block([-8.5, 0.0, -4.6], [8.5, 3.9, -4.0], DARK_WOOD);
        for [x, top, z] in stands() {
            let half = STAND * 0.5;
            block([x - half, 0.0, z - half], [x + half, top, z + half], STONE);
        }
        // A strip of every ground, for what is kicked up from it.
        let grounds = [GRASS, DIRT, SAND, SNOW, STONE, RED_SAND, WOOD, MYCELIUM];
        for (i, material) in grounds.into_iter().enumerate() {
            let x = i as f32 * 1.5 - 6.0;
            block([x, 0.0, 1.5], [x + 1.5, FLOOR, 3.0], material);
        }
        // A roof on four posts, and a wall with a window.
        for x in [9.6, 14.7] {
            for z in [-5.0, -0.6] {
                block([x, 0.0, z], [x + 0.3, 2.9, z + 0.3], WOOD);
            }
        }
        block([9.3, 2.9, -5.3], [15.3, 3.1, 0.0], DARK_WOOD);
        block([9.6, 0.0, -5.0], [15.0, 2.9, -4.7], WOOD);
        block([11.4, 1.0, -5.1], [13.2, 2.1, -4.6], AIR);
        // A dark room with a door, and a crystal inside.
        block([-15.6, 0.0, -13.0], [-9.6, 3.0, -7.6], STONE);
        block([-15.3, FLOOR, -12.7], [-9.9, 2.7, -7.9], AIR);
        block([-13.2, FLOOR, -8.2], [-12.0, 2.1, -7.4], AIR);
        block([-15.0, FLOOR, -12.4], [-14.7, 0.9, -12.1], CRYSTAL);
        // Lava behind a low wall.
        block([10.5, 0.0, -13.0], [13.5, 0.6, -10.0], STONE);
        block([10.8, 0.15, -12.7], [13.2, 0.45, -10.3], LAVA);
        block([10.8, 0.45, -12.7], [13.2, 0.6, -10.3], AIR);
        // A tree that loses its leaves.
        block([-0.2, 0.0, -9.2], [0.2, 4.0, -8.8], CHERRY_WOOD);
        for (middle, radius) in [
            ([0.0, 5.0, -9.0], 1.7),
            ([1.3, 4.4, -8.4], 1.1),
            ([-1.4, 4.5, -9.3], 1.2),
        ] {
            parts.push((Shape::Ball(middle, radius), BLOSSOM));
        }
        Self { parts }
    }

    /// Height of the ground.
    pub fn height(x: f32, z: f32) -> f32 {
        if (-15.0..-9.6).contains(&x) && (-4.5..1.5).contains(&z) {
            POOL_FLOOR
        } else if (9.6..15.0).contains(&x) && (3.0..6.0).contains(&z) {
            // Stairs up to a platform.
            FLOOR + 0.15 * ((x - 9.6) / 0.45).floor().min(9.0)
        } else {
            FLOOR
        }
    }

    /// Highest point, in meters, for bricks that reach into the testing ground.
    pub fn top(from: [f32; 2], to: [f32; 2]) -> Option<f32> {
        let inside = from.iter().all(|c| *c < REACH) && to.iter().all(|c| *c > -REACH);
        inside.then_some(TOP)
    }

    /// Puts everything into a brick whose lowest corner is at `corner`, with voxels of some width.
    pub fn build(&self, corner: [f32; 3], voxel: f32, voxels: &mut Voxels) {
        for (i, slot) in voxels.iter_mut().enumerate() {
            let place = [
                i % BRICK_SIZE,
                i / BRICK_SIZE % BRICK_SIZE,
                i / BRICK_SIZE / BRICK_SIZE,
            ];
            let at = std::array::from_fn(|a| corner[a] + (place[a] as f32 + 0.5) * voxel);
            let found = self
                .parts
                .iter()
                .rev()
                .find(|(shape, _)| shape.contains(at));
            if let Some((_, material)) = found {
                *slot = *material;
            }
        }
    }
}
