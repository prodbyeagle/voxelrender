//! Things that stand out in the land: rocks, arches, stone circles, giant trees and crystals.
//!
//! They are made of voxels like trees, and have a grid of their own, see `terrain`. Their shapes
//! are distances to simple bodies, in meters. Voxels where the distance is below 0 are filled.
//! Giant trees are the exception: they are trees like all others, only larger.

use crate::biome::Biome;
use crate::noise::perlin;
use crate::trees::Tree;
use brick_core::math::hash;
use brick_world::{
    Scale, Voxel,
    materials::{AIR, BASALT, CRYSTAL, ICE, MOLTEN, NIGHT_GLOW, SALT},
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
    /// What is left of something huge: ribs that rise out of the ground.
    Ribs,
    /// A chimney with a glowing throat.
    Vent,
    /// A slab that somebody must have put there, with lines of light in it.
    Monolith,
    /// Bent spikes around a middle, like a claw.
    Claw,
    /// Flat plates of rock on top of each other, each on a thin neck.
    Plates,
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
            "ribs" => Self::Ribs,
            "vent" => Self::Vent,
            "monolith" => Self::Monolith,
            "claw" => Self::Claw,
            "plates" => Self::Plates,
            _ => return None,
        })
    }

    /// How much the ground may rise or fall over the width of the landmark, in meters.
    pub fn slack(self) -> f32 {
        match self {
            Self::Circle | Self::Log => 0.8,
            Self::Arch | Self::GiantTree | Self::Ribs => 1.6,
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
    bark: Voxel,
    /// What a giant tree consists of.
    pub tree: Option<Tree>,
}

/// Parts reach this far into the ground, so that slopes do not show their undersides. In meters.
const ROOTS: f32 = 1.6;

impl Landmark {
    /// `h` decides about everything that differs between landmarks of a kind. `bark` is what fallen
    /// trunks are made of, and `tree` the one that a giant tree is.
    pub fn new(
        kind: LandmarkKind,
        (biome, bark): (&Biome, Voxel),
        at: [i32; 3],
        h: u32,
        scale: Scale,
        tree: Option<Tree>,
    ) -> Self {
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
            // Where nothing else stands. The crown reaches further.
            LandmarkKind::GiantTree => (3.0, 1.0),
            LandmarkKind::Log => (2.4, 1.0),
            LandmarkKind::Ice => (3.2, 3.5 + 4.0 * a),
            LandmarkKind::Crystals => (1.8, 1.4 + 1.4 * b),
            LandmarkKind::Ribs => (5.6, 3.0 + 2.2 * a),
            LandmarkKind::Vent => (3.2, 2.6 + 3.2 * a),
            LandmarkKind::Monolith => (1.9, 4.2 + 4.0 * a),
            LandmarkKind::Claw => (3.2, 3.2 + 2.6 * a),
            LandmarkKind::Plates => (3.3, 3.4 + 3.2 * a),
        };
        let voxel = scale.meters();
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
            bark,
            tree,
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
                layer(&self.layers, y as f32 * self.voxel)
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
            // Drawn together with all other trees.
            LandmarkKind::GiantTree => AIR,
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
                    self.bark
                }
            }
            LandmarkKind::Ice => self.spikes(at, grow, ICE),
            LandmarkKind::Crystals => self.spikes(at, grow, CRYSTAL),
            LandmarkKind::Ribs => {
                if self.ribs(at) + noise(0.6, 1) * 0.05 > grow {
                    AIR
                } else {
                    SALT
                }
            }
            LandmarkKind::Vent => self.vent(at, grow, noise(1.1, 1)),
            LandmarkKind::Monolith => self.monolith(at, grow),
            LandmarkKind::Claw => {
                if self.claw(at) + noise(0.7, 1) * 0.08 > grow {
                    return AIR;
                }
                layer(&self.layers, y as f32 * self.voxel)
            }
            LandmarkKind::Plates => {
                let body = self.plates(at) + noise(1.0, 1) * 0.12;
                if body > grow {
                    return AIR;
                }
                let above = self.plates([at[0], at[1] + 0.13, at[2]]) + noise(1.0, 1) * 0.12;
                if above > grow && noise(1.1, 2) > -0.2 {
                    return self.moss;
                }
                layer(&self.layers, y as f32 * self.voxel)
            }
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

    /// Pairs of ribs along a spine, the ones in the middle the largest.
    fn ribs(&self, [x, y, z]: [f32; 3]) -> f32 {
        const PAIRS: f32 = 3.0;
        const APART: f32 = 1.25;
        let height = self.height as f32 * self.voxel - 0.4;
        let pair = (x / APART).round().clamp(-PAIRS, PAIRS);
        let size = 1.0 - 0.16 * pair.abs() * (0.8 + 0.4 * self.vary[1]);
        let along = x - pair * APART - (y / height).max(0.0).powi(2) * 0.5 * (self.vary[2] - 0.3);
        // Half a circle, open at the top.
        let (wide, tall) = (height * 0.62 * size, height * size);
        let up = (y + 0.3) / tall;
        let out = z.abs() / wide;
        let ring = (up * up + (out * 0.96).powi(2)).sqrt() - 0.9;
        // Broken off before both sides meet.
        let gap = (0.22 + 0.3 * self.vary[3]) - out;
        let thick = 0.24 - 0.10 * up.clamp(0.0, 1.0);
        let rib = (ring * wide).hypot(along) - thick;
        let spine = (y + 0.05).hypot(z) - 0.32;
        let end = x.abs() - (PAIRS * APART + 0.6);
        rib.max(gap * wide).min(spine.max(end))
    }

    /// A cone with a hole in it, which something glows in.
    fn vent(&self, [x, y, z]: [f32; 3], grow: f32, rough: f32) -> Voxel {
        let height = self.height as f32 * self.voxel - 0.3;
        let lean = (self.vary[1] - 0.5) * 0.5 * (y / height).max(0.0);
        let away = (x - lean).hypot(z);
        let up = (y / height).clamp(0.0, 1.0);
        let side = 2.5 - 1.75 * up.powf(0.55) + rough * 0.2;
        if y > height || away > side + grow {
            return AIR;
        }
        let throat = 0.42 + 0.12 * self.vary[2];
        if away < throat {
            return if y > height - 0.55 { AIR } else { MOLTEN };
        }
        // It has run down on one side.
        let run = (z - 0.25 * (y * 2.0).sin()).abs() < 0.13 && x > 0.0;
        if run && away > side - 0.22 {
            return MOLTEN;
        }
        self.rock
    }

    fn monolith(&self, [x, y, z]: [f32; 3], grow: f32) -> Voxel {
        let height = self.height as f32 * self.voxel - 0.4;
        let [_, b, c, d] = self.vary;
        let x = x - y * (b - 0.5) * 0.22;
        let wide = 0.95 - 0.35 * (y / height).clamp(0.0, 1.0);
        let deep = 0.42 - 0.12 * (y / height).clamp(0.0, 1.0);
        // The top is cut at an angle.
        let top = height - 0.4 + x * (c - 0.5) * 0.8;
        let outside = (x.abs() - wide).max(z.abs() - deep).max(y - top);
        if outside > grow {
            return AIR;
        }
        let line = |at: f32, every: f32| (at / every - (at / every).round()).abs() * every < 0.07;
        let is_line = z.abs() > deep - 0.16
            && y > 0.6
            && (line(y + d, 1.3) && x.abs() < wide * 0.6 || line(x, 1.1) && x.abs() < 0.2);
        if is_line { NIGHT_GLOW } else { BASALT }
    }

    fn claw(&self, [x, y, z]: [f32; 3]) -> f32 {
        let height = self.height as f32 * self.voxel - 0.3;
        let count = 3 + (self.vary[1] * 2.99) as i32;
        let up = (y / height).clamp(0.0, 1.0);
        let distance = |i: i32| {
            let h = hash(self.seed, i, 21, 0);
            let [tall, wide] = [h, h >> 8].map(|h| (h & 0xFF) as f32 / 255.0);
            let turn = (i as f32 + 0.3 * wide) * std::f32::consts::TAU / count as f32;
            let (sin, cos) = turn.sin_cos();
            let tall = 0.65 + 0.35 * tall;
            let part = up / tall;
            // Out first, and back in towards the tip.
            let out = 1.15 + 0.95 * (part * 2.4).sin().max(-0.2);
            let thick = (0.52 + 0.14 * wide) * (1.0 - part).max(0.0).sqrt();
            let away = (x - cos * out).hypot(z - sin * out) - thick;
            away.max((part - 1.0) * height)
        };
        (0..count).map(distance).fold(f32::INFINITY, f32::min)
    }

    fn plates(&self, [x, y, z]: [f32; 3]) -> f32 {
        let height = self.height as f32 * self.voxel - 0.4;
        let count = 2.0 + (self.vary[1] * 2.0).round();
        let every = height / count;
        let neck = x.hypot(z) - (0.5 + 0.3 * (1.0 - y / height));
        let mut body = neck.max(y - height + 0.2);
        for i in 1..=count as i32 {
            let h = hash(self.seed, i, 33, 0);
            let [a, b, wide] = [h, h >> 8, h >> 16].map(|h| (h & 0xFF) as f32 / 255.0);
            let away = (x - (a - 0.5) * 0.9).hypot(z - (b - 0.5) * 0.9);
            let radius = 1.25 + 1.1 * wide;
            let middle = every * i as f32 - 0.3;
            // Thinner towards the rim.
            let thick = 0.36 * (1.0 - (away / radius).powi(2) * 0.55).max(0.1);
            body = body.min((away - radius).max((y - middle).abs() - thick));
        }
        body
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
    use crate::biome::{MOST_GIANT_REACH, included};
    use brick_world::materials::WOOD;

    #[test]
    fn landmarks_stay_within_their_bounds() {
        let (biomes, _) = included();
        let scale = Scale::from_centimeters(10.0);
        let kinds = biomes.iter().flat_map(|b| &b.landmarks);
        for (kind, _) in kinds.filter(|(kind, _)| *kind != LandmarkKind::GiantTree) {
            for h in [0, u32::MAX, 0x1234_5678, 0x9ABC_DEF0] {
                let mark = Landmark::new(*kind, (&biomes[0], WOOD), [0, 0, 0], h, scale, None);
                let reach = mark.radius as f32 * scale.meters();
                assert!(reach <= MOST_GIANT_REACH, "{kind:?}");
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
