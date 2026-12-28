//! Trees as voxels, at every level of detail.
//!
//! Only the finest level is made from the bodies of `grow`. Every coarser one is made from the last,
//! so that all of them show the same tree. A coarse voxel is filled when enough of it was, and how
//! much is enough is chosen so that the tree hides as much of the sky as its finest version.

use crate::grow::{Cap, Clump, DEPTH, Frond, Limb, Plan, Strand};
use crate::kind::{Form, Kind};
use crate::random::{hash, noise};
use brick_core::{Vec3, math::vec3};

/// What a voxel of a tree is. Its material depends on the tree, see [`crate::colors`].
pub type Part = u8;
pub const AIR: Part = 0;
pub const BARK: Part = 1;
pub const MARK: Part = 2;
pub const LEAF: Part = 3;
/// Leaves in the sun.
pub const LIGHT: Part = 4;
pub const ACCENT: Part = 5;
/// Snow on top.
pub const COVER: Part = 6;
pub const PARTS: usize = 7;

/// Trunks are shown where voxels are no wider than this, in meters, and no wider than so many
/// trunks. Beyond, a trunk would be a pillar as wide as its crown, so crowns stand on the ground.
const TRUNK_VOXELS: f32 = 1.25;
const TRUNK_WIDTHS: f32 = 6.0;
/// The same for trees without leaves, which are nothing but trunk.
const BARE_WIDTHS: f32 = 2.0;
/// A tree is left out where it covers less than this share of one voxel.
const LEAST: f32 = 0.35;

/// Eight voxels along each edge, four bits each. x changes first, then y, then z.
type Block = [u32; 64];
const BLOCK: i32 = 8;

/// One level of detail.
struct Grid {
    /// The lowest corner, in voxels from the foot. A multiple of [`BLOCK`].
    low: [i32; 3],
    /// Blocks along each axis.
    size: [i32; 3],
    /// Up to [`PARTS`] for blocks that are the same everywhere. Others follow after that.
    index: Vec<u32>,
    blocks: Vec<Block>,
    /// The corners of the smallest box around everything, in voxels. The second is not part of it.
    bounds: [[i32; 3]; 2],
}

impl Grid {
    fn block(&self, at: [i32; 3]) -> u32 {
        let at: [i32; 3] = std::array::from_fn(|a| at[a] - self.low[a] / BLOCK);
        if (0..3).any(|a| at[a] < 0 || at[a] >= self.size[a]) {
            return 0;
        }
        self.index[(at[0] + self.size[0] * (at[1] + self.size[1] * at[2])) as usize]
    }

    fn get(&self, at: [i32; 3]) -> Part {
        let block = self.block(at.map(|c| c >> 3)) as usize;
        if block < PARTS {
            return block as Part;
        }
        let [x, y, z] = at.map(|c| (c & 7) as usize);
        (self.blocks[block - PARTS][y + 8 * z] >> (4 * x) & 15) as Part
    }

    fn pack(dense: &Dense) -> Self {
        let size = dense.size.map(|s| s / BLOCK);
        let mut grid = Self {
            low: dense.low,
            size,
            index: Vec::with_capacity(size.iter().product::<i32>() as usize),
            blocks: Vec::new(),
            bounds: dense.bounds(),
        };
        for i in 0..size.iter().product::<i32>() {
            let corner =
                [i % size[0], i / size[0] % size[1], i / (size[0] * size[1])].map(|c| c * BLOCK);
            let mut block = [0u32; 64];
            let first = dense.parts[dense.at(corner)];
            let mut is_uniform = true;
            for z in 0..BLOCK {
                for y in 0..BLOCK {
                    let start = dense.at([corner[0], corner[1] + y, corner[2] + z]);
                    let row = &dense.parts[start..start + BLOCK as usize];
                    is_uniform &= row.iter().all(|part| *part == first);
                    block[(y + BLOCK * z) as usize] = row
                        .iter()
                        .rev()
                        .fold(0, |bits, part| bits << 4 | u32::from(*part));
                }
            }
            grid.index.push(if is_uniform {
                u32::from(first)
            } else {
                grid.blocks.push(block);
                (grid.blocks.len() - 1 + PARTS) as u32
            });
        }
        grid
    }
}

/// All voxels of a box, while a tree is being made. x changes first, then y, then z. The outermost
/// ones stay empty, so that every other one has six neighbors.
struct Dense {
    low: [i32; 3],
    size: [i32; 3],
    parts: Vec<Part>,
}

impl Dense {
    /// Holds everything between two corners. The second one is not part of it.
    fn new(low: [i32; 3], high: [i32; 3]) -> Self {
        let low = low.map(|c| (c - 1).div_euclid(BLOCK) * BLOCK);
        let size: [i32; 3] =
            std::array::from_fn(|a| (high[a] - low[a]).div_euclid(BLOCK) * BLOCK + BLOCK);
        Self {
            low,
            size,
            parts: vec![AIR; size.iter().product::<i32>() as usize],
        }
    }

    /// For a place counted from the lowest corner.
    fn at(&self, [x, y, z]: [i32; 3]) -> usize {
        (x + self.size[0] * (y + self.size[1] * z)) as usize
    }

    /// From a voxel to the next one along each axis.
    fn strides(&self) -> [usize; 3] {
        let [x, y, _] = self.size.map(|s| s as usize);
        [1, x, x * y]
    }

