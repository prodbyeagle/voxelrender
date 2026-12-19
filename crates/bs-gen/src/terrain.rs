//! The shape of the land, and what it is made of.
//!
//! Several slow maps lie on top of each other, much like in Minecraft: how far inland a place is,
//! how worn down the land is, where ridges and valleys run, and the climate. Together they decide
//! the height of the ground and the biome.
//!
//! Positions are in world voxels, and the sea is at height 0. Every function can produce the world
//! at any level of detail, where a voxel is `1 << level` world voxels wide.

use crate::biome::{Biome, Climate, DEFAULT_BIOMES, parse_biomes};
use crate::noise::{fbm, hash, perlin};
use crate::trees::Tree;
use bs_core::Mood;
use bs_world::{BRICK_SIZE, Voxels, materials::*, voxel_index};
use std::collections::HashMap;

const SIZE: i32 = BRICK_SIZE as i32;
/// Water fills everything below this that is open to the sky.
const SEA_LEVEL: i32 = 0;
/// Caves reach down to this height, and are filled with lava up to another.
const CAVE_BOTTOM: i32 = -320;
const LAVA_LEVEL: i32 = -256;
/// Caves stay this far below the ground, except where there are entrances.
const CAVE_COVER: i32 = 30;
/// Cave walls are where the cave field crosses this value.
const CAVE_RADIUS: f32 = 0.022;
/// Crystals grow in rock where the field is below this multiple of the radius...
const CRYSTAL_REACH: f32 = 1.35;
/// ...and another noise is above this.
const CRYSTAL_NOISE: f32 = 0.52;
/// Trees stand on a jittered grid with cells this wide. No tree reaches past a neighboring cell.
const TREE_SPACING: i32 = 96;
/// Levels with actual trees. Further away they are smaller than a voxel, and the ground is
/// speckled in their color instead.
const TREE_LEVELS: usize = 7;
/// Share of the ground that looks like forest from a distance where trees stand as close as
/// possible. More than they cover when seen from above, because they hide the ground behind them.
const TREE_COVER: f32 = 0.6;
/// Levels with caves. Further away nobody can look into them.
const CAVE_LEVELS: usize = 3;
/// The tallest thing that grows on plain ground.
const PLANT_HEIGHT: i32 = 4;
/// Slopes steeper than this are bare rock.
const STEEP: f32 = 1.05;
/// Biomes end at ragged lines. This is how far their edges are moved, in units of climate.
const RAGGED: f32 = 0.12;

/// What can be changed about a world without touching code. 1 is normal for all of them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldSettings {
    pub seed: u32,
    pub mountains: f32,
    pub hills: f32,
    pub caves: f32,
    pub trees: f32,
    pub biome_size: f32,
}

impl Default for WorldSettings {
    fn default() -> Self {
        Self {
            seed: 1,
            mountains: 1.0,
            hills: 1.0,
            caves: 1.0,
            trees: 1.0,
            biome_size: 1.0,
        }
    }
}

pub struct Terrain {
    seed: u32,
    settings: WorldSettings,
    biomes: Vec<Biome>,
}

/// Maps that change slowly from place to place.
#[derive(Clone, Copy, Debug, Default)]
struct Slow {
    /// From -1, deep sea, over about -0.15, the coast, to 1.
    inland: f32,
    /// Height of mountains, in voxels.
    relief: f32,
    /// Zero along the lines where rivers run.
    ridge: f32,
    temperature: f32,
    moisture: f32,
    magic: f32,
    hills: f32,
    dunes: f32,
    /// Caves are open to the surface where this is above 0.
    entrance: f32,
}

impl Slow {
    fn mix(a: &Self, b: &Self, t: f32) -> Self {
        let mix = |get: fn(&Self) -> f32| get(a) + (get(b) - get(a)) * t;
        Self {
            inland: mix(|s| s.inland),
            relief: mix(|s| s.relief),
            ridge: mix(|s| s.ridge),
            temperature: mix(|s| s.temperature),
            moisture: mix(|s| s.moisture),
            magic: mix(|s| s.magic),
            hills: mix(|s| s.hills),
            dunes: mix(|s| s.dunes),
            entrance: mix(|s| s.entrance),
        }
    }

