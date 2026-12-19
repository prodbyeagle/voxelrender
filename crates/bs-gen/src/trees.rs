//! The shapes of trees, cacti and giant mushrooms.

use crate::biome::{Biome, TreeKind};
use crate::noise::{hash, perlin};
use bs_world::{Voxel, materials::AIR};

/// Levels where voxels are small enough to show trunks.
const TRUNK_LEVELS: usize = 4;

#[derive(Clone, Copy, Debug)]
pub struct Tree {
    pub kind: TreeKind,
    pub x: i32,
    /// Height of the ground.
    pub base: i32,
    pub z: i32,
    /// Height of the trunk. Crowns are centered there, or hang from there.
    trunk: i32,
    /// No part is further from the middle than this.
    pub radius: i32,
    trunk_material: Voxel,
    leaves: Voxel,
    /// The second material of mushrooms, for spots.
    spots: Voxel,
    seed: u32,
}

impl Tree {
    /// The largest radius that any tree can have.
    pub const MAX_RADIUS: i32 = 46;

    /// `h` decides about everything that differs between trees of a biome.
    pub fn new(biome: &Biome, at: [i32; 3], h: u32, seed: u32) -> Self {
        let pick = |bits: u32, count: usize| (bits & 0xFF) as usize * count / 256;
        let between =
            |bits: u32, min: i32, max: i32| min + (bits & 0xFF) as i32 * (max - min) / 256;
        let h2 = hash(seed, h as i32, 1, 0);
        let kind = biome.kinds[pick(h2, biome.kinds.len())];
        let (trunk, radius) = match kind {
            TreeKind::Round => (between(h, 46, 80), between(h >> 8, 26, 42)),
            TreeKind::Tall => (between(h, 76, 112), between(h >> 8, 16, 23)),
            TreeKind::Pine => (between(h, 95, 175), between(h >> 8, 26, 38)),
            TreeKind::Umbrella => (between(h, 62, 88), between(h >> 8, 34, 46)),
            TreeKind::Cactus => (between(h, 24, 52), 14),
            TreeKind::Mushroom => (between(h, 44, 130), between(h >> 8, 20, 46)),
        };
        let leaf = pick(h2 >> 8, biome.leaves.len());
        Self {
            kind,
            x: at[0],
            base: at[1],
            z: at[2],
            trunk,
            radius,
            trunk_material: biome.trunk,
            leaves: if kind == TreeKind::Mushroom {
                biome.leaves[0]
            } else {
                biome.leaves[leaf]
            },
            spots: *biome.leaves.last().expect("biomes have leaves"),
            seed,
        }
    }

    /// Nothing is above this.
    pub fn top(&self) -> i32 {
        let crown = match self.kind {
            TreeKind::Round => self.radius,
            TreeKind::Tall => self.radius * 2,
            TreeKind::Pine => 4,
            TreeKind::Umbrella => 12,
            TreeKind::Cactus => 2,
            TreeKind::Mushroom => self.radius * 2 / 3,
        };
        self.base + self.trunk + crown
    }