    /// Calls `each` with the index of every voxel that has neighbors, and its place from the lowest
    /// corner.
    fn each(&self, mut each: impl FnMut(usize, [i32; 3])) {
        for z in 1..self.size[2] - 1 {
            for y in 1..self.size[1] - 1 {
                let row = self.at([0, y, z]);
                for x in 1..self.size[0] - 1 {
                    each(row + x as usize, [x, y, z]);
                }
            }
        }
    }

    /// The smallest box around everything, counted from the foot. The second corner is not part of it.
    fn bounds(&self) -> [[i32; 3]; 2] {
        let [mut low, mut high] = [[i32::MAX; 3], [i32::MIN; 3]];
        self.each(|index, at| {
            if self.parts[index] != AIR {
                for a in 0..3 {
                    low[a] = low[a].min(at[a] + self.low[a]);
                    high[a] = high[a].max(at[a] + self.low[a] + 1);
                }
            }
        });
        if low[0] > high[0] {
            return [[0; 3]; 2];
        }
        [low, high]
    }

    /// How many of the six neighbors are filled.
    fn neighbors(&self, index: usize) -> u32 {
        let around = |stride: usize| {
            u32::from(self.parts[index - stride] != AIR)
                + u32::from(self.parts[index + stride] != AIR)
        };
        let [x, y, z] = self.strides();
        around(x) + around(y) + around(z)
    }
}

/// Puts the bodies of a tree into voxels.
struct Painter<'a> {
    kind: &'a Kind,
    dense: Dense,
    voxel: f32,
    seed: u32,
}