    /// Climate on the ground at some height. It gets colder higher up.
    fn climate(&self, height: f32) -> Climate {
        Climate {
            temperature: self.temperature - (height - 220.0).max(0.0) / 620.0,
            moisture: self.moisture,
            magic: self.magic,
        }
    }
}

/// Everything about an 8×8 column of voxels that does not depend on height.
pub struct Column {
    level: usize,
    x: i32,
    z: i32,
    ground: [Ground; BRICK_SIZE * BRICK_SIZE],
    bottom: i32,
    /// Nothing but trees is above this.
    ground_top: i32,
    top: i32,
    has_entrance: bool,
    trees: Vec<Tree>,
}

#[derive(Clone, Copy)]
struct Ground {
    height: i32,
    biome: u8,
    steep: bool,
    snowy: bool,
    entrance: bool,
}

/// Remembers trees, as every column near one needs it. One per thread.
#[derive(Default)]
pub struct TreeCache(HashMap<(i32, i32), Option<Tree>>);

/// Connects points with lines. They must be in order of their first values.
fn spline(points: &[(f32, f32)], x: f32) -> f32 {
    let after = points.partition_point(|(px, _)| *px <= x);
    if after == 0 {
        return points[0].1;
    }
    let (x0, y0) = points[after - 1];
    let Some((x1, y1)) = points.get(after) else {
        return y0;
    };
    let t = (x - x0) / (x1 - x0);
    y0 + (y1 - y0) * t * t * (3.0 - 2.0 * t)
}

/// Goes from 0 to 1 between the edges, which may be in either order.
fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

impl Terrain {
    pub fn new(settings: WorldSettings, biomes: Vec<Biome>) -> Self {
        assert!(!biomes.is_empty() && biomes.len() < 256);
        Self {
            seed: settings.seed,
            settings,
            biomes,
        }
    }

    /// A world with the biomes and settings that come with the game.
    pub fn with_seed(seed: u32) -> Self {
        let biomes = parse_biomes(DEFAULT_BIOMES).expect("the included biomes are valid");
        let settings = WorldSettings {
            seed,
            ..WorldSettings::default()
        };
        Self::new(settings, biomes)
    }

    pub fn settings(&self) -> &WorldSettings {
        &self.settings
    }

    pub fn biomes(&self) -> &[Biome] {
        &self.biomes
    }

    fn slow(&self, x: i32, z: i32) -> Slow {
        let (x, z) = (f64::from(x), f64::from(z));
        // Noise rarely gets past 0.6. Stretch it to about -1 to 1.
        let map = |salt: u32, wavelength: f64, octaves| {
            fbm(self.seed ^ salt, x, z, wavelength, octaves, 0.0) * 1.7
        };
        let size = f64::from(self.settings.biome_size);
        let inland = map(0x3A7C, 22_000.0, 4) + 0.22;
        let erosion = map(0x51D6, 11_000.0, 3);
        let relief = spline(
            &[
                (-0.9, 1150.0),
                (-0.6, 820.0),
                (-0.35, 430.0),
                (-0.1, 150.0),
                (0.2, 48.0),
                (0.6, 18.0),
            ],
            erosion,
        );
        let mut slow = Slow {
            inland,
            relief: relief * smoothstep(-0.18, 0.2, inland) * self.settings.mountains,
            ridge: map(0x9EA4, 4600.0, 4),
            temperature: map(0x7E39, 15_000.0 * size, 2),
            moisture: map(0x4D01, 11_000.0 * size, 2),
            magic: smoothstep(0.34, 0.46, map(0x3A61, 9_000.0 * size, 2)),
            ..Slow::default()
        };
        // Only where there is rock. Holes in flat meadows look like mistakes.
        let opening = perlin(self.seed ^ 0xE27, x / 900.0, 0.5, z / 900.0);
        slow.entrance = (opening - 0.05).min((slow.relief - 220.0) / 400.0);
        // Blend what biomes do to the ground, or there would be steps between them.
        let climate = slow.climate(0.0);
        let mut total = 0.0;
        for biome in &self.biomes {
            let weight = (-climate.distance(&biome.climate) * 14.0).exp() + 1e-9;
            slow.hills += biome.hills * weight;
            slow.dunes += biome.dunes * weight;
            total += weight;
        }
        slow.hills *= self.settings.hills / total;
        slow.dunes *= self.settings.hills / total;
        slow
    }

