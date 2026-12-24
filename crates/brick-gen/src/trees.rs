//! The shapes of trees, cacti and giant mushrooms.

use crate::biome::{Biome, TreeKind};
use crate::noise::{hash, perlin};
use brick_world::{Scale, Voxel, materials::AIR};

/// Trunks are shown where voxels are no wider than this, in meters. Where they are wider, a trunk
/// would be a pillar as wide as its crown, so crowns stand on the ground instead.
const TRUNK_VOXELS: f32 = 1.2;
/// Shapes get simpler where voxels are wider than this. See [`Tree::coarse_voxel`].
const FINE_VOXELS: f32 = 0.3;
/// Crowns are ragged. Seen from afar, they cover as much as a smooth one of this share of their
/// size.
const SMOOTH_CROWN: f32 = 0.9;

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
    scale: Scale,
    /// Levels with trunks, with fine shapes, and with spots on mushrooms. See `Scale::levels`.
    trunk_levels: u8,
    fine_levels: u8,
    spot_levels: u8,
}

impl Tree {
    /// The largest radius that any tree can have, in steps of 5 cm.
    pub const MAX_RADIUS: i32 = 46;

    /// `h` decides about everything that differs between trees of a biome.
    pub fn new(biome: &Biome, at: [i32; 3], h: u32, seed: u32, scale: Scale) -> Self {
        let pick = |bits: u32, count: usize| (bits & 0xFF) as usize * count / 256;
        let between = |bits: u32, min: i32, max: i32| {
            let share = (bits & 0xFF) as f32 / 256.0;
            ((min as f32 + share * (max - min) as f32) * scale.fine()) as i32
        };
        let h2 = hash(seed, h as i32, 1, 0);
        let kind = biome.kinds[pick(h2, biome.kinds.len())];
        let (trunk, radius) = match kind {
            TreeKind::Round => (between(h, 46, 80), between(h >> 8, 26, 42)),
            TreeKind::Tall => (between(h, 76, 112), between(h >> 8, 16, 23)),
            TreeKind::Pine => (between(h, 95, 175), between(h >> 8, 26, 38)),
            TreeKind::Umbrella => (between(h, 62, 88), between(h >> 8, 34, 46)),
            TreeKind::Cactus => (between(h, 24, 52), scale.size(14)),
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
            scale,
            trunk_levels: scale.levels(TRUNK_VOXELS) as u8,
            fine_levels: scale.levels(FINE_VOXELS) as u8,
            spot_levels: scale.levels(1.2) as u8,
        }
    }