impl Painter<'_> {
    /// Calls `part` with the middle of every empty voxel in a box, and fills in what it returns.
    fn paint(
        &mut self,
        low: Vec3,
        high: Vec3,
        mut part: impl FnMut(Vec3, [i32; 3]) -> Option<Part>,
    ) {
        let index = |c: f32, a: usize| (c / self.voxel).floor() as i32 - self.dense.low[a];
        let (low, high) = (low.to_array(), high.to_array());
        let from: [i32; 3] = std::array::from_fn(|a| index(low[a], a).max(1));
        let to: [i32; 3] =
            std::array::from_fn(|a| (index(high[a], a) + 1).min(self.dense.size[a] - 1));
        for z in from[2]..to[2] {
            for y in from[1]..to[1] {
                for x in from[0]..to[0] {
                    let index = self.dense.at([x, y, z]);
                    if self.dense.parts[index] != AIR {
                        continue;
                    }
                    let at: [i32; 3] = std::array::from_fn(|a| [x, y, z][a] + self.dense.low[a]);
                    let [px, py, pz] = at.map(|c| (c as f32 + 0.5) * self.voxel);
                    // The middle of the foot is the middle of a voxel.
                    let half = self.voxel * 0.5;
                    if let Some(part) = part(vec3(px - half, py, pz - half), at) {
                        self.dense.parts[index] = part;
                    }
                }
            }
        }
    }

    fn limb(&mut self, limb: &Limb) {
        let [a, b] = limb.ends;
        // Thin branches still are a line without gaps.
        let radii = limb.radii.map(|r| r.max(self.voxel * 0.62));
        let reach = radii[0].max(radii[1]) + self.voxel;
        let reach = vec3(reach, reach, reach);
        let from = vec3(a.x.min(b.x), a.y.min(b.y), a.z.min(b.z)) - reach;
        let to = vec3(a.x.max(b.x), a.y.max(b.y), a.z.max(b.z)) + reach;
        let way = b - a;
        let length = way.dot(way).max(1e-9);
        let (kind, seed) = (self.kind, self.seed);
        let has_marks = kind.marks != kind.bark && kind.form != Form::Mushroom;
        self.paint(from, to, |p, [x, y, z]| {
            let t = ((p - a).dot(way) / length).clamp(0.0, 1.0);
            let radius = radii[0] + (radii[1] - radii[0]) * t;
            if (p - (a + way * t)).length() > radius {
                return None;
            }
            let is_mark = has_marks
                && match kind.form {
                    // Ribs run up and down.
                    Form::Cactus => (x + z) & 1 == 0,
                    Form::Palm => y.rem_euclid(3) == 0,
                    _ => hash(seed, [x >> 1, y, z >> 1]) < 0.16,
                };
            Some(if is_mark { MARK } else { BARK })
        });
    }

    fn clump(&mut self, clump: &Clump, height: f32) {
        let Clump {
            middle,
            radius,
            up,
            tone,
        } = *clump;
        let kind = self.kind;
        let down = up * 0.72;
        let edge = 0.16 + 0.3 * kind.ragged;
        let grown = 1.0 + edge * 0.5;
        let (seed, voxel) = (self.seed, self.voxel);
        // Bumps are as large as a handful of leaves, but not smaller than voxels can show.
        let bump = (radius * 0.55).max(voxel * 2.5);
        self.paint(
            middle - vec3(radius, down, radius) * grown,
            middle + vec3(radius, up, radius) * grown,
            |p, at| {
                let d = p - middle;
                let high = d.y / if d.y > 0.0 { up } else { down };
                let out = (d.x * d.x + d.z * d.z).sqrt() / radius;
                let distance = (out * out + high * high).sqrt();
                if distance > grown {
                    return None;
                }
                let bumps = noise(seed, p.to_array().map(|c| c / bump));
                let leaf = hash(seed, at.map(|c| c >> 1)) * 0.65 + hash(seed ^ 7, at) * 0.35;
                if distance + bumps * edge * 0.6 + (leaf - 0.5) * edge > 1.0 {
                    return None;
                }
                Some(leaf_at(
                    kind,
                    seed,
                    at,
                    0.6 * high + 0.35 * (2.0 * p.y / height - 1.2) + 0.5 * bumps + tone,
                ))
            },
        );
    }

    fn frond(&mut self, frond: &Frond, height: f32) {
        let [cos, sin] = frond.direction;
        let Frond { foot, length, .. } = *frond;
        let rise = |s: f32| (frond.lift * s - frond.droop * s * s) * length;
        // It is highest where it stops rising.
        let peak = (frond.lift / (2.0 * frond.droop).max(1e-3)).min(1.0);
        let thick = frond.thick.max(self.voxel * 0.6);
        let hang = if frond.feathered { 0.55 } else { 0.18 };
        let wide = frond.half + self.voxel;
        let end = vec3(cos, 0.0, sin) * (length * 1.05);
        let corner = |pick: fn(f32, f32) -> f32, by: f32| {
            vec3(pick(0.0, end.x) + by, 0.0, pick(0.0, end.z) + by)
        };
        let lowest = rise(1.05).min(0.0) - thick - hang * wide;
        let (kind, seed, voxel) = (self.kind, self.seed, self.voxel);
        self.paint(
            foot + corner(f32::min, -wide) + vec3(0.0, lowest, 0.0),
            foot + corner(f32::max, wide) + vec3(0.0, rise(peak) + thick + voxel, 0.0),
            |p, at| {
                let d = p - foot;
                let s = (d.x * cos + d.z * sin) / length;
                let across = (d.z * cos - d.x * sin).abs();
                if !(0.0..=1.05).contains(&s) {
                    return None;
                }
                let leaf = hash(seed, at.map(|c| c >> 1)) * 0.5 + hash(seed ^ 7, at) * 0.5;
                let half = if frond.feathered {
                    // Leaflets on both sides, with gaps in between.
                    let gap = ((s * length / (voxel * 2.0).max(0.13)).floor() as i32) & 1;
                    let half = frond.half * (3.0 * s + 0.15).min(1.0) * (1.15 - s).max(0.0);
                    if gap == 1 { voxel * 1.3 } else { half }
                } else {
                    let half = frond.half * (4.0 * s + 0.3).min(1.0) * (1.08 - s).max(0.0).sqrt();
                    half + (leaf - 0.55) * kind.ragged * 0.22
                };
                let above = d.y - rise(s) + across * hang;
                if across > half.max(voxel * 0.5) || above.abs() > thick {
                    return None;
                }
                let sun = 0.9 * s + 0.4 * (2.0 * p.y / height - 1.0) - 0.45;
                Some(leaf_at(kind, seed, at, sun + above / thick * 0.25))
            },
        );
    }

    fn strand(&mut self, strand: &Strand) {
        let count = (strand.length / self.voxel).ceil() as i32;
        let [x, y, z] = strand.top.to_array().map(|c| c / self.voxel);
        // Fewer where voxels are wide, or they would be a curtain.
        let mut column = [(x + 0.5).floor() as i32, 0, (z + 0.5).floor() as i32];
        if hash(self.seed ^ 3, column) * self.voxel > 0.075 {
            return;
        }
        let top = y.floor() as i32;
        let own = hash(self.seed ^ 9, column) - 0.5;
        let blooms = hash(self.seed ^ 5, column) < self.kind.accent.1 * 5.0;
        for i in 0..count {
            let at = [column[0], top - i, column[2]];
            // They sway a little to the side on their way down.
            let sway = hash(self.seed ^ 21, at);
            if i > 2 && sway < 0.24 {
                let axis = if sway < 0.12 { 0 } else { 2 };
                column[axis] += if (sway * 100.0) as i32 & 1 == 0 {
                    1
                } else {
                    -1
                };
                self.put([column[0], at[1], column[2]], LEAF);
            }
            // Things that glow or bloom hang at the ends.
            let sun = own + hash(self.seed ^ 25, at.map(|c| c >> 1)) * 0.9;
            let part = match () {
                () if blooms && i + 2 >= count => ACCENT,
                () if sun > 0.62 => LIGHT,
                () => LEAF,
            };
            self.put(at, part);
        }
    }

    /// Fills a voxel, counted from the foot, if it is empty.
    fn put(&mut self, at: [i32; 3], part: Part) {
        let place: [i32; 3] = std::array::from_fn(|a| at[a] - self.dense.low[a]);
        if (0..3).all(|a| (1..self.dense.size[a] - 1).contains(&place[a])) {
            let index = self.dense.at(place);
            if self.dense.parts[index] == AIR {
                self.dense.parts[index] = part;
            }
        }
    }

    fn cap(&mut self, cap: &Cap) {
        let Cap {
            middle, radius, up, ..
        } = *cap;
        // Its rim hangs a little below its middle.
        let lip = (up * 0.22).max(self.voxel);
        let wide = vec3(radius, 0.0, radius);
        let voxel = self.voxel;
        self.paint(
            middle - wide - vec3(0.0, lip, 0.0),
            middle + wide + vec3(0.0, up, 0.0),
            |p, _| {
                let d = vec3(
                    (p.x - middle.x) / radius,
                    (p.y - middle.y + lip) / (up + lip),
                    (p.z - middle.z) / radius,
                );
                let distance = d.length();
                if d.y < 0.0 || distance > 1.0 {
                    return None;
                }
                // Below, gills fill the hat up to a little above its rim.
                let out = d.x.hypot(d.z);
                let shell = (1.8 * voxel / radius).max(0.12);
                if out < 1.0 - shell {
                    let roof = (p.y - middle.y) / voxel;
                    if roof < 0.0 {
                        return None;
                    }
                    if roof < 1.0 {
                        return Some(MARK);
                    }
                }
                let on = d * (1.0 / distance.max(1e-3));
                let is_spot = |(at, size): &(Vec3, f32)| {
                    let apart = on - *at;
                    apart.dot(apart) < size * size
                };
                Some(if cap.spots.iter().any(is_spot) {
                    ACCENT
                } else {
                    LEAF
                })
            },
        );
    }

    /// Takes away single leaves in the air, and closes holes of a single voxel. Both would only cost
    /// time and flicker.
    fn tidy(&mut self) {
        let mut changes = Vec::new();
        self.dense.each(|index, _| {
            let part = self.dense.parts[index];
            if part == AIR {
                if self.dense.neighbors(index) >= 5 {
                    changes.push((index, LEAF));
                }
            } else if part >= LEAF && self.dense.neighbors(index) == 0 {
                changes.push((index, AIR));
            }
        });
        for (index, part) in changes {
            self.dense.parts[index] = part;
        }
    }
}