    /// Ground height, leaving out features smaller than `detail`.
    fn surface(&self, slow: &Slow, x: i32, z: i32, detail: f64) -> f32 {
        let (x, z) = (f64::from(x), f64::from(z));
        let base = spline(
            &[
                (-1.0, -420.0),
                (-0.55, -250.0),
                (-0.32, -90.0),
                (-0.2, -16.0),
                (-0.13, 5.0),
                (0.0, 26.0),
                (0.35, 70.0),
                (0.8, 140.0),
            ],
            slow.inland,
        );
        // Folding the map twice turns its zero lines into valleys, with ridges halfway between.
        let fold = 1.0 - ((slow.ridge.abs() * 3.0).min(3.0) - 2.0).abs();
        let peak = ((fold + 1.0) * 0.5).clamp(0.0, 1.0).powf(1.5);

        let rough = fbm(self.seed ^ 0x6C1F, x, z, 1500.0, 7, detail);
        let crests = (1.0 - rough.abs() * 2.2).max(0.0).powi(2);
        let mountains = slow.relief * (peak * (0.5 + 0.5 * crests) + rough * 0.16);

        let hills = fbm(self.seed, x, z, 640.0, 6, detail) * 26.0 * slow.hills;
        let mut height = base + mountains + hills;
        if slow.dunes > 0.01 {
            let wind = fbm(self.seed ^ 0xD07E, x + z * 0.4, z * 0.45, 420.0, 3, detail);
            height += (1.0 - wind.abs() * 2.4).max(0.0).powi(2) * 46.0 * slow.dunes;
        }

        // Rivers follow the valleys, with gentle banks, but do not cut through mountains.
        let distance = slow.ridge.abs();
        let lowland = smoothstep(260.0, 90.0, slow.relief) * smoothstep(-0.16, -0.05, slow.inland);
        let bank = smoothstep(0.2, 0.03, distance) * lowland;
        if bank > 0.0 && height > 4.0 {
            height += (4.0 + (height - 4.0) * 0.12 - height) * bank;
        }
        let bed = smoothstep(0.045, 0.012, distance) * lowland;
        if height > -14.0 {
            height += (-14.0 - height) * bed;
        }
        height
    }

    /// Height of the topmost ground voxel plus one, at full detail.
    pub fn height(&self, x: i32, z: i32) -> i32 {
        self.surface(&self.slow(x, z), x, z, 0.0).floor() as i32
    }

    /// The biome with the best climate. `ragged` moves the edges a little, from -1 to 1.
    fn pick_biome(&self, climate: &Climate, ragged: f32) -> u8 {
        let moved = Climate {
            temperature: climate.temperature + ragged * RAGGED,
            moisture: climate.moisture - ragged * RAGGED,
            magic: climate.magic + ragged * RAGGED,
        };
        let distances = self.biomes.iter().map(|b| moved.distance(&b.climate));
        let best = distances.enumerate().min_by(|a, b| a.1.total_cmp(&b.1));
        best.map_or(0, |(i, _)| i as u8)
    }

    /// The biome at a place, for showing its name.
    pub fn biome_at(&self, x: i32, z: i32) -> &Biome {
        let slow = self.slow(x, z);
        let height = self.surface(&slow, x, z, 0.0);
        &self.biomes[self.pick_biome(&slow.climate(height), 0.0) as usize]
    }

    /// The mood at a place. Changes gradually, over a wider area than the ground does.
    pub fn mood_at(&self, x: i32, z: i32) -> Mood {
        // The average of the surroundings, so that it starts to change before the ground does. The
        // points lie on a spiral: a border never reaches many of them at once, so the mood does
        // not change in steps.
        const POINTS: usize = 32;
        const REACH: f32 = 600.0;
        (0..POINTS).fold(Mood::default(), |mood, i| {
            let distance = REACH * ((i as f32 + 0.5) / POINTS as f32).sqrt();
            let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
            let [dx, dz] = [cos, sin].map(|a| (a * distance) as i32);
            mood.towards(&self.local_mood(x + dx, z + dz), 1.0 / (i + 1) as f32)
        })
    }