    /// The material at a world position, which is the middle of a voxel of some level.
    pub fn voxel(&self, level: usize, [x, y, z]: [i32; 3]) -> Voxel {
        let (dx, dy, dz) = (x - self.x, y - self.base, z - self.z);
        let flat = dx * dx + dz * dz;
        if flat > (self.radius + (1 << level)).pow(2) || dy < -8 {
            return AIR;
        }
        // The trunks of pines end inside of their tips.
        let trunk = match self.kind {
            TreeKind::Pine => self.trunk * 4 / 5,
            _ => self.trunk,
        };
        if level < TRUNK_LEVELS && dy < trunk && self.is_trunk(level, dy, flat) {
            return self.trunk_material;
        }
        let noise = |size: f64| {
            let [x, y, z] = [x, y, z].map(|c| f64::from(c) / size);
            perlin(self.seed ^ 0x1EAF, x, y, z)
        };
        // Clumps and holes blur into their average at a distance.
        let clumps = || if level < 3 { noise(11.0) } else { 0.0 };
        let holes = || match level {
            0 => (hash(self.seed, x, y, z) & 0xFF) as f32 / 256.0,
            _ => 0.5,
        };
        let r2 = (self.radius * self.radius) as f32;
        let filled = match self.kind {
            TreeKind::Round => {
                let up = (dy - self.trunk) * 4 / 3;
                let distance = (flat + up * up) as f32 / r2;
                distance < 1.0 && clumps() + holes() * 0.35 > distance * 0.9 - 0.15
            }
            TreeKind::Tall => {
                let up = (dy - self.trunk) as f32 * 0.5;
                let distance = (flat as f32 + up * up) / r2;
                distance < 1.0 && clumps() + holes() * 0.4 > distance * 0.9 - 0.2
            }
            TreeKind::Pine => {
                // Tiers of branches that get narrower towards the top and droop at their ends.
                const TIER: i32 = 15;
                let bottom = self.trunk / 6;
                let share = (dy - bottom) as f32 / (self.trunk + 4 - bottom) as f32;
                let within = if level < 3 {
                    1.0 - (dy - bottom).rem_euclid(TIER) as f32 / TIER as f32
                } else {
                    0.5
                };
                let radius = self.radius as f32 * (1.0 - share) * (0.5 + 0.5 * within);
                (0.0..1.0).contains(&share)
                    && (flat as f32).sqrt() < radius + 1.5 + (holes() - 0.5) * 5.0
            }
            TreeKind::Umbrella => {
                let up = (dy - self.trunk) as f32 / 9.0;
                let distance = flat as f32 / r2 + up * up;
                distance < 1.0 && clumps() + holes() * 0.4 > distance * 0.8 - 0.25
            }
            TreeKind::Cactus => self.is_cactus_arm(dx, dy, dz),
            TreeKind::Mushroom => return self.cap(level, dy, flat, noise),
        };
        if filled { self.leaves } else { AIR }
    }

    fn is_trunk(&self, level: usize, dy: i32, flat: i32) -> bool {
        // Keep trunks visible where voxels are a bit wider than they are. They start below
        // ground, so that slopes do not expose their undersides.
        let half = (1 << level) / 2;
        let flare = (12 - dy).max(0);
        let size = match self.kind {
            TreeKind::Round => 10 + flare,
            TreeKind::Tall => 6 + flare / 2,
            TreeKind::Pine => 9 + flare,
            TreeKind::Umbrella => 8 + flare,
            TreeKind::Cactus => 14,
            TreeKind::Mushroom => {
                let radius = 3 + self.radius / 9;
                radius * radius + flare * 3
            }
        };
        flat <= size.max(half * half)
    }

    /// Two arms that reach out to the side and then grow upwards.
    fn is_cactus_arm(&self, dx: i32, dy: i32, dz: i32) -> bool {
        let (along, across) = if self.seed ^ self.x as u32 & 1 == 0 {
            (dx, dz)
        } else {
            (dz, dx)
        };
        [(1, self.trunk * 2 / 5), (-1, self.trunk * 3 / 5)]
            .into_iter()
            .any(|(side, height)| {
                let along = along * side;
                let up = dy - height;
                let out = (0..=10).contains(&along) && up * up + across * across <= 5;
                let rise = (0..=14).contains(&up) && (along - 10).pow(2) + across * across <= 5;
                out || rise
            })
    }

    /// The cap of a mushroom: a dome that is hollow from below.
    fn cap(&self, level: usize, dy: i32, flat: i32, noise: impl Fn(f64) -> f32) -> Voxel {
        let height = self.radius as f32 * 0.62;
        let rim = self.trunk as f32 - height * 0.35;
        let up = (dy as f32 - rim) / height;
        let out = flat as f32 / (self.radius * self.radius) as f32;
        let shell = if level < 3 { 0.72 } else { 0.4 };
        let inner = up / shell;
        if up < 0.0 || out + up * up > 1.0 || out / shell + inner * inner < 1.0 {
            return AIR;
        }
        let spotted = level < 5 && noise(13.0) > 0.28;
        if spotted { self.spots } else { self.leaves }
    }
}