/// Which leaf there is where so much sun arrives.
fn leaf_at(kind: &Kind, seed: u32, at: [i32; 3], sun: f32) -> Part {
    if kind.accent.1 > 0.0 && hash(seed ^ 11, at.map(|c| c >> 1)) < kind.accent.1 {
        return ACCENT;
    }
    let spread = (hash(seed ^ 13, at.map(|c| c >> 1)) - 0.5) * 0.7;
    if sun + spread > 0.32 { LIGHT } else { LEAF }
}

/// Puts snow on everything that lies open to the sky.
fn cover(dense: &mut Dense, kind: &Kind, seed: u32) {
    if kind.cover.1 <= 0.0 {
        return;
    }
    let up = dense.strides()[1];
    let mut covered = Vec::new();
    dense.each(|index, at| {
        if dense.parts[index] < LEAF || dense.parts[index + up] != AIR {
            return;
        }
        let patches = noise(seed ^ 17, at.map(|c| c as f32 / 3.0)) * 0.5 + 0.5;
        if patches < kind.cover.1 {
            covered.push(index);
        }
    });
    for index in covered {
        dense.parts[index] = COVER;
    }
}

/// How much of a voxel is filled, and what of it can be seen.
#[derive(Clone, Copy, Default)]
struct Share {
    /// From 0 to 1, and more where the trunk is.
    filled: f32,
    seen: [f32; PARTS],
}

/// The shares of all voxels of a level.
struct Shares {
    low: [i32; 3],
    size: [i32; 3],
    all: Vec<Share>,
}

impl Shares {
    /// Level 1, and how many lines of sight the finest voxels close: seen from the side, from above,
    /// and from the other side.
    fn first(dense: &Dense) -> (Self, [f32; 3]) {
        let mut shares = Self::empty(dense.low, dense.size, 1);
        let [nx, ny, nz] = dense.size;
        let mut views = [ny * nz, nx * nz, nx * ny].map(|n| vec![false; n as usize]);
        dense.each(|index, [x, y, z]| {
            let part = dense.parts[index];
            if part == AIR {
                return;
            }
            if y + dense.low[1] >= 0 {
                for (view, at) in views.iter_mut().zip([y + ny * z, x + nx * z, x + nx * y]) {
                    view[at as usize] = true;
                }
            }
            let next = shares.next([x, y, z], dense.low, 1);
            next.filled += 0.125;
            next.seen[usize::from(part)] += f32::from(dense.neighbors(index) < 6);
        });
        let count = |view: Vec<bool>| view.into_iter().filter(|closed| *closed).count() as f32;
        (shares, views.map(count))
    }

    /// A level without anything in it, given the box of the one before it.
    fn empty(low: [i32; 3], size: [i32; 3], level: usize) -> Self {
        let first: [i32; 3] = std::array::from_fn(|a| halved(low[a], a, level));
        let last: [i32; 3] = std::array::from_fn(|a| halved(low[a] + size[a] - 1, a, level));
        let size: [i32; 3] = std::array::from_fn(|a| last[a] + 1 - first[a]);
        Self {
            low: first,
            size,
            all: vec![Share::default(); size.iter().product::<i32>() as usize],
        }
    }

    /// The voxel that one of the level before goes into, given by its place from a corner.
    fn next(&mut self, at: [i32; 3], low: [i32; 3], level: usize) -> &mut Share {
        let [x, y, z]: [i32; 3] =
            std::array::from_fn(|a| halved(at[a] + low[a], a, level) - self.low[a]);
        &mut self.all[(x + self.size[0] * (y + self.size[1] * z)) as usize]
    }