    pub fn trunk_material(&self) -> Voxel {
        self.trunk_material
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
        if level >= usize::from(self.fine_levels) {
            return self.coarse_voxel(level, [x, y, z]);
        }
        let (dx, dy, dz) = (x - self.x, y - self.base, z - self.z);
        let fine = self.scale.fine();
        let flat = dx * dx + dz * dz;
        if flat > (self.radius + (1 << level)).pow(2) || dy < -self.scale.size(8) {
            return AIR;
        }
        // The trunks of pines end inside of their tips.
        let trunk = match self.kind {
            TreeKind::Pine => self.trunk * 4 / 5,
            _ => self.trunk,
        };
        // One column is always trunk, however the voxels line up with it.
        let on_axis = x >> level == self.x >> level && z >> level == self.z >> level;
        if dy < trunk && (on_axis || self.is_trunk(level, dy, flat)) {
            return self.trunk_material;
        }
        let noise = |size: f64| {
            let [x, y, z] = [x, y, z].map(|c| f64::from(c) / (size * f64::from(fine)));
            perlin(self.seed ^ 0x1EAF, x, y, z)
        };
        let clumps = || noise(11.0);
        // Holes blur into their average at a distance.
        let holes = || {
            if level > 1 {
                return 0.5;
            }
            let [x, y, z] = [x, y, z].map(|c| c.div_euclid(self.scale.size(2)));
            (hash(self.seed, x, y, z) & 0xFF) as f32 / 256.0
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
                let tier = self.scale.size(15);
                let bottom = self.trunk / 6;
                let share = (dy - bottom) as f32 / (self.trunk + 4 - bottom) as f32;
                let within = 1.0 - (dy - bottom).rem_euclid(tier) as f32 / tier as f32;
                let radius = self.radius as f32 * (1.0 - share) * (0.5 + 0.5 * within);
                (0.0..1.0).contains(&share)
                    && (flat as f32).sqrt() < radius + (1.5 + (holes() - 0.5) * 5.0) * fine
            }
            TreeKind::Umbrella => {
                let up = (dy - self.trunk) as f32 / (9.0 * fine);
                let distance = flat as f32 / r2 + up * up;
                distance < 1.0 && clumps() + holes() * 0.4 > distance * 0.8 - 0.25
            }
            TreeKind::Cactus => self.is_cactus_arm(dx, dy, dz),
            TreeKind::Mushroom => return self.cap(dy, flat, noise),
        };
        if filled { self.leaves } else { AIR }
    }

    /// The same where voxels are about as big as the parts of a tree. Looking up single points of
    /// the fine shape would miss crowns or trunks, depending on how the voxels line up. So parts
    /// are a whole number of voxels wide and high here, and move to where they fit the grid.
    fn coarse_voxel(&self, level: usize, [x, y, z]: [i32; 3]) -> Voxel {
        let step = 1 << level;
        let dy = y - self.base;
        // Deep enough for slopes, as the ground may be lower in the middle of the voxel.
        if dy < -self.scale.size(8).max(step) {
            return AIR;
        }
        let on_axis = x >> level == self.x >> level && z >> level == self.z >> level;
        let (radius, trunk) = (self.radius as f32, self.trunk as f32);
        let crown = SMOOTH_CROWN * radius;
        // The middle and half the size of a part along one axis, for its middle and full size.
        let fit = |middle: i32, size: f32, least: i32| {
            let count = ((size / step as f32).round() as i32).max(least);
            let middle = if count % 2 == 0 {
                (middle + step / 2) >> level << level
            } else {
                (middle >> level << level) + step / 2
            };
            (middle, (count * step / 2) as f32)
        };
        // Crowns are wider than their trunks.
        let has_trunk = level < usize::from(self.trunk_levels);
        let least = if has_trunk { 2 } else { 1 };
        let width = match self.kind {
            TreeKind::Mushroom => radius,
            // They are far flatter than one voxel here.
            TreeKind::Umbrella if !has_trunk => crown * 0.75,
            _ => crown,
        };
        let (middle_x, half) = fit(self.x, width * 2.0, least);
        let (middle_z, _) = fit(self.z, width * 2.0, least);
        let (dx, dz) = ((x - middle_x) as f32, (z - middle_z) as f32);
        let out = (dx * dx + dz * dz) / (half * half);
        if !has_trunk {
            // Only as high as it takes to cover as much as the whole tree does, or forests would
            // look like posts. That is one voxel above the ground, and sometimes two.
            let height = match self.kind {
                TreeKind::Cactus => return AIR,
                TreeKind::Pine | TreeKind::Tall => self.trunk * 3 / 5,
                _ => 0,
            };
            let is_here = out < 1.0 && dy <= height.max(step);
            return if is_here { self.leaves } else { AIR };
        }

        // What was added to the width is taken from the height, so that the area stays the same.
        let is_round = |middle: f32, height: f32| {
            let (middle, half) = fit(self.base + middle as i32, height * width / half, 1);
            let up = (y - middle) as f32 / half;
            out + up * up < 1.0
        };
        let is_crown = match self.kind {
            TreeKind::Round => is_round(trunk, crown * 1.5),
            TreeKind::Tall => is_round(trunk, crown * 4.0),
            TreeKind::Umbrella => is_round(trunk, self.scale.fine() * 18.0 * SMOOTH_CROWN),
            TreeKind::Pine => {
                let bottom = trunk / 6.0;
                let share = (dy as f32 - bottom) / (trunk + 4.0 - bottom);
                (0.0..1.0).contains(&share) && (on_axis || out.sqrt() < 1.0 - share)
            }
            // The dome of `cap`, but not hollow.
            TreeKind::Mushroom => is_round(trunk + radius * 0.1, radius * 0.5),
            TreeKind::Cactus => false,
        };
        if is_crown {
            let is_spot = || {
                let size = 13.0 * f64::from(self.scale.fine());
                let [x, y, z] = [x, y, z].map(|c| f64::from(c) / size);
                perlin(self.seed ^ 0x1EAF, x, y, z) > 0.28
            };
            let has_spots =
                self.kind == TreeKind::Mushroom && level < usize::from(self.spot_levels);
            if has_spots && is_spot() {
                self.spots
            } else {
                self.leaves
            }
        } else if on_axis && dy < self.trunk {
            self.trunk_material
        } else {
            AIR
        }
    }

    fn is_trunk(&self, level: usize, dy: i32, flat: i32) -> bool {
        // Keep trunks visible where voxels are a bit wider than they are. They start below
        // ground, so that slopes do not expose their undersides.
        let half = (1 << level) / 2;
        let fine = self.scale.fine();
        let dy = (dy as f32 / fine) as i32;
        let flare = (12 - dy).max(0);
        let size = match self.kind {
            TreeKind::Round => 10 + flare,
            TreeKind::Tall => 6 + flare / 2,
            TreeKind::Pine => 9 + flare,
            TreeKind::Umbrella => 8 + flare,
            TreeKind::Cactus => 14,
            TreeKind::Mushroom => {
                let radius = 3 + (self.radius as f32 / (9.0 * fine)) as i32;
                radius * radius + flare * 3
            }
        };
        flat as f32 <= (size as f32 * fine * fine).max((half * half) as f32)
    }

    /// Two arms that reach out to the side and then grow upwards.
    fn is_cactus_arm(&self, dx: i32, dy: i32, dz: i32) -> bool {
        let [dx, dy, dz] = [dx, dy, dz].map(|d| (d as f32 / self.scale.fine()).floor() as i32);
        let trunk = (self.trunk as f32 / self.scale.fine()) as i32;
        let (along, across) = if self.seed ^ self.x as u32 & 1 == 0 {
            (dx, dz)
        } else {
            (dz, dx)
        };
        [(1, trunk * 2 / 5), (-1, trunk * 3 / 5)]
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
    fn cap(&self, dy: i32, flat: i32, noise: impl Fn(f64) -> f32) -> Voxel {
        let height = self.radius as f32 * 0.62;
        let rim = self.trunk as f32 - height * 0.35;
        let up = (dy as f32 - rim) / height;
        let out = flat as f32 / (self.radius * self.radius) as f32;
        let shell = 0.72;
        let inner = up / shell;
        if up < 0.0 || out + up * up > 1.0 || out / shell + inner * inner < 1.0 {
            return AIR;
        }
        if noise(13.0) > 0.28 {
            self.spots
        } else {
            self.leaves
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRUNK: Voxel = 1;
    const LEAVES: Voxel = 2;

    /// A tree of common size, in steps of 5 cm.
    fn tree(kind: TreeKind, scale: Scale, [x, z]: [i32; 2]) -> Tree {
        let (trunk, radius) = match kind {
            TreeKind::Round => (63, 34),
            TreeKind::Tall => (94, 20),
            TreeKind::Pine => (135, 32),
            TreeKind::Umbrella => (75, 40),
            TreeKind::Cactus => (38, 14),
            TreeKind::Mushroom => (87, 33),
        };
        Tree {
            kind,
            x,
            base: 0,
            z,
            trunk: scale.size(trunk),
            radius: scale.size(radius),
            trunk_material: TRUNK,
            leaves: LEAVES,
            spots: LEAVES,
            seed: 7,
            scale,
            trunk_levels: scale.levels(TRUNK_VOXELS) as u8,
            fine_levels: scale.levels(FINE_VOXELS) as u8,
            spot_levels: scale.levels(1.2) as u8,
        }
    }

    /// Square meters of trunk and of leaves that are seen from the side. Panics if there is a gap
    /// between the ground and the crown.
    fn seen(tree: &Tree, level: usize) -> [f32; 2] {
        let step = 1 << level;
        let around = |at: i32| {
            let cells = (tree.radius + step) / step + 1;
            (-cells..=cells).map(move |i| (((at >> level) + i) << level) + step / 2)
        };
        let mut areas = [0.0; 2];
        let mut rows = Vec::new();
        for y in (0..=tree.top() / step + 1).map(|i| i * step + step / 2) {
            let mut is_filled = false;
            for x in around(tree.x) {
                let first = around(tree.z)
                    .map(|z| tree.voxel(level, [x, y, z]))
                    .find(|voxel| *voxel != AIR);
                if let Some(voxel) = first {
                    is_filled = true;
                    areas[usize::from(voxel - TRUNK)] +=
                        (step as f32 * tree.scale.meters()).powi(2);
                }
            }
            rows.push(is_filled);
        }
        let height = rows.iter().rposition(|filled| *filled).map_or(0, |i| i + 1);
        // Single leaves may stick out at the top.
        let height = height.min((tree.trunk / step) as usize + 1);
        assert!(
            height > 0 && rows[..height].iter().all(|filled| *filled),
            "{:?} at {}, {} has gaps at level {level}: {rows:?}",
            tree.kind,
            tree.x,
            tree.z
        );
        areas
    }

    #[test]
    fn trees_look_alike_at_every_level() {
        for size in [5.0, 7.5, 10.0, 15.0] {
            let scale = Scale::from_centimeters(size);
            for kind in [
                TreeKind::Round,
                TreeKind::Tall,
                TreeKind::Pine,
                TreeKind::Umbrella,
                TreeKind::Mushroom,
            ] {
                let [fine_trunk, fine] = seen(&tree(kind, scale, [0, 0]), 0);
                for level in scale.levels(FINE_VOXELS)..scale.levels(3.2) {
                    // However the voxels line up with the tree.
                    for i in 0..64 {
                        let at = [i * 5 % 64, i * 11 % 64];
                        let [trunk, leaves] = seen(&tree(kind, scale, at), level);
                        let name = format!("{kind:?} at {at:?}, level {level}, {size} cm");
                        // Flat crowns are at least one voxel high, which can be twice too much, and
                        // no crown is smaller than a voxel.
                        let share = leaves / fine;
                        let voxel = (scale.meters() * (1 << level) as f32).powi(2);
                        let fits = share > 0.6 && (share < 2.6 || leaves <= voxel);
                        assert!(fits, "{name}: crown {share:.2}");
                        // Tall mushrooms have more stem than cap from close by, too.
                        let most = leaves.max(fine_trunk * 1.5);
                        assert!(trunk <= most, "{name}: trunk {trunk}, crown {leaves}");
                    }
                }
            }
        }
    }
}