    fn local_mood(&self, x: i32, z: i32) -> Mood {
        let climate = self.slow(x, z).climate(0.0);
        let mut mood = Mood::default();
        let mut total = 0.0;
        for biome in &self.biomes {
            let weight = (-climate.distance(&biome.climate) * 9.0).exp() + 1e-9;
            total += weight;
            mood = mood.towards(&biome.mood, weight / total);
        }
        mood
    }

    /// Looks for a dry and flat spot without trees, closest to a place first. With a biome, the
    /// spot is well inside of it.
    pub fn find_spot(&self, from: [i32; 2], biome: Option<usize>) -> Option<[i32; 2]> {
        // Biomes can be far away. Search for their climate in large steps first.
        let start = match biome {
            // Out of the sea, if need be.
            None => ring_search(from, 500, 130, |x, z| {
                let slow = self.slow(x, z);
                slow.inland > -0.08 && slow.relief < 420.0
            })?,
            Some(biome) => ring_search(from, 700, 130, |x, z| {
                let slow = self.slow(x, z);
                let around = [(0, 0), (500, 0), (-500, 0), (0, 500), (0, -500)];
                slow.inland > 0.0
                    && slow.relief < 420.0
                    && around.iter().all(|(dx, dz)| {
                        let climate = self.slow(x + dx, z + dz).climate(60.0);
                        self.pick_biome(&climate, 0.0) as usize == biome
                    })
            })?,
        };
        ring_search(start, 24, 120, |x, z| self.is_good_spot(x, z))
    }

    fn is_good_spot(&self, x: i32, z: i32) -> bool {
        let height = self.height(x, z);
        let around = [(6, 0), (-6, 0), (0, 6), (0, -6)];
        height > SEA_LEVEL + 6
            && around
                .iter()
                .all(|(dx, dz)| (self.height(x + dx, z + dz) - height).abs() <= 4)
            && !self.carved(x, height - 6, z, height)
            && !self.is_under_tree(x, z)
    }

    /// Whether a tree's crown is overhead or right in front of one's face.
    fn is_under_tree(&self, x: i32, z: i32) -> bool {
        let gap = 10;
        let distance = Tree::MAX_RADIUS + gap;
        let cells = |at: i32| {
            (at - distance).div_euclid(TREE_SPACING)..=(at + distance).div_euclid(TREE_SPACING)
        };
        cells(z)
            .flat_map(|cell_z| cells(x).map(move |cell_x| (cell_x, cell_z)))
            .filter_map(|(cell_x, cell_z)| self.tree(cell_x, cell_z))
            .any(|tree| (tree.x - x).pow(2) + (tree.z - z).pow(2) < (tree.radius + gap).pow(2))
    }