    /// Makes a level from the one before it.
    fn halved(&self, level: usize) -> Self {
        let mut shares = Self::empty(self.low, self.size, level);
        for (i, at) in self.places() {
            let share = &self.all[i];
            if share.filled > 0.0 {
                let next = shares.next(at, self.low, level);
                next.filled += share.filled * 0.125;
                for (sum, seen) in next.seen.iter_mut().zip(share.seen) {
                    *sum += seen;
                }
            }
        }
        shares
    }

    fn places(&self) -> impl Iterator<Item = (usize, [i32; 3])> + use<> {
        let [x, y, z] = self.size;
        (0..x * y * z).map(move |i| (i as usize, [i % x, i / x % y, i / (x * y)]))
    }

    /// The largest share along every line through the voxels above the ground, seen from the side,
    /// from above, and from the other side.
    fn views(&self) -> [Vec<f32>; 3] {
        let [nx, ny, nz] = self.size;
        let mut views = [ny * nz, nx * nz, nx * ny].map(|n| vec![0.0f32; n as usize]);
        for (i, [x, y, z]) in self.places() {
            if y + self.low[1] < 0 {
                continue;
            }
            let share = self.all[i].filled;
            for (view, at) in views.iter_mut().zip([y + ny * z, x + nx * z, x + nx * y]) {
                view[at as usize] = view[at as usize].max(share);
            }
        }
        views
    }
}

/// Where a voxel goes when a level is made from the one before it. Along x and z, the voxel in the
/// middle stays around the foot: every other level is shifted by half a voxel.
fn halved(at: i32, axis: usize, level: usize) -> i32 {
    let shift = if axis == 1 { 0 } else { level as i32 & 1 };
    (at + shift).div_euclid(2)
}

/// A tree of some size, seen from its foot.
pub struct Model {
    levels: Vec<Grid>,
    /// Levels of the world that are finer than the model. They show it with voxels of its own size.
    finer: usize,
    /// How far it reaches from the middle of its foot along x or z, in voxels of the world.
    pub radius: i32,
    /// Its height, in the same voxels.
    pub top: i32,
}

impl Model {
    /// `voxel` is the size of the world's voxels in meters, and `levels` how many of them there are.
    pub fn new(kind: &Kind, plan: &Plan, seed: u32, voxel: f32, levels: usize) -> Self {
        // Finer voxels than this would show nothing new, but take a lot of room.
        const FINEST: f32 = 0.037;
        let mut finer = 0;
        while voxel * ((1 << finer) as f32) < FINEST {
            finer += 1;
        }
        let voxel = voxel * (1 << finer) as f32;

        let height = plan_height(plan) + 0.3;
        let reach = kind.reach();
        let [low, high] = plan_bounds(plan).map(|corner| corner.to_array());
        let low = [low[0].max(-reach), -DEPTH, low[2].max(-reach)];
        let high = [high[0].min(reach), height, high[2].min(reach)];
        let low = low.map(|c| (c / voxel).floor() as i32 - 1);
        let high = high.map(|c| (c / voxel).ceil() as i32 + 2);
        let mut painter = Painter {
            kind,
            dense: Dense::new(low, high),
            voxel,
            seed,
        };
        plan.limbs.iter().for_each(|limb| painter.limb(limb));
        plan.caps.iter().for_each(|cap| painter.cap(cap));
        for clump in &plan.clumps {
            painter.clump(clump, height);
        }
        for frond in &plan.fronds {
            painter.frond(frond, height);
        }
        plan.strands.iter().for_each(|s| painter.strand(s));
        painter.tidy();
        cover(&mut painter.dense, kind, seed);
        let dense = painter.dense;

        let mut model = Self {
            levels: vec![Grid::pack(&dense)],
            finer,
            radius: 0,
            top: 0,
        };
        let [low, high] = model.levels[0].bounds;
        let far = |a: usize| low[a].abs().max(high[a].abs());
        // Finer levels of the world show the outermost voxels half a voxel further out.
        model.radius = (far(0).max(far(2)) << finer) + (1 << finer) / 2;
        model.top = high[1] << finer;

        let (mut shares, lines) = Shares::first(&dense);
        // Square meters that the tree hides, from three directions.
        let hidden = lines.map(|count| count * voxel * voxel);
        let trunk = kind.trunk * plan_height(plan) / kind.height[1];
        let widths = if kind.leaves.is_empty() {
            BARE_WIDTHS
        } else {
            TRUNK_WIDTHS
        };
        for level in 1..levels.saturating_sub(finer).max(1) {
            if level > 1 {
                shares = shares.halved(level);
            }
            let wide = voxel * (1 << level) as f32;
            let has_trunk = wide <= TRUNK_VOXELS.min(trunk * widths);
            let mut coarse = if (hidden[0] + hidden[2]) * 0.5 < LEAST * wide * wide {
                Dense::new([1; 3], [2; 3])
            } else if has_trunk {
                thinned(&shares, plan, hidden, (voxel, level), seed)
            } else {
                grounded(&shares, hidden, wide, seed)
            };
            cover(&mut coarse, kind, seed);
            model.levels.push(Grid::pack(&coarse));
        }
        model
    }

