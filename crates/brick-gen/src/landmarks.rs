//! Things that stand out in the land: rocks, arches, stone circles, giant trees and crystals.
//!
//! They are made of voxels like trees, and have a grid of their own, see `terrain`. Their shapes
//! are distances to simple bodies, in meters. Voxels where the distance is below 0 are filled.

use crate::biome::Biome;
use crate::noise::{hash, perlin};
use brick_world::{
    Scale, Voxel,
    materials::{AIR, CRYSTAL, ICE},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LandmarkKind {
    /// A few boulders, overgrown on top.
    Boulders,
    /// A pillar of rock with a wide head.
    Spire,
    /// A bridge of rock.
    Arch,
    /// Standing stones in a ring.
    Circle,
    /// A tree several times as big as all others.
    GiantTree,
    /// A fallen, overgrown trunk.
    Log,
    /// Spikes of ice.
    Ice,
    /// Glowing crystals.
    Crystals,
}

impl LandmarkKind {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "boulders" => Self::Boulders,
            "spire" => Self::Spire,
            "arch" => Self::Arch,
            "circle" => Self::Circle,
            "giant_tree" => Self::GiantTree,
            "log" => Self::Log,
            "ice" => Self::Ice,
            "crystals" => Self::Crystals,
            _ => return None,
        })
    }

    /// How much the ground may rise or fall over the width of the landmark, in meters.
    pub fn slack(self) -> f32 {
        match self {
            Self::Circle | Self::Log => 0.8,
            Self::Arch | Self::GiantTree => 1.6,
            _ => 2.5,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Landmark {
    pub kind: LandmarkKind,
    pub x: i32,
    /// Height of the ground.
    pub base: i32,
    pub z: i32,
    /// No part is further from the middle than this.
    pub radius: i32,
    /// Nothing is this far above the ground.
    height: i32,
    /// Numbers from 0 to 1 that make each one different.
    vary: [f32; 4],
    /// Direction it faces.
    turn: [f32; 2],
    seed: u32,
    /// Meters per voxel.
    voxel: f32,
    /// Shapes are plain where voxels are wider than this.
    fine_levels: usize,
    rock: Voxel,
    layers: [Voxel; 4],
    /// What grows on top.
    moss: Voxel,
    trunk: Voxel,
    leaves: Voxel,
}

/// Parts reach this far into the ground, so that slopes do not show their undersides. In meters.
const ROOTS: f32 = 1.6;

impl Landmark {
    /// The largest radius that any can have, in steps of 5 cm.
    pub const MAX_RADIUS: i32 = 110;

    /// `h` decides about everything that differs between landmarks of a kind.
    pub fn new(kind: LandmarkKind, biome: &Biome, at: [i32; 3], h: u32, scale: Scale) -> Self {
        let vary: [f32; 4] = std::array::from_fn(|i| (h >> (8 * i) & 0xFF) as f32 / 255.0);
        let h2 = hash(h, 7, 1, 3);
        let (sin, cos) = ((h2 & 0xFFFF) as f32 / 65536.0 * std::f32::consts::TAU).sin_cos();
        let [a, b, ..] = vary;
        // In meters.
        let (radius, height) = match kind {
            LandmarkKind::Boulders => (3.4, 2.6),
            LandmarkKind::Spire => (2.6, 4.5 + 5.0 * a),
            LandmarkKind::Arch => (3.4 + 1.6 * a, 3.4 + 2.6 * a),
            LandmarkKind::Circle => (3.6, 3.0),
            LandmarkKind::GiantTree => (5.5, 11.8 + 3.5 * a),
            LandmarkKind::Log => (2.4, 1.0),
            LandmarkKind::Ice => (3.2, 3.5 + 4.0 * a),
            LandmarkKind::Crystals => (1.8, 1.4 + 1.4 * b),
        };
        let voxel = scale.meters();
        let leaf = (h2 >> 16 & 0xFF) as usize * biome.leaves.len() / 256;
        Self {
            kind,
            x: at[0],
            base: at[1],
            z: at[2],
            radius: (radius / voxel).ceil() as i32,
            height: (height / voxel).ceil() as i32,
            vary,
            turn: [cos, sin],
            seed: h2,
            voxel,
            fine_levels: scale.levels(0.32),
            rock: biome.rock,
            layers: biome.layers,
            moss: biome.ground,
            trunk: biome.trunk,
            leaves: biome.leaves[leaf],
        }
    }

    /// Nothing is above this.
    pub fn top(&self) -> i32 {
        self.base + self.height
    }

    /// Nothing is below this.
    pub fn bottom(&self) -> i32 {
        self.base - (ROOTS / self.voxel) as i32
    }

    /// The material at a world position, which is the middle of a voxel of some level.
    pub fn voxel(&self, level: usize, [x, y, z]: [i32; 3]) -> Voxel {
        let [dx, dy, dz] = [x - self.x, y - self.base, z - self.z];
        if dx * dx + dz * dz > self.radius * self.radius || y > self.top() || y < self.bottom() {
            return AIR;
        }
        let [dx, dy, dz] = [dx, dy, dz].map(|d| d as f32 * self.voxel);
        let [cos, sin] = self.turn;
        let at = [dx * cos + dz * sin, dy, dz * cos - dx * sin];
        // Thin parts stay visible where voxels are wider than they are.
        let wide = self.voxel * (1 << level) as f32;
        let grow = (wide - 0.3).max(0.0) * 0.3;
        let fine = level < self.fine_levels;
        let noise = |size: f32, salt: u32| {
            if !fine {
                return 0.0;
            }
            let [x, y, z] = [x, y, z].map(|c| f64::from(c) * f64::from(self.voxel / size));
            perlin(self.seed ^ salt, x, y, z)
        };
        match self.kind {
            LandmarkKind::Boulders => {
                let rough = noise(0.9, 1) * 0.16;
                if self.boulders(at) + rough > grow {
                    return AIR;
                }
                self.overgrown(
                    self.boulders([at[0], at[1] + 0.14, at[2]]) + rough > grow,
                    noise,
                )
            }
            LandmarkKind::Spire | LandmarkKind::Arch => {
                let body = if self.kind == LandmarkKind::Spire {
                    self.spire(at)
                } else {
                    self.arch(at)
                };
                if body + noise(1.3, 1) * 0.3 > grow {
                    return AIR;
                }
                self.layer(y)
            }
            LandmarkKind::Circle => {
                let rough = noise(0.5, 1) * 0.07;
                if self.circle(at) + rough > grow {
                    return AIR;
                }
                self.overgrown(
                    self.circle([at[0], at[1] + 0.12, at[2]]) + rough > grow,
                    noise,
                )
            }
            LandmarkKind::GiantTree => self.giant_tree(at, grow, fine, noise),
            LandmarkKind::Log => {
                let [along, up, across] = at;
                let bark = up - 0.3;
                let distance = bark.hypot(across) + noise(0.7, 1) * 0.08;
                let hollow = distance < 0.26 && along.abs() > 1.2 && fine;
                if along.abs() > 2.1 || distance > 0.44 + grow || hollow {
                    AIR
                } else if bark > 0.27 + noise(0.8, 2) * 0.25 {
                    self.moss
                } else {
                    self.trunk
                }
            }
            LandmarkKind::Ice => self.spikes(at, grow, ICE),
            LandmarkKind::Crystals => self.spikes(at, grow, CRYSTAL),
        }
    }

    /// Rock, with plants on its upper side.
    fn overgrown(&self, on_top: bool, noise: impl Fn(f32, u32) -> f32) -> Voxel {
        if on_top && noise(1.1, 2) > -0.12 {
            self.moss
        } else {
            self.rock
        }
    }

    /// Rock in layers that lie at the same height everywhere.
    pub fn layer(&self, y: i32) -> Voxel {
        layer(&self.layers, y as f32 * self.voxel)
    }

    fn boulders(&self, [x, y, z]: [f32; 3]) -> f32 {
        let [a, b, c, d] = self.vary;
        let ball = |[bx, by, bz]: [f32; 3], radius: f32, flat: f32| {
            let up = (y - by) / flat;
            ((x - bx).powi(2) + up * up + (z - bz).powi(2)).sqrt() - radius
        };
        let large = ball([0.0, 0.25, 0.0], 1.0 + 0.8 * a, 0.75 + 0.35 * b);
        let middle = ball([1.6 + 0.4 * b, 0.1, 0.5 - c], 0.55 + 0.4 * c, 0.9);
        let small = ball([-1.2 - a, 0.05, 1.3 * d], 0.3 + 0.35 * d, 0.85);
        large.min(middle).min(small)
    }

    fn spire(&self, [x, y, z]: [f32; 3]) -> f32 {
        let [_, b, c, d] = self.vary;
        let height = self.height as f32 * self.voxel - 0.3;
        let t = (y / height).clamp(0.0, 1.0);
        // It leans a little, narrows towards the neck, and has a head that wind has left over.
        let x = x - (t * t) * (b - 0.5) * 1.6;
        let neck = 1.45 - 0.95 * t.powf(0.6);
        let head = (1.0 - ((t - 0.86) / 0.14).powi(2)).max(0.0).sqrt() * (0.7 + 0.5 * c);
        let waves = ((y * 2.1 + d * 6.0).sin() + (y * 4.7 + b * 6.0).sin() * 0.5) * 0.11;
        (x.hypot(z) - neck.max(head) - waves).max((y - height) * 0.7)
    }

    fn arch(&self, [x, y, z]: [f32; 3]) -> f32 {
        let [_, b, c, d] = self.vary;
        let thick = 0.6 + 0.3 * b;
        let reach = self.radius as f32 * self.voxel - thick * 1.6 - 0.3;
        // Heights are stretched below, and the thickness with them.
        let rise = (self.height as f32 * self.voxel - 0.3) * reach / (reach + thick * 1.6);
        // Legs get wider towards the ground, and one more than the other.
        let foot = (1.0 - y / rise).clamp(0.0, 1.0);
        let side = if x > 0.0 { c } else { d };
        let wide = thick * (1.0 + 0.5 * foot * foot * side);
        let up = y.max(0.0) / rise * reach;
        ((x.hypot(up) - reach).hypot(z * 0.8) - wide) * 0.9
    }

    fn circle(&self, [x, y, z]: [f32; 3]) -> f32 {
        const STONES: f32 = 7.0;
        const RING: f32 = 2.7;
        let slice = std::f32::consts::TAU / STONES;
        let stone = (z.atan2(x) / slice).round();
        let (sin, cos) = (stone * slice).sin_cos();
        let out = x * cos + z * sin - RING;
        let side = z * cos - x * sin;
        let h = hash(self.seed, stone.rem_euclid(STONES) as i32, 5, 0);
        let [height, lean] = [h, h >> 8].map(|h| (h & 0xFF) as f32 / 255.0);
        // Some have broken off.
        let height = if h >> 16 & 7 == 0 {
            0.5
        } else {
            1.5 + 1.1 * height
        };
        let out = out - y * (lean - 0.5) * 0.3;
        let edge = |d: f32, half: f32| d.abs() - half;
        edge(out, 0.2)
            .max(edge(side, 0.42 - 0.05 * y))
            .max(y - height)
    }

    fn giant_tree(
        &self,
        at: [f32; 3],
        grow: f32,
        fine: bool,
        noise: impl Fn(f32, u32) -> f32,
    ) -> Voxel {
        let [x, y, z] = at;
        let [_, b, c, d] = self.vary;
        let height = self.height as f32 * self.voxel;
        let crown = height - 4.3;
        let flat = x.hypot(z);
        if y < crown {
            // Roots spread out along five directions.
            let low = (1.0 - y / 1.6).max(0.0);
            let roots = 0.5 + 0.5 * (z.atan2(x) * 5.0 + b * 6.0).cos();
            let trunk = 0.62 - 0.02 * y + low * low * (0.3 + 0.75 * roots);
            // Branches lead to the balls of leaves.
            let up = y - (crown - 2.6);
            let branch = |angle: f32| {
                let (sin, cos) = angle.sin_cos();
                let along = x * cos + z * sin;
                let across = z * cos - x * sin;
                along > 0.0
                    && along < 2.6
                    && (up - along * 0.7).hypot(across) < 0.26 - along * 0.04 + grow
            };
            if flat < trunk + grow || (0..3).any(|i| branch(i as f32 * 2.1 + c)) {
                return self.trunk;
            }
        }
        if y < crown - 3.0 {
            return AIR;
        }
        let ball = |[bx, by, bz]: [f32; 3], radius: f32| {
            let up = (y - by) * 1.35;
            ((x - bx).powi(2) + up * up + (z - bz).powi(2)).sqrt() - radius
        };
        let mut leaves = ball([0.0, crown + 0.9, 0.0], 3.1);
        for i in 0..5 {
            let (sin, cos) = (i as f32 * 1.257 + c).sin_cos();
            let lift = if i % 2 == 0 { b } else { d } * 1.4 - 0.7;
            leaves = leaves.min(ball([cos * 2.7, crown - 0.2 + lift, sin * 2.7], 2.0));
        }
        let holes = if fine {
            let [x, y, z] = [x, y, z].map(|c| (c * 9.0).floor() as i32);
            (hash(self.seed, x, y, z) & 0xFF) as f32 / 255.0 * 0.45
        } else {
            0.2
        };
        // Only a shell of leaves: nobody sees the inside.
        if leaves + noise(0.9, 3) * 0.8 + holes < grow {
            self.leaves
        } else {
            AIR
        }
    }

    /// A bundle of pointed prisms that lean outwards.
    fn spikes(&self, [x, y, z]: [f32; 3], grow: f32, material: Voxel) -> Voxel {
        let height = self.height as f32 * self.voxel;
        let reach = self.radius as f32 * self.voxel;
        let inside = (0..6).any(|i| {
            let h = hash(self.seed, i, 9, 0);
            let [far, tall, wide] = [h, h >> 8, h >> 16].map(|h| (h & 0xFF) as f32 / 255.0);
            // The one in the middle is the tallest.
            let far = if i == 0 { 0.0 } else { 0.25 + 0.2 * far } * reach;
            let tall = if i == 0 { 1.0 } else { 0.35 + 0.4 * tall } * height;
            let (sin, cos) = (i as f32 * 1.257 + wide).sin_cos();
            let lean = if i == 0 { 0.06 } else { 0.28 };
            let dx = x - cos * (far + y * lean);
            let dz = z - sin * (far + y * lean);
            let radius = reach * (0.13 + 0.07 * wide);
            // Sides are parallel up to the tip.
            let tip = ((tall - y) / (tall * 0.55)).clamp(0.0, 1.0);
            let across = dx.abs().max(dx.abs() * 0.5 + dz.abs() * 0.866);
            y < tall && across < radius * tip + grow * tip
        });
        if inside { material } else { AIR }
    }
}

/// The rock at some height in meters, where biomes have layers. Layers are not all equally thick.
pub fn layer(layers: &[Voxel; 4], height: f32) -> Voxel {
    let band = (height / 0.55).floor() as i32;
    layers[(hash(0x1A7E, band, 0, 0) >> 28) as usize & 3]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biome::{DEFAULT_BIOMES, parse_biomes};

    #[test]
    fn landmarks_stay_within_their_bounds() {
        let biomes = parse_biomes(DEFAULT_BIOMES).unwrap();
        let scale = Scale::from_centimeters(10.0);
        for (kind, _) in biomes.iter().flat_map(|b| &b.landmarks) {
            for h in [0, u32::MAX, 0x1234_5678, 0x9ABC_DEF0] {
                let mark = Landmark::new(*kind, &biomes[0], [0, 0, 0], h, scale);
                assert!(mark.radius <= scale.size(Landmark::MAX_RADIUS), "{kind:?}");
                let r = mark.radius;
                let mut filled = 0;
                for y in 0..=mark.top() {
                    for z in -r..=r {
                        for x in -r..=r {
                            if mark.voxel(0, [x, y, z]) != AIR {
                                filled += 1;
                                // Cut off flat, it would look broken.
                                let edge = x * x + z * z > (r - 1) * (r - 1) || y == mark.top();
                                assert!(!edge, "{kind:?} {h:x} is cut off at {x} {y} {z}");
                            }
                        }
                    }
                }
                assert!(filled > 100, "{kind:?} has {filled} voxels");
            }
        }
    }
}