    /// Prepares a column of bricks. `brick_x` and `brick_z` count bricks of this level.
    pub fn column(
        &self,
        level: usize,
        brick_x: i32,
        brick_z: i32,
        cache: &mut TreeCache,
    ) -> Column {
        const EDGE: usize = BRICK_SIZE + 1;
        let voxel = 1 << level;
        let width = SIZE * voxel;
        let (x, z) = (brick_x * width, brick_z * width);
        let middle = voxel / 2;

        // The slow maps are nearly straight across a small column, so its corners are enough.
        let corners = [(0, 0), (width, 0), (0, width), (width, width)]
            .map(|(dx, dz)| self.slow(x + middle + dx, z + middle + dz));
        let slow_at = |dx: i32, dz: i32| {
            if level > 4 {
                return self.slow(x + dx * voxel + middle, z + dz * voxel + middle);
            }
            let (tx, tz) = (dx as f32 / SIZE as f32, dz as f32 / SIZE as f32);
            let near = Slow::mix(&corners[0], &corners[1], tx);
            Slow::mix(&near, &Slow::mix(&corners[2], &corners[3], tx), tz)
        };

        // Sample in the middle of voxels, with one more row to measure slopes.
        let samples: [(Slow, f32); EDGE * EDGE] = std::array::from_fn(|i| {
            let (dx, dz) = ((i % EDGE) as i32, (i / EDGE) as i32);
            let slow = slow_at(dx, dz);
            let (x, z) = (x + dx * voxel + middle, z + dz * voxel + middle);
            let height = self.surface(&slow, x, z, f64::from(voxel) * 2.0);
            (slow, height)
        });
        let ground: [Ground; _] = std::array::from_fn(|i| {
            let (dx, dz) = (i % BRICK_SIZE, i / BRICK_SIZE);
            let at = dx + dz * EDGE;
            let (slow, height) = samples[at];
            let slope_x = samples[at + 1].1 - height;
            let slope_z = samples[at + EDGE].1 - height;
            let slope = (slope_x * slope_x + slope_z * slope_z).sqrt() / voxel as f32;

            let (x, z) = (
                x + dx as i32 * voxel + middle,
                z + dz as i32 * voxel + middle,
            );
            let speckle = (hash(self.seed ^ 0x5EED, x >> level, 0, z >> level) & 0xFF) as f32;
            let blobs = perlin(
                self.seed ^ 0xB10B,
                f64::from(x) / 110.0,
                0.5,
                f64::from(z) / 110.0,
            );
            let ragged = (speckle / 255.0 - 0.5) * 0.5 + blobs;
            let climate = slow.climate(height);
            Ground {
                height: height.floor() as i32,
                biome: self.pick_biome(&climate, ragged),
                steep: slope > STEEP + ragged * 0.25,
                snowy: climate.temperature + ragged * 0.06 < -0.78,
                entrance: slow.entrance > 0.0,
            }
        });
        let bottom = ground.iter().map(|g| g.height).min().unwrap_or(0);
        let highest = ground.iter().map(|g| g.height).max().unwrap_or(0);

        let mut trees = Vec::new();
        if level < TREE_LEVELS {
            let cell = |at: i32| at.div_euclid(TREE_SPACING);
            let reach = Tree::MAX_RADIUS;
            for cell_z in cell(z - TREE_SPACING)..=cell(z + width + TREE_SPACING) {
                for cell_x in cell(x - TREE_SPACING)..=cell(x + width + TREE_SPACING) {
                    let near = |tree: &Tree| {
                        (x - reach..=x + width + reach).contains(&tree.x)
                            && (z - reach..=z + width + reach).contains(&tree.z)
                    };
                    let tree = cache
                        .0
                        .entry((cell_x, cell_z))
                        .or_insert_with(|| self.tree(cell_x, cell_z));
                    trees.extend(tree.filter(near));
                }
            }
        }
        let ground_top = (highest + PLANT_HEIGHT).max(SEA_LEVEL);
        let top = trees.iter().map(Tree::top).fold(ground_top, i32::max);
        Column {
            level,
            x,
            z,
            ground,
            bottom,
            ground_top: ground_top + voxel,
            top: top + voxel,
            has_entrance: ground.iter().any(|g| g.entrance),
            trees,
        }
    }

    fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        let h = hash(self.seed ^ 0x7EEE, cell_x, 0, cell_z);
        let jitter = |bits: u32| (bits & 0xFF) as i32 * (TREE_SPACING - 8) / 256;
        let x = cell_x * TREE_SPACING + jitter(h);
        let z = cell_z * TREE_SPACING + jitter(h >> 8);
        let slow = self.slow(x, z);
        let climate = slow.climate(0.0);
        let biome = &self.biomes[self.pick_biome(&climate, 0.0) as usize];
        // Trees form groups with clearings between them.
        let groups = perlin(
            self.seed ^ 0x6209,
            f64::from(x) / 700.0,
            0.5,
            f64::from(z) / 700.0,
        );
        let density = biome.trees * self.settings.trees * (1.0 + groups * 1.2);
        if (h >> 16) as f32 / 65536.0 >= density {
            return None;
        }
        let height = |x, z| self.surface(&slow, x, z, 0.0).floor() as i32;
        let base = height(x, z);
        let grows = base > SEA_LEVEL + 5
            && slow.climate(base as f32).temperature > -1.25
            && (height(x + 8, z) - base).abs() < 9
            && (height(x, z + 8) - base).abs() < 9
            && !self.carved(x, base - 4, z, base);
        let h = hash(self.seed ^ 0x71EE, cell_x, 1, cell_z);
        grows.then(|| Tree::new(biome, [x, base, z], h, self.seed))
    }

    /// Distance from the center line of the nearest tunnel, in noise units. Tunnels run where two
    /// independent noise fields are both close to zero.
    fn cave_field(&self, x: i32, y: i32, z: i32) -> f32 {
        if y < CAVE_BOTTOM || self.settings.caves <= 0.0 {
            return 1.0;
        }
        let [x, y, z] = [
            f64::from(x) / 250.0,
            f64::from(y) / 150.0,
            f64::from(z) / 250.0,
        ];
        let a = perlin(self.seed ^ 0xCA5E, x, y, z);
        let b = perlin(self.seed ^ 0x0CA5, x, y, z);
        (a * a + b * b) / self.settings.caves
    }

    /// Whether a cave opens to the surface here.
    fn carved(&self, x: i32, y: i32, z: i32, height: i32) -> bool {
        let covered = self.slow(x, z).entrance <= 0.0 && height - y < CAVE_COVER;
        !covered && self.cave_field(x, y, z) < CAVE_RADIUS
    }

    /// The voxels of one brick, or `None` if it is all air. `brick_y` counts bricks of the
    /// column's level.
    pub fn brick(&self, column: &Column, brick_y: i32) -> Option<Voxels> {
        let voxel = 1 << column.level;
        let low = brick_y * SIZE * voxel;
        if low >= column.top {
            return None;
        }
        let high = low + SIZE * voxel;
        let reaches = |tree: &&Tree| {
            let overlaps = |at: i32, start: i32| {
                at + tree.radius >= start && at - tree.radius <= start + SIZE * voxel
            };
            tree.base - 8 <= high
                && tree.top() >= low
                && overlaps(tree.x, column.x)
                && overlaps(tree.z, column.z)
        };
        let has_trees = column.trees.iter().any(|tree| reaches(&tree));
        if low >= column.ground_top && !has_trees {
            return None;
        }
        let trees: &[Tree] = if has_trees { &column.trees } else { &[] };

        // Soil ends and caves start above this.
        let deep = high < column.bottom - CAVE_COVER;
        let cave_top = column.top.min(column.ground_top);
        let has_caves = column.level < CAVE_LEVELS
            && high > CAVE_BOTTOM
            && low < cave_top - if column.has_entrance { 0 } else { CAVE_COVER };
        let cave = has_caves.then(|| self.sample_cave(column, low));
        let cave = cave.filter(|c| c.iter().any(|v| *v < CAVE_RADIUS * CRYSTAL_REACH));
        let Some(cave) = cave else {
            return Some(if deep {
                [STONE; _]
            } else {
                self.fill(column, low, trees, &[1.0; _])
            });
        };
        let cave = interpolate(&cave);
        Some(if deep {
            self.fill_deep(column, low, &cave)
        } else {
            self.fill(column, low, trees, &cave)
        })
    }

    /// Fills a brick that lies entirely in rock. Most bricks do, so this takes shortcuts.
    fn fill_deep(&self, column: &Column, low: i32, cave: &CaveField) -> Voxels {
        let voxel = 1 << column.level;
        // One material per layer, as lava only fills caves up to its level.
        let hollow: [u16; BRICK_SIZE] = std::array::from_fn(|y| {
            let middle = low + y as i32 * voxel + voxel / 2;
            if middle < LAVA_LEVEL { LAVA } else { AIR }
        });
        let mut voxels: Voxels = std::array::from_fn(|i| {
            if cave[i] < CAVE_RADIUS {
                hollow[i / BRICK_SIZE % BRICK_SIZE]
            } else {
                STONE
            }
        });
        // Crystal noise changes slowly. Where it is low in the middle, it is nowhere high enough.
        let middle = [column.x, low, column.z].map(|c| c + SIZE / 2 * voxel);
        if column.level == 0 && self.crystal_noise(middle) < 0.0 {
            return voxels;
        }
        for (i, material) in voxels.iter_mut().enumerate() {
            let is_wall = (CAVE_RADIUS..CAVE_RADIUS * CRYSTAL_REACH).contains(&cave[i]);
            let i = i as i32;
            let at = [
                column.x + i % SIZE * voxel + voxel / 2,
                low + i / SIZE % SIZE * voxel + voxel / 2,
                column.z + i / (SIZE * SIZE) * voxel + voxel / 2,
            ];
            if is_wall && self.crystal_noise(at) > CRYSTAL_NOISE {
                *material = CRYSTAL;
            }
        }
        voxels
    }

    fn crystal_noise(&self, at: [i32; 3]) -> f32 {
        let [x, y, z] = at.map(|c| f64::from(c) / 22.0);
        perlin(self.seed ^ 0xC275, x, y, z)
    }

    fn fill(&self, column: &Column, low: i32, trees: &[Tree], cave: &CaveField) -> Voxels {
        let voxel = 1 << column.level;
        let mut voxels: Voxels = [AIR; _];
        for z in 0..BRICK_SIZE {
            for x in 0..BRICK_SIZE {
                let ground = column.ground[x + z * BRICK_SIZE];
                for y in 0..BRICK_SIZE {
                    let at = [
                        column.x + x as i32 * voxel + voxel / 2,
                        low + y as i32 * voxel + voxel / 2,
                        column.z + z as i32 * voxel + voxel / 2,
                    ];
                    let cave = cave[voxel_index(x, y, z)];
                    let mut material = self.voxel(column.level, at, ground, cave);
                    if material == AIR {
                        let found = trees.iter().map(|tree| tree.voxel(column.level, at));
                        material = found.into_iter().find(|m| *m != AIR).unwrap_or(AIR);
                    }
                    voxels[voxel_index(x, y, z)] = material;
                }
            }
        }
        voxels
    }

    fn voxel(&self, level: usize, [x, y, z]: [i32; 3], ground: Ground, cave: f32) -> u16 {
        let depth = ground.height - y;
        let biome = &self.biomes[ground.biome as usize];
        if depth <= 0 {
            return self.above_ground(level, [x, y, z], ground, cave);
        }
        // Keep the beds of lakes closed, and the ground without entrances.
        let covered = !ground.entrance || ground.height <= SEA_LEVEL + 6;
        if cave < CAVE_RADIUS && !(covered && depth < CAVE_COVER) {
            return if y < LAVA_LEVEL { LAVA } else { AIR };
        }
        let is_wall = cave < CAVE_RADIUS * CRYSTAL_REACH && depth > CAVE_COVER;
        if is_wall && self.crystal_noise([x, y, z]) > CRYSTAL_NOISE {
            return CRYSTAL;
        }
        // The topmost voxel shows what is on the surface, however far down its middle is. So does
        // the one below, or coarse steps in the ground would have walls of bare rock.
        let on_top = level > 0 && depth <= 2 << level;
        match depth {
            _ if on_top && ground.height < SEA_LEVEL => {
                if ground.snowy {
                    ICE
                } else {
                    WATER
                }
            }
            _ if ground.steep => biome.rock,
            _ if ground.snowy && (on_top || depth <= 4) => SNOW,
            _ if ground.height <= SEA_LEVEL + 3 && (on_top || depth <= 12) => biome.shore,
            _ if on_top && level >= TREE_LEVELS => self.distant_ground(level, x, z, biome),
            _ if on_top || depth <= 3 => biome.ground,
            ..=18 => biome.soil,
            _ => biome.rock,
        }
    }

    /// Ground with stand-ins for trees, where voxels are bigger than they are.
    fn distant_ground(&self, level: usize, x: i32, z: i32, biome: &Biome) -> u16 {
        let h = hash(self.seed ^ 0xF03E, x >> level, 0, z >> level);
        let cover = (biome.trees * self.settings.trees).min(1.0) * TREE_COVER;
        if (h >> 8 & 0xFFFF) as f32 / 65536.0 < cover {
            biome.leaves[(h >> 24) as usize * biome.leaves.len() / 256]
        } else {
            biome.ground
        }
    }

    fn above_ground(&self, level: usize, [x, y, z]: [i32; 3], ground: Ground, cave: f32) -> u16 {
        if y < SEA_LEVEL {
            let on_top = y + (1 << level) >= SEA_LEVEL;
            return if ground.snowy && on_top { ICE } else { WATER };
        }
        // Nothing grows on rock, on the shore, in snow, or over a cave mouth.
        let bare = ground.steep || ground.snowy || ground.height <= SEA_LEVEL + 3;
        if level > 0 || bare || cave < CAVE_RADIUS * 1.1 {
            return AIR;
        }
        let biome = &self.biomes[ground.biome as usize];
        let h = hash(self.seed ^ 0xF10E, x, 0, z);
        let above = y - ground.height;
        // Out of 1024 places, so many have something growing.
        let grass = (36.0 * biome.plants) as u32;
        let flowers = (2.4 * biome.plants).ceil() as u32;
        match h & 1023 {
            n if n < flowers && above < PLANT_HEIGHT - 1 => biome.ground,
            n if n < flowers && above == PLANT_HEIGHT - 1 => biome.flower,
            n if n < grass && above <= (h >> 16 & 1) as i32 => biome.ground,
            _ => AIR,
        }
    }

    /// Samples the cave field every four voxels. It is smooth enough to interpolate between.
    fn sample_cave(&self, column: &Column, low: i32) -> [f32; 27] {
        let spacing = 4 << column.level;
        std::array::from_fn(|i| {
            let i = i as i32;
            self.cave_field(
                column.x + i % 3 * spacing,
                low + i / 3 % 3 * spacing,
                column.z + i / 9 * spacing,
            )
        })
    }
}