    /// What is at a place, in voxels of a level of the world, counted from the one that the foot is
    /// in and from the ground up. The tree is turned by quarters, and mirrored from 4 on.
    pub fn part(&self, level: usize, [x, y, z]: [i32; 3], turn: u8) -> Part {
        let (x, z) = turned(x, z, turn);
        match self.levels.get(level.wrapping_sub(self.finer)) {
            Some(grid) => grid.get([x, y, z]),
            None if level < self.finer => {
                let by = self.finer - level;
                let half = 1 << (by - 1);
                self.levels[0].get([(x + half) >> by, y >> by, (z + half) >> by])
            }
            None => AIR,
        }
    }

    /// The box around the tree at a level, from the voxel that the foot is in. The second corner is not
    /// part of it. Empty where the tree is too small to be seen.
    pub fn bounds(&self, level: usize, turn: u8) -> [[i32; 3]; 2] {
        let Some(grid) = self.levels.get(level.saturating_sub(self.finer)) else {
            return [[0; 3]; 2];
        };
        let by = self.finer.saturating_sub(level);
        let half = (1 << by) / 2;
        let [low, high] = grid.bounds;
        let [mut low, mut high] = [low, high.map(|c| c - 1)];
        // The other way around than when looking up a part.
        let back = |[x, z]: [i32; 2]| {
            let (x, z) = match turn & 3 {
                0 => (x, z),
                1 => (-z, x),
                2 => (-x, -z),
                _ => (z, -x),
            };
            [if turn & 4 == 0 { x } else { -x }, z]
        };
        let [a, b] = [back([low[0], low[2]]), back([high[0], high[2]])];
        [low[0], high[0]] = [a[0].min(b[0]), a[0].max(b[0])];
        [low[2], high[2]] = [a[1].min(b[1]), a[1].max(b[1])];
        if by > 0 {
            // Voxels of the model are several of the world wide here.
            low = std::array::from_fn(|a| (low[a] << by) - if a == 1 { 0 } else { half + 1 });
            high = std::array::from_fn(|a| ((high[a] + 1) << by) + if a == 1 { 0 } else { 1 });
        }
        [low, high.map(|c| c + 1)]
    }

    /// Bytes in memory.
    pub fn size(&self) -> usize {
        let grid = |grid: &Grid| grid.index.len() * 4 + grid.blocks.len() * size_of::<Block>();
        self.levels.iter().map(grid).sum()
    }
}

fn turned(x: i32, z: i32, turn: u8) -> (i32, i32) {
    let x = if turn & 4 == 0 { x } else { -x };
    match turn & 3 {
        0 => (x, z),
        1 => (z, -x),
        2 => (-x, -z),
        _ => (-z, x),
    }
}

/// The highest point of a tree, in meters.
fn plan_height(plan: &Plan) -> f32 {
    let limbs = plan.limbs.iter().map(|limb| {
        let [a, b] = limb.ends.map(|end| end.y);
        a.max(b) + limb.radii[1]
    });
    let clumps = plan.clumps.iter().map(|c| c.middle.y + c.up * 1.2);
    let caps = plan.caps.iter().map(|cap| cap.middle.y + cap.up);
    let fronds = plan.fronds.iter().map(|f| f.foot.y + f.lift * f.length);
    let all = limbs.chain(clumps).chain(caps).chain(fronds);
    all.fold(0.0, f32::max)
}

/// A box around a tree, in meters, with some room for uneven edges.
fn plan_bounds(plan: &Plan) -> [Vec3; 2] {
    let limbs = plan.limbs.iter().flat_map(|limb| {
        let [a, b] = limb.ends;
        [(a, limb.radii[0]), (b, limb.radii[1])]
    });
    let clumps = plan.clumps.iter().map(|c| (c.middle, c.radius * 1.25));
    let caps = plan.caps.iter().map(|cap| (cap.middle, cap.radius));
    let fronds = plan.fronds.iter().map(|f| {
        let [cos, sin] = f.direction;
        (f.foot + vec3(cos, 0.0, sin) * f.length, f.half + 0.1)
    });
    let strands = plan.strands.iter().map(|s| (s.top, 0.1));
    let all = limbs.chain(clumps).chain(caps).chain(fronds).chain(strands);
    all.fold([Vec3::default(); 2], |[low, high], (at, by)| {
        let least = |a: f32, b: f32| a.min(b - by);
        let most = |a: f32, b: f32| a.max(b + by);
        [
            vec3(least(low.x, at.x), least(low.y, at.y), least(low.z, at.z)),
            vec3(most(high.x, at.x), most(high.y, at.y), most(high.z, at.z)),
        ]
    })
}

/// The part that stands for everything that can be seen of a coarse voxel.
fn part_of(share: &Share, seed: u32, at: [i32; 3]) -> Part {
    let [_, bark, mark, leaf, light, accent, cover] = share.seen;
    let all = bark + mark + leaf + light + accent + cover;
    if all == 0.0 {
        return LEAF;
    }
    // Rare parts keep their share. They would never be the most common ones.
    if hash(seed ^ 19, at) * all < accent {
        return ACCENT;
    }
    if bark + mark > leaf + light + cover {
        return BARK;
    }
    // Close to what most of it is, but on average as light as it was.
    let spread = (hash(seed ^ 23, at) - 0.5) * 0.5;
    if light / (leaf + light).max(1e-6) + spread > 0.5 {
        LIGHT
    } else {
        LEAF
    }
}

/// A coarser version that still has a trunk.
fn thinned(
    shares: &Shares,
    plan: &Plan,
    hidden: [f32; 3],
    (voxel, level): (f32, usize),
    seed: u32,
) -> Dense {
    let wide = voxel * (1 << level) as f32;
    // The trunk is one line of voxels, however thin it is.
    let mut spine = vec![false; shares.all.len()];
    for ends in plan.spine.windows(2) {
        for t in [0.0, 0.25, 0.5, 0.75] {
            let at = (ends[0] + (ends[1] - ends[0]) * t).to_array();
            let at: [i32; 3] = std::array::from_fn(|a| {
                let middle = if a == 1 { 0.0 } else { 0.5 };
                let finest = (at[a] / voxel + middle).floor() as i32;
                (1..=level).fold(finest, |at, level| halved(at, a, level)) - shares.low[a]
            });
            if (0..3).all(|a| (0..shares.size[a]).contains(&at[a])) {
                let [x, y, z] = at;
                let index = x + shares.size[0] * (y + shares.size[1] * z);
                spine[index as usize] = true;
            }
        }
    }
    let mut marked = Shares {
        all: shares.all.clone(),
        ..*shares
    };
    for (share, is_spine) in marked.all.iter_mut().zip(&spine) {
        share.filled += if *is_spine { 2.0 } else { 0.0 };
    }
    // As many lines of sight have to be closed as it takes for the same area.
    let mut lines: Vec<f32> = marked.views().concat();
    lines.sort_by(|a, b| b.total_cmp(a));
    let count = (hidden.iter().sum::<f32>() / (wide * wide)).round() as usize;
    let enough = lines[count.clamp(1, lines.len()) - 1].clamp(0.02, 1.0);

    let end: [i32; 3] = std::array::from_fn(|a| shares.low[a] + shares.size[a]);
    let mut dense = Dense::new(shares.low, end);
    for (i, at) in shares.places() {
        let share = &marked.all[i];
        // What is under the ground only has to be there.
        let is_buried = at[1] + shares.low[1] < 0 && share.filled > 0.1;
        if share.filled < enough && !is_buried {
            continue;
        }
        let place: [i32; 3] = std::array::from_fn(|a| at[a] + shares.low[a] - dense.low[a]);
        let index = dense.at(place);
        let mut part = part_of(share, seed, at);
        let leaves = share.seen[3..].iter().sum::<f32>();
        if spine[i] && leaves * 0.6 < share.seen[1] + share.seen[2] {
            part = BARK;
        }
        dense.parts[index] = part;
    }
    dense
}