/// Tries places in growing squares around a center, `step` apart.
fn ring_search(
    [x, z]: [i32; 2],
    step: i32,
    rings: i32,
    is_good: impl Fn(i32, i32) -> bool,
) -> Option<[i32; 2]> {
    (0..rings)
        .flat_map(|radius| (-radius..=radius).map(move |i| (radius, i)))
        .flat_map(|(radius, i)| [(i, -radius), (i, radius), (-radius, i), (radius, i)])
        .map(|(dx, dz)| [x + dx * step, z + dz * step])
        .find(|[x, z]| is_good(*x, *z))
}

/// The cave field at every voxel of a brick, in the order of `voxel_index`.
type CaveField = [f32; BRICK_SIZE.pow(3)];

/// Blends between 3³ samples that are four voxels apart.
fn interpolate(samples: &[f32; 27]) -> CaveField {
    const STEP: [f32; 8] = [0.0, 0.25, 0.5, 0.75, 0.0, 0.25, 0.5, 0.75];
    let mut field = [0.0; _];
    for (z, plane) in field.as_chunks_mut::<64>().0.iter_mut().enumerate() {
        let z0 = z / 4 * 9;
        let layer: [f32; 9] = std::array::from_fn(|i| {
            samples[z0 + i] + (samples[z0 + 9 + i] - samples[z0 + i]) * STEP[z]
        });
        for (y, row) in plane.as_chunks_mut::<8>().0.iter_mut().enumerate() {
            let y0 = y / 4 * 3;
            let line: [f32; 3] = std::array::from_fn(|i| {
                layer[y0 + i] + (layer[y0 + 3 + i] - layer[y0 + i]) * STEP[y]
            });
            for (x, value) in row.iter_mut().enumerate() {
                let x0 = x / 4;
                *value = line[x0] + (line[x0 + 1] - line[x0]) * STEP[x];
            }
        }
    }
    field
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_biome_can_be_found() {
        for seed in [1, 2] {
            let terrain = Terrain::with_seed(seed);
            for (i, biome) in terrain.biomes().iter().enumerate() {
                let spot = terrain.find_spot([0, 0], Some(i));
                let [x, z] = spot.unwrap_or_else(|| panic!("no {} in world {seed}", biome.name));
                assert_eq!(terrain.biome_at(x, z).name, biome.name);
                assert!(terrain.height(x, z) > 0);
            }
        }
    }

    #[test]
    fn land_and_sea_are_balanced() {
        let terrain = Terrain::with_seed(1);
        let mut heights: Vec<i32> = (0..10_000)
            .map(|i| terrain.height((i % 100 - 50) * 1500, (i / 100 - 50) * 1500))
            .collect();
        heights.sort();
        let sea = heights.partition_point(|h| *h < 0) as f32 / heights.len() as f32;
        println!(
            "{:.0} % sea, median {}, highest {}",
            sea * 100.0,
            heights[5000],
            heights[9999]
        );
        assert!((0.15..0.5).contains(&sea));
        assert!((400..1600).contains(&heights[9999]));
    }

    #[test]
    fn moods_change_gradually() {
        let terrain = Terrain::with_seed(1);
        for i in 0..4000 {
            let [a, b] = [i, i + 1].map(|i| terrain.mood_at(i * 8, i * 5));
            assert!((a.haze - b.haze).abs() < 0.15, "{} to {}", a.haze, b.haze);
            assert!((a.sky[3] - b.sky[3]).abs() < 0.03);
        }
    }
}