/// A crown that stands on the ground, as high as it takes to hide as much as the whole tree does.
/// With their real height, forests would look like posts.
fn grounded(shares: &Shares, hidden: [f32; 3], wide: f32, seed: u32) -> Dense {
    let [nx, _, nz] = shares.size;
    let mut columns = vec![Share::default(); (nx * nz) as usize];
    for (i, [x, y, z]) in shares.places() {
        if y + shares.low[1] < 0 {
            continue;
        }
        let column = &mut columns[(x + nx * z) as usize];
        column.filled += shares.all[i].filled;
        for (sum, seen) in column.seen.iter_mut().zip(shares.all[i].seen) {
            *sum += seen;
        }
    }
    let mut order: Vec<usize> = (0..columns.len()).collect();
    order.sort_by(|a, b| columns[*b].filled.total_cmp(&columns[*a].filled));
    let area = wide * wide;
    let count = ((hidden[1] / area).round() as usize).max(1);
    let chosen = &order[..count.min(order.len())];
    let row = |of: fn(i32, i32) -> i32| {
        let mut rows: Vec<i32> = chosen.iter().map(|i| of(*i as i32, nx)).collect();
        rows.sort_unstable();
        rows.dedup();
        rows.len() as f32
    };
    let across = (row(|i, nx| i % nx) + row(|i, nx| i / nx)) * 0.5;
    let side = (hidden[0] + hidden[2]) * 0.5;
    let height = ((side / (across * area)).round() as i32).max(1);

    let low = [shares.low[0], -1, shares.low[2]];
    let mut dense = Dense::new(low, [low[0] + nx, height, low[2] + nz]);
    for i in chosen {
        let (x, z) = (*i as i32 % nx, *i as i32 / nx);
        // Trunks count as leaves from here on.
        let mut share = columns[*i];
        share.seen[usize::from(BARK)] = 0.0;
        share.seen[usize::from(MARK)] = 0.0;
        for y in -1..height {
            let place = [
                x + low[0] - dense.low[0],
                y - dense.low[1],
                z + low[2] - dense.low[2],
            ];
            let index = dense.at(place);
            dense.parts[index] = part_of(&share, seed, [x, y, z]);
        }
    }
    dense
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kind::{DEFAULT_TREES, parse_trees};
    use crate::{Library, SIZES, TURNS};
    use brick_world::Scale;
    use std::collections::HashSet;

    fn library(centimeters: f32) -> Library {
        let scale = Scale::from_centimeters(centimeters);
        let kinds = parse_trees(DEFAULT_TREES).unwrap();
        Library::new(kinds, scale, scale.levels(3.2))
    }

    /// Square meters that a model hides from the side, and whether there is a gap between the ground
    /// and its top.
    fn seen(model: &Model, level: usize, voxel: f32) -> (f32, bool) {
        let [low, high] = model.bounds(level, 0);
        let mut count = 0;
        let mut has_gap = low[1] > 0;
        for y in 0..high[1] {
            let row = (low[0]..high[0]).filter(|x| {
                let mut line = low[2]..high[2];
                line.any(|z| model.part(level, [*x, y, z], 0) != AIR)
            });
            let filled = row.count();
            count += filled;
            has_gap |= filled == 0;
        }
        (
            count as f32 * (voxel * (1 << level) as f32).powi(2),
            has_gap,
        )
    }

    #[test]
    fn trees_look_alike_at_every_level() {
        for size in [5.0, 7.5, 12.5] {
            let library = library(size);
            let voxel = library.scale.meters();
            for (i, kind) in library.kinds().iter().enumerate() {
                for step in [0, 3, SIZES - 1] {
                    let model = library.model(i, step);
                    let (fine, _) = seen(model, 0, voxel);
                    for level in 1..library.levels {
                        let wide = voxel * (1 << level) as f32;
                        let name = format!("{} {step}, level {level}, {size} cm", kind.name);
                        let (coarse, has_gap) = seen(model, level, voxel);
                        if coarse == 0.0 {
                            assert!(fine < wide * wide * 0.6, "{name} is gone");
                            continue;
                        }
                        // Whole voxels cannot match small trees better than this.
                        let slack = wide * wide * 1.6;
                        let fits = coarse < fine * 1.7 + slack && coarse > fine * 0.6 - slack;
                        assert!(fits, "{name}: {coarse:.1} instead of {fine:.1} m²");
                        // Thin twigs may come apart, but whole crowns may not float.
                        assert!(!has_gap || kind.leaves.is_empty(), "{name} floats");
                    }
                }
            }
        }
    }

    #[test]
    fn trees_stay_within_their_bounds() {
        // The smallest voxels show a model several times as large as its own.
        for size in [2.5, 7.5] {
            let library = library(size);
            for (i, kind) in library.kinds().iter().enumerate() {
                let most = (kind.reach() / library.scale.meters()).ceil() as i32 + 8;
                for step in [0, SIZES - 1] {
                    let model = library.model(i, step);
                    assert!(model.radius <= most, "{}: {}", kind.name, model.radius);
                    assert!(model.top > 0);
                    for turn in 0..TURNS {
                        let [low, high] = model.bounds(2, turn);
                        let mut inside = 0;
                        let around = |a: usize| low[a] - 3..high[a] + 3;
                        for z in around(2) {
                            for y in around(1) {
                                for x in around(0) {
                                    let at = [x, y, z];
                                    if model.part(2, at, turn) != AIR {
                                        inside += 1;
                                        let fits =
                                            (0..3).all(|a| (low[a]..high[a]).contains(&at[a]));
                                        assert!(fits, "{} {turn} at {at:?}", kind.name);
                                    }
                                }
                            }
                        }
                        assert!(inside > 0 || low == high, "{} is empty", kind.name);
                    }
                }
            }
        }
    }

    /// At 2.5 cm, the world is finer than the models.
    #[test]
    fn nothing_reaches_past_the_radius() {
        let library = library(2.5);
        for (i, kind) in library.kinds().iter().enumerate() {
            let model = library.model(i, 0);
            let [low, high] = model.bounds(0, 0);
            let past = model.radius + 1;
            for y in low[1]..high[1] {
                for across in -past..=past {
                    for side in [-past, past] {
                        for at in [[side, y, across], [across, y, side]] {
                            let part = model.part(0, at, 0);
                            assert!(part == AIR, "{} reaches {at:?}", kind.name);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn snowy_trees_keep_their_snow_at_every_level() {
        let library = library(7.5);
        for (i, kind) in library.kinds().iter().enumerate() {
            if kind.cover.1 <= 0.0 {
                continue;
            }
            for level in 0..library.levels {
                let mut parts = HashSet::new();
                for step in 0..SIZES {
                    let model = library.model(i, step);
                    let [low, high] = model.bounds(level, 0);
                    for y in low[1]..high[1] {
                        for z in low[2]..high[2] {
                            let row = (low[0]..high[0]).map(|x| model.part(level, [x, y, z], 0));
                            parts.extend(row);
                        }
                    }
                }
                // Where no size of the kind can be seen, there is nothing to put snow on.
                let is_seen = parts.iter().any(|part| *part != AIR);
                let snow = parts.contains(&COVER);
                assert!(
                    snow || !is_seen,
                    "{} has no snow at level {level}",
                    kind.name
                );
            }
        }
    }

    #[test]
    fn coarse_voxels_stay_around_the_foot() {
        for level in 1..8 {
            let last = (1..=level).fold(0, |at, level| halved(at, 0, level));
            assert_eq!(last, 0, "the foot moves at level {level}");
        }
        // The first voxel above the ground stays the first one.
        assert_eq!(halved(0, 1, 1), 0);
        assert_eq!(halved(-1, 1, 1), -1);
    }
}
