//! The shape of the land, and what it is made of.
//!
//! Several slow maps lie on top of each other, much like in Minecraft: how far inland a place is,
//! how worn down the land is, where ridges and valleys run, and the climate. Together they decide
//! the height of the ground and the biome.
//!
//! Positions are in world voxels, and the sea is at height 0. Sizes are written down in steps of
//! 5 cm, and `Scale` turns them into voxels. Every function can produce the world
//! at any level of detail, where a voxel is `1 << level` world voxels wide.

use crate::biome::{Biome, Climate, DEFAULT_BIOMES, parse_biomes};
use crate::noise::{fbm, hash, perlin};
use crate::trees::Tree;
use brick_core::Mood;
use brick_plants::{Footprints, Habitat, Look, Shape};
use brick_world::{
    BRICK_SIZE, RING_VOXELS, Scale, Voxel, Voxels, WATER_SIDE, Water, WaterTexel, materials::*,
    voxel_index,
};
use std::sync::OnceLock;

const SIZE: i32 = BRICK_SIZE as i32;
/// Water fills everything below this that is open to the sky.
const SEA_LEVEL: i32 = 0;
/// Caves reach down to this height, and are filled with lava up to another.
const CAVE_BOTTOM: i32 = -320;
const LAVA_LEVEL: i32 = -256;
/// Water belongs to the sea where the map of how far inland a place is has less than this.
const COAST: f32 = -0.12;
/// Rivers run where the map of ridges is closer to zero than this.
const RIVER_WIDTH: f32 = 0.045;
/// The open sea: its color, and how far one can see in it, in meters.
const SEA_COLOR: [f32; 3] = [0.008, 0.075, 0.165];
const SEA_CLARITY: f32 = 2.0;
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
/// Trees are there where voxels are no wider than this, in meters. Further away the ground is
/// speckled in their color instead.
const TREE_VOXELS: f32 = 3.2;
/// Share of the ground that looks like forest from a distance where trees stand as close as
/// possible. More than they cover when seen from above, because they hide the ground behind them.
const TREE_COVER: f32 = 0.6;
/// The same for caves. Further away nobody can look into them.
const CAVE_VOXELS: f32 = 0.4;
/// The same for plants. Further away they are smaller than a pixel.
const PLANT_VOXELS: f32 = 0.16;
/// Water lilies grow where it is at most this deep.
const LILY_DEPTH: i32 = 14;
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
    pub plants: f32,
    pub biome_size: f32,
    pub scale: Scale,
}

impl Default for WorldSettings {
    fn default() -> Self {
        Self {
            seed: 1,
            mountains: 1.0,
            hills: 1.0,
            caves: 1.0,
            trees: 1.0,
            plants: 1.0,
            biome_size: 1.0,
            scale: Scale::default(),
        }
    }
}

pub struct Terrain {
    seed: u32,
    settings: WorldSettings,
    biomes: Vec<Biome>,
    scale: Scale,
    sizes: Sizes,
    footprints: Footprints,
}

/// Some of the sizes above, in voxels.
struct Sizes {
    cave_bottom: i32,
    lava_level: i32,
    cave_cover: i32,
    tree_spacing: i32,
    tree_radius: i32,
    tree_levels: usize,
    cave_levels: usize,
    plant_levels: usize,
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

    /// Climate on the ground at some height, in steps of 5 cm. It gets colder higher up.
    fn climate(&self, height: f32) -> Climate {
        Climate {
            temperature: self.temperature - (height - 220.0).max(0.0) / 620.0,
            moisture: self.moisture,
            magic: self.magic,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WaterKind {
    Sea,
    River,
    Lake,
}

/// What there is at a place, roughly. For those who want to know about it without building it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Site {
    /// Of the ground, in voxels.
    pub height: i32,
    pub water: Option<WaterKind>,
    /// By its number in the list of biomes.
    pub biome: usize,
    /// Share of possible places that have a tree, from 0 to 1.
    pub trees: f32,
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
    plants: Vec<Plant>,
}

struct Plant {
    /// The square of land that it belongs to. See `brick-plants`.
    square: [i32; 2],
    look: Look,
    base: i32,
    shape: usize,
    /// What it grows on, which decides on its color.
    ground: Voxel,
}

#[derive(Clone, Copy)]
struct Ground {
    height: i32,
    biome: u8,
    steep: bool,
    snowy: bool,
    entrance: bool,
}

/// The ground of a column of bricks.
type ColumnGround = [Ground; BRICK_SIZE * BRICK_SIZE];

/// The ground around a ring, shared by all threads that build it. Plants need to know the ground of
/// neighboring columns, too.
pub struct Grounds {
    level: usize,
    first: [i32; 2],
    side: i32,
    columns: Vec<OnceLock<ColumnGround>>,
    /// Voxels between points where the slow maps are worked out, and those points.
    slow_step: i32,
    slow_side: i32,
    slows: Vec<OnceLock<Slow>>,
    /// One for every square that can have a tree.
    first_tree: [i32; 2],
    tree_side: i32,
    trees: Vec<OnceLock<Option<Tree>>>,
}

impl Grounds {
    /// Further than any plant reaches.
    const MARGIN: i32 = 2;

    /// For `side`² columns, of which the first is at `first`.
    pub fn new(terrain: &Terrain, level: usize, first: [i32; 2], side: i32) -> Self {
        let side = side + 2 * Self::MARGIN;
        // Up to 10 m apart nearby. Far away, nobody sees the difference.
        let voxel = terrain.scale.meters() * (1 << level) as f32;
        let slow_step = match 10.0 / voxel {
            8.0.. => 8,
            4.0.. => 4,
            _ => 2,
        };
        let slow_side = side * SIZE / slow_step + 1;
        // Trees reach into neighboring squares, and plants look a little further.
        let spacing = terrain.sizes.tree_spacing;
        let first_tree = first.map(|c| ((c * SIZE) << level).div_euclid(spacing) - 3);
        let tree_side = if level < terrain.sizes.tree_levels {
            ((side * SIZE) << level) / spacing + 7
        } else {
            0
        };
        Self {
            level,
            first: first.map(|c| c - Self::MARGIN),
            side,
            columns: (0..side * side).map(|_| OnceLock::new()).collect(),
            slow_step,
            slow_side,
            first_tree,
            tree_side,
            trees: (0..tree_side * tree_side)
                .map(|_| OnceLock::new())
                .collect(),
            slows: (0..slow_side * slow_side)
                .map(|_| OnceLock::new())
                .collect(),
        }
    }

    fn column(&self, terrain: &Terrain, [x, z]: [i32; 2]) -> &ColumnGround {
        let index = x - self.first[0] + (z - self.first[1]) * self.side;
        self.columns[index as usize].get_or_init(|| terrain.column_ground(self, x, z))
    }

    fn tree(&self, terrain: &Terrain, x: i32, z: i32) -> Option<Tree> {
        let index = x - self.first_tree[0] + (z - self.first_tree[1]) * self.tree_side;
        *self.trees[index as usize].get_or_init(|| terrain.tree(x, z))
    }

    /// The slow maps at one of the points that are worked out.
    fn slow(&self, terrain: &Terrain, [x, z]: [i32; 2]) -> &Slow {
        let from = self.first.map(|c| c * SIZE / self.slow_step);
        let index = x - from[0] + (z - from[1]) * self.slow_side;
        self.slows[index as usize].get_or_init(|| {
            let voxel = 1 << self.level;
            let [x, z] = [x, z].map(|c| c * self.slow_step * voxel + voxel / 2);
            terrain.slow(x, z)
        })
    }

    /// The ground at a place, in world voxels.
    fn at(&self, terrain: &Terrain, x: i32, z: i32) -> Ground {
        let [x, z] = [x >> self.level, z >> self.level];
        let column = self.column(terrain, [x, z].map(|c| c.div_euclid(SIZE)));
        column[(x.rem_euclid(SIZE) + z.rem_euclid(SIZE) * SIZE) as usize]
    }
}

/// What is in a brick.
pub enum Filling {
    /// The same everywhere.
    Uniform(Voxel),
    Mixed(Box<Voxels>),
}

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
        let scale = settings.scale;
        Self {
            seed: settings.seed,
            settings,
            biomes,
            scale,
            sizes: Sizes {
                cave_bottom: scale.size(CAVE_BOTTOM),
                lava_level: scale.size(LAVA_LEVEL),
                cave_cover: scale.size(CAVE_COVER),
                tree_spacing: scale.size(TREE_SPACING),
                tree_radius: scale.size(Tree::MAX_RADIUS),
                tree_levels: scale.levels(TREE_VOXELS),
                cave_levels: scale.levels(CAVE_VOXELS),
                plant_levels: scale.levels(PLANT_VOXELS),
            },
            footprints: Footprints::new(scale),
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
        let [x, z] = [x, z].map(|c| f64::from(c) / f64::from(self.scale.fine()));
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
        let [x, z, detail] =
            [f64::from(x), f64::from(z), detail].map(|c| c / f64::from(self.scale.fine()));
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
        let bed = smoothstep(RIVER_WIDTH, 0.012, distance) * lowland;
        if height > -14.0 {
            height += (-14.0 - height) * bed;
        }
        height * self.scale.fine()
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
        &self.biomes[self.pick_biome(&self.climate_at(x, z), 0.0) as usize]
    }

    /// Temperature, moisture and magic at a place, after height has cooled it.
    pub fn climate_at(&self, x: i32, z: i32) -> Climate {
        let slow = self.slow(x, z);
        let height = self.surface(&slow, x, z, 0.0);
        slow.climate(height / self.scale.fine())
    }

    /// What there is at a place, leaving out features of the ground smaller than `detail`, in voxels.
    pub fn site(&self, x: i32, z: i32, detail: f64) -> Site {
        let slow = self.slow(x, z);
        let height = self.surface(&slow, x, z, detail);
        let biome = self.pick_biome(&slow.climate(height / self.scale.fine()), 0.0) as usize;
        let water = (height < SEA_LEVEL as f32).then_some(if slow.inland < COAST {
            WaterKind::Sea
        } else if slow.ridge.abs() < RIVER_WIDTH {
            WaterKind::River
        } else {
            WaterKind::Lake
        });
        let trees = match water {
            None => self.tree_density(&self.biomes[biome], x, z).clamp(0.0, 1.0),
            Some(_) => 0.0,
        };
        Site {
            height: height.floor() as i32,
            water,
            biome,
            trees,
        }
    }

    /// Share of possible places that have a tree.
    fn tree_density(&self, biome: &Biome, x: i32, z: i32) -> f32 {
        // Trees form groups with clearings between them.
        let groups = perlin(
            self.seed ^ 0x6209,
            f64::from(x) / (700.0 * f64::from(self.scale.fine())),
            0.5,
            f64::from(z) / (700.0 * f64::from(self.scale.fine())),
        );
        biome.trees * self.settings.trees * (1.0 + groups * 1.2)
    }

    /// The mood at a place. Changes gradually, over a wider area than the ground does.
    pub fn mood_at(&self, x: i32, z: i32) -> Mood {
        // The average of the surroundings, so that it starts to change before the ground does. The
        // points lie on a spiral: a border never reaches many of them at once, so the mood does
        // not change in steps.
        const POINTS: usize = 32;
        let reach = 600.0 * self.scale.fine();
        (0..POINTS).fold(Mood::default(), |mood, i| {
            let distance = reach * ((i as f32 + 0.5) / POINTS as f32).sqrt();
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

    /// The map of the water in a ring whose lowest corner is at `origin`.
    pub fn water_map(&self, level: usize, origin: [i32; 3]) -> Vec<WaterTexel> {
        let step = (RING_VOXELS << level) / (WATER_SIDE as i32 - 1);
        (0..WATER_SIDE * WATER_SIDE)
            .map(|i| {
                let [x, z] = [i % WATER_SIDE, i / WATER_SIDE].map(|c| c as i32 * step);
                self.water(origin[0] + x, origin[2] + z, f64::from(step))
                    .into()
            })
            .collect()
    }

    /// The water at a place, leaving out features of the ground smaller than `detail`.
    fn water(&self, x: i32, z: i32, detail: f64) -> Water {
        let slow = self.slow(x, z);
        let height = self.surface(&slow, x, z, detail);
        let climate = slow.climate(0.0);
        let mut water = Water::default();
        let mut total = 0.0;
        for biome in &self.biomes {
            // Water mixes, so that its color changes over a longer distance than the ground.
            let weight = (-climate.distance(&biome.climate) * 12.0).exp() + 1e-9;
            for (sum, color) in water.color.iter_mut().zip(biome.water) {
                *sum += color * weight;
            }
            water.clarity += biome.clarity * weight;
            water.glow += biome.water_glow * weight;
            total += weight;
        }
        // Far out, the sea looks the same everywhere, with only a touch of the closest land.
        let open = smoothstep(-0.12, -0.34, slow.inland);
        let sea = |own: f32, sea: f32| own + (sea - own) * open * 0.85;
        Water {
            color: std::array::from_fn(|i| sea(water.color[i] / total, SEA_COLOR[i])),
            clarity: sea(water.clarity / total, SEA_CLARITY),
            depth: -height * self.scale.meters(),
            open,
            glow: water.glow / total,
        }
    }

    /// Looks for a dry and flat spot without trees, closest to a place first. With a biome, the
    /// spot is well inside of it.
    pub fn find_spot(&self, from: [i32; 2], biome: Option<usize>) -> Option<[i32; 2]> {
        // Biomes can be far away. Search for their climate in large steps first.
        let start = match biome {
            // Out of the sea, if need be.
            None => ring_search(from, self.scale.size(500), 130, |x, z| {
                let slow = self.slow(x, z);
                slow.inland > -0.08 && slow.relief < 420.0
            })?,
            Some(biome) => ring_search(from, self.scale.size(700), 130, |x, z| {
                let slow = self.slow(x, z);
                let around = [(0, 0), (500, 0), (-500, 0), (0, 500), (0, -500)]
                    .map(|(dx, dz)| (self.scale.size(dx), self.scale.size(dz)));
                slow.inland > 0.0
                    && slow.relief < 420.0
                    && around.iter().all(|(dx, dz)| {
                        let climate = self.slow(x + dx, z + dz).climate(60.0);
                        self.pick_biome(&climate, 0.0) as usize == biome
                    })
            })?,
        };
        ring_search(start, self.scale.size(24), 120, |x, z| {
            self.is_good_spot(x, z)
        })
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
        let gap = self.scale.size(10);
        let distance = self.sizes.tree_radius + gap;
        let cells = |at: i32| {
            (at - distance).div_euclid(self.sizes.tree_spacing)
                ..=(at + distance).div_euclid(self.sizes.tree_spacing)
        };
        cells(z)
            .flat_map(|cell_z| cells(x).map(move |cell_x| (cell_x, cell_z)))
            .filter_map(|(cell_x, cell_z)| self.tree(cell_x, cell_z))
            .any(|tree| (tree.x - x).pow(2) + (tree.z - z).pow(2) < (tree.radius + gap).pow(2))
    }

    /// `brick_x` and `brick_z` count bricks of this level.
    fn column_ground(&self, grounds: &Grounds, brick_x: i32, brick_z: i32) -> ColumnGround {
        const EDGE: usize = BRICK_SIZE + 1;
        let level = grounds.level;
        let voxel = 1 << level;
        let width = SIZE * voxel;
        let (x, z) = (brick_x * width, brick_z * width);
        let middle = voxel / 2;

        // The slow maps are nearly straight over short distances, so a few points are enough.
        let step = grounds.slow_step;
        let (first_x, first_z) = (brick_x * SIZE / step, brick_z * SIZE / step);
        let points = SIZE / step + 1;
        let mut slows = [Slow::default(); EDGE * EDGE];
        for dz in 0..points {
            for dx in 0..points {
                slows[(dx + dz * points) as usize] =
                    *grounds.slow(self, [first_x + dx, first_z + dz]);
            }
        }
        let slow_at = |dx: i32, dz: i32| {
            let cell = |d: i32| (d / step).min(points - 2);
            let (cell_x, cell_z) = (cell(dx), cell(dz));
            let [tx, tz] = [dx - cell_x * step, dz - cell_z * step].map(|d| d as f32 / step as f32);
            let corner = |dx, dz| &slows[(cell_x + dx + (cell_z + dz) * points) as usize];
            let near = Slow::mix(corner(0, 0), corner(1, 0), tx);
            Slow::mix(&near, &Slow::mix(corner(0, 1), corner(1, 1), tx), tz)
        };

        // Sample in the middle of voxels, with one more row to measure slopes.
        let samples: [(Slow, f32); EDGE * EDGE] = std::array::from_fn(|i| {
            let (dx, dz) = ((i % EDGE) as i32, (i / EDGE) as i32);
            let slow = slow_at(dx, dz);
            let (x, z) = (x + dx * voxel + middle, z + dz * voxel + middle);
            let height = self.surface(&slow, x, z, f64::from(voxel) * 2.0);
            (slow, height)
        });
        std::array::from_fn(|i| {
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
            self.ground(level, [x, z], &slow, height, slope)
        })
    }

    /// Whether a brick and all above it are empty.
    pub fn is_above(&self, column: &Column, brick_y: i32) -> bool {
        (brick_y * SIZE) << column.level >= column.top
    }

    /// Prepares a column of bricks. `brick_x` and `brick_z` count bricks of the level of `grounds`.
    pub fn column(&self, grounds: &Grounds, brick_x: i32, brick_z: i32) -> Column {
        let level = grounds.level;
        let voxel = 1 << level;
        let width = SIZE * voxel;
        let (x, z) = (brick_x * width, brick_z * width);
        let ground = *grounds.column(self, [brick_x, brick_z]);
        let bottom = ground.iter().map(|g| g.height).min().unwrap_or(0);
        let highest = ground.iter().map(|g| g.height).max().unwrap_or(0);

        let mut trees = Vec::new();
        if level < self.sizes.tree_levels {
            let cell = |at: i32| at.div_euclid(self.sizes.tree_spacing);
            // Plants look for trees a little further out.
            let reach = self.sizes.tree_radius + 2 * brick_plants::spacing(self.scale);
            for cell_z in
                cell(z - self.sizes.tree_spacing)..=cell(z + width + self.sizes.tree_spacing)
            {
                for cell_x in
                    cell(x - self.sizes.tree_spacing)..=cell(x + width + self.sizes.tree_spacing)
                {
                    let near = |tree: &Tree| {
                        (x - reach..=x + width + reach).contains(&tree.x)
                            && (z - reach..=z + width + reach).contains(&tree.z)
                    };
                    let tree = grounds.tree(self, cell_x, cell_z);
                    trees.extend(tree.filter(near));
                }
            }
        }
        let plants = if level < self.sizes.plant_levels {
            self.plants(grounds, [x, z], &trees)
        } else {
            Vec::new()
        };
        let grown = plants.iter().map(|plant| {
            let footprint = self.footprints.get(plant.shape, &plant.look);
            plant.base + footprint.layers.len() as i32
        });
        let ground_top = grown.fold((highest + 1).max(SEA_LEVEL), i32::max);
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
            plants,
        }
    }

    fn ground(
        &self,
        level: usize,
        [x, z]: [i32; 2],
        slow: &Slow,
        height: f32,
        slope: f32,
    ) -> Ground {
        let speckle = (hash(self.seed ^ 0x5EED, x >> level, 0, z >> level) & 0xFF) as f32;
        let blobs = perlin(
            self.seed ^ 0xB10B,
            f64::from(x) / (110.0 * f64::from(self.scale.fine())),
            0.5,
            f64::from(z) / (110.0 * f64::from(self.scale.fine())),
        );
        let ragged = (speckle / 255.0 - 0.5) * 0.5 + blobs;
        let climate = slow.climate(height / self.scale.fine());
        Ground {
            height: height.floor() as i32,
            biome: self.pick_biome(&climate, ragged),
            steep: slope > STEEP + ragged * 0.25,
            snowy: climate.temperature + ragged * 0.06 < -0.78,
            entrance: slow.entrance > 0.0,
        }
    }

    fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        let h = hash(self.seed ^ 0x7EEE, cell_x, 0, cell_z);
        let jitter = |bits: u32| (bits & 0xFF) as i32 * (self.sizes.tree_spacing - 8) / 256;
        let x = cell_x * self.sizes.tree_spacing + jitter(h);
        let z = cell_z * self.sizes.tree_spacing + jitter(h >> 8);
        let slow = self.slow(x, z);
        let climate = slow.climate(0.0);
        let biome = &self.biomes[self.pick_biome(&climate, 0.0) as usize];
        if (h >> 16) as f32 / 65536.0 >= self.tree_density(biome, x, z) {
            return None;
        }
        let height = |x, z| self.surface(&slow, x, z, 0.0).floor() as i32;
        let base = height(x, z);
        let step = self.scale.size(8);
        let grows = base > SEA_LEVEL + 5
            && slow.climate(base as f32 / self.scale.fine()).temperature > -1.25
            && (height(x + step, z) - base).abs() <= step
            && (height(x, z + step) - base).abs() <= step
            && !self.carved(x, base - 4, z, base);
        let h = hash(self.seed ^ 0x71EE, cell_x, 1, cell_z);
        grows.then(|| Tree::new(biome, [x, base, z], h, self.seed, self.scale))
    }

    /// Distance from the center line of the nearest tunnel, in noise units. Tunnels run where two
    /// independent noise fields are both close to zero.
    fn cave_field(&self, x: i32, y: i32, z: i32) -> f32 {
        if y < self.sizes.cave_bottom || self.settings.caves <= 0.0 {
            return 1.0;
        }
        let [x, y, z] = [
            f64::from(x) / (250.0 * f64::from(self.scale.fine())),
            f64::from(y) / (150.0 * f64::from(self.scale.fine())),
            f64::from(z) / (250.0 * f64::from(self.scale.fine())),
        ];
        let a = perlin(self.seed ^ 0xCA5E, x, y, z);
        let b = perlin(self.seed ^ 0x0CA5, x, y, z);
        (a * a + b * b) / self.settings.caves
    }

    /// Whether a cave opens to the surface here.
    fn carved(&self, x: i32, y: i32, z: i32, height: i32) -> bool {
        let covered = self.slow(x, z).entrance <= 0.0 && height - y < self.sizes.cave_cover;
        !covered && self.cave_field(x, y, z) < CAVE_RADIUS
    }

    /// The voxels of one brick. `brick_y` counts bricks of the
    /// column's level.
    pub fn brick(&self, grounds: &Grounds, column: &Column, brick_y: i32) -> Filling {
        let voxel = 1 << column.level;
        let low = brick_y * SIZE * voxel;
        if low >= column.top {
            return Filling::Uniform(AIR);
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
            return Filling::Uniform(AIR);
        }
        let trees: &[Tree] = if has_trees { &column.trees } else { &[] };

        // Soil ends and caves start above this.
        let deep = high < column.bottom - self.sizes.cave_cover;
        let cave_top = column.top.min(column.ground_top);
        let has_caves = column.level < self.sizes.cave_levels
            && high > self.sizes.cave_bottom
            && low
                < cave_top
                    - if column.has_entrance {
                        0
                    } else {
                        self.sizes.cave_cover
                    };
        let cave = has_caves.then(|| self.sample_cave(column, low));
        let cave = cave.filter(|c| c.iter().any(|v| *v < CAVE_RADIUS * CRYSTAL_REACH));
        let Some(cave) = cave else {
            return if deep {
                Filling::Uniform(STONE)
            } else {
                Filling::Mixed(Box::new(self.fill(grounds, column, low, trees, &[1.0; _])))
            };
        };
        let cave = interpolate(&cave);
        Filling::Mixed(Box::new(if deep {
            self.fill_deep(column, low, &cave)
        } else {
            self.fill(grounds, column, low, trees, &cave)
        }))
    }

    /// Fills a brick that lies entirely in rock. Most bricks do, so this takes shortcuts.
    fn fill_deep(&self, column: &Column, low: i32, cave: &CaveField) -> Voxels {
        let voxel = 1 << column.level;
        // One material per layer, as lava only fills caves up to its level.
        let hollow: [u16; BRICK_SIZE] = std::array::from_fn(|y| {
            let middle = low + y as i32 * voxel + voxel / 2;
            if middle < self.sizes.lava_level {
                LAVA
            } else {
                AIR
            }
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
        let [x, y, z] = at.map(|c| f64::from(c) / (22.0 * f64::from(self.scale.fine())));
        perlin(self.seed ^ 0xC275, x, y, z)
    }

    fn fill(
        &self,
        grounds: &Grounds,
        column: &Column,
        low: i32,
        trees: &[Tree],
        cave: &CaveField,
    ) -> Voxels {
        let voxel = 1 << column.level;
        let mut voxels: Voxels = [AIR; _];
        for z in 0..BRICK_SIZE {
            for y in 0..BRICK_SIZE {
                let world_y = low + y as i32 * voxel + voxel / 2;
                for x in 0..BRICK_SIZE {
                    let ground = column.ground[x + z * BRICK_SIZE];
                    let at = [
                        column.x + x as i32 * voxel + voxel / 2,
                        world_y,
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
        self.add_plants(grounds, column, low, cave, &mut voxels);
        voxels
    }

    fn voxel(&self, level: usize, [x, y, z]: [i32; 3], ground: Ground, cave: f32) -> u16 {
        let depth = ground.height - y;
        let biome = &self.biomes[ground.biome as usize];
        if depth <= 0 {
            return above_ground(level, y, ground);
        }
        // Keep the beds of lakes closed, and the ground without entrances.
        let covered = !ground.entrance || ground.height <= SEA_LEVEL + self.scale.size(6);
        if cave < CAVE_RADIUS && !(covered && depth < self.sizes.cave_cover) {
            return if y < self.sizes.lava_level { LAVA } else { AIR };
        }
        let is_wall = cave < CAVE_RADIUS * CRYSTAL_REACH && depth > self.sizes.cave_cover;
        if is_wall && self.crystal_noise([x, y, z]) > CRYSTAL_NOISE {
            return CRYSTAL;
        }
        // The topmost voxel shows what is on the surface, however far down its middle is. So does
        // the one below, or coarse steps in the ground would have walls of bare rock.
        let on_top = level > 0 && depth <= 2 << level;
        match depth {
            // The bed itself stays visible through the water.
            _ if on_top && ground.height < SEA_LEVEL && y + (1 << level) >= SEA_LEVEL => {
                if ground.snowy { ICE } else { WATER }
            }
            _ if ground.steep => biome.rock,
            _ if ground.snowy && (on_top || depth <= self.scale.size(4)) => SNOW,
            _ if ground.height <= SEA_LEVEL + self.scale.size(3)
                && (on_top || depth <= self.scale.size(12)) =>
            {
                biome.shore
            }
            _ if on_top && level >= self.sizes.tree_levels => {
                self.distant_ground(level, x, z, biome)
            }
            _ if on_top || depth <= self.scale.size(3) => biome.ground,
            _ if depth <= self.scale.size(18) => biome.soil,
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

    /// Looks for plants that reach into the column of bricks with this corner.
    fn plants(&self, grounds: &Grounds, [x, z]: [i32; 2], trees: &[Tree]) -> Vec<Plant> {
        let spacing = brick_plants::spacing(self.scale);
        let width = SIZE << grounds.level;
        let squares =
            |from: i32| from.div_euclid(spacing) - 1..=(from + width - 1).div_euclid(spacing);
        let squares = squares(z).flat_map(|z| squares(x).map(move |x| [x, z]));
        let mut plants: Vec<Plant> = squares
            .filter_map(|square| self.plant(grounds, square, trees))
            .collect();
        // Where plants meet, the smallest one wins. It would be hidden otherwise.
        plants.sort_by_key(|plant| {
            let footprint = self.footprints.get(plant.shape, &plant.look);
            (footprint.count, plant.square)
        });
        plants
    }

    /// The plant in one square of the land, if there is one.
    fn plant(&self, grounds: &Grounds, square: [i32; 2], trees: &[Tree]) -> Option<Plant> {
        if !self.scale.has_plants() {
            return None;
        }
        let h = hash(self.seed ^ 0xF10E, square[0], 0, square[1]);
        let spacing = brick_plants::spacing(self.scale);
        let look = brick_plants::look(self.scale, square);
        let corner = square.map(|c| c * spacing);
        let [x, z] = [0, 1].map(|a| corner[a] + look.foot(self.scale)[a]);
        let ground = grounds.at(self, x, z);

        let depth = SEA_LEVEL - ground.height;
        if ground.steep || depth > self.scale.size(LILY_DEPTH) {
            return None;
        }
        let habitat = match depth {
            2.. => Habitat::Water,
            -2..2 => Habitat::Shore,
            _ => Habitat::Land,
        };
        let biome = &self.biomes[ground.biome as usize];
        // Only plants that belong there poke through snow.
        if ground.snowy && (biome.ground != SNOW || habitat == Habitat::Water) {
            return None;
        }
        let shape = self.plant_shape(biome, habitat, [x, z], h)?;

        // The first voxel above the ground. See `voxel`.
        let level = grounds.level;
        let base = surface_of(level, ground);
        let footprint = self.footprints.get(shape, &look);
        let start = look.start(self.scale);
        for (dz, row) in footprint.roots.iter().enumerate() {
            for dx in (0..16).filter(|dx| row >> dx & 1 != 0) {
                let at = [corner[0] + start[0] + dx, corner[1] + start[1] + dz as i32];
                let step = surface_of(level, grounds.at(self, at[0], at[1])) - base;
                // Roots reach one voxel down over an edge, but nothing hangs in the air.
                let reach = if habitat == Habitat::Water {
                    0
                } else {
                    1 << level
                };
                if step.abs() > reach {
                    return None;
                }
            }
        }
        let middle = (1 << level) / 2;
        let in_tree = |tree: &Tree| tree.voxel(level, [x, base + middle, z]) != AIR;
        if trees.iter().any(in_tree) {
            return None;
        }
        Some(Plant {
            square,
            look,
            base,
            shape,
            ground: biome.ground,
        })
    }

    /// Draws lots for what grows at a place.
    fn plant_shape(&self, biome: &Biome, wanted: Habitat, at: [i32; 2], h: u32) -> Option<usize> {
        let mut left = (h >> 8) as f32 / (1 << 24) as f32;
        // Shares are meant for squares of 40 cm.
        let square = brick_plants::spacing(self.scale) as f32 * self.scale.meters() / 0.4;
        for (shape, share) in &biome.flora {
            let Shape {
                habitat, clusters, ..
            } = brick_plants::SHAPES[*shape];
            if wanted != habitat {
                continue;
            }
            let share = share * self.settings.plants * square * square;
            // Groups have this many times more than the average, and some places have none.
            const CROWDED: f32 = 2.4;
            if clusters && left >= share * CROWDED {
                left -= share;
                continue;
            }
            let crowd = if clusters {
                let [x, z] = at.map(|c| f64::from(c) / (190.0 * f64::from(self.scale.fine())));
                let groups = perlin(self.seed ^ (0xF1 + *shape as u32 * 977), x, 0.5, z);
                smoothstep(-0.3, 0.45, groups) * CROWDED
            } else {
                1.0
            };
            if left < share * crowd {
                return Some(*shape);
            }
            left -= share * crowd;
        }
        None
    }

    /// Puts plants into the empty voxels of a brick.
    fn add_plants(
        &self,
        grounds: &Grounds,
        column: &Column,
        low: i32,
        cave: &CaveField,
        voxels: &mut Voxels,
    ) {
        let level = column.level;
        let voxel = 1 << level;
        let spacing = brick_plants::spacing(self.scale);
        for plant in &column.plants {
            let footprint = self.footprints.get(plant.shape, &plant.look);
            let up = footprint.layers.len() as i32;
            if plant.base - voxel >= low + SIZE * voxel || plant.base + up <= low {
                continue;
            }
            let start = plant.look.start(self.scale);
            let [first_x, first_z] = [0, 1].map(|a| plant.square[a] * spacing + start[a]);
            let mut put = |row: usize, bits: u16, y: i32, section: i32| {
                let z = (first_z + row as i32 - column.z) >> level;
                let y = (y - low) >> level;
                if !(0..SIZE).contains(&z) || !(0..SIZE).contains(&y) {
                    return;
                }
                for dx in (0..16).filter(|dx| bits >> dx & 1 != 0) {
                    let x = (first_x + dx - column.x) >> level;
                    if !(0..SIZE).contains(&x) {
                        continue;
                    }
                    let index = voxel_index(x as usize, y as usize, z as usize);
                    // Shaders find the plant from the lowest corner of the voxel.
                    let beyond = [
                        (column.x + x * voxel).div_euclid(spacing) - plant.square[0],
                        (column.z + z * voxel).div_euclid(spacing) - plant.square[1],
                    ];
                    if voxels[index] == AIR
                        && cave[index] >= CAVE_RADIUS * 1.1
                        && beyond.iter().all(|b| (0..2).contains(b))
                    {
                        voxels[index] =
                            brick_plants::voxel(plant.shape, plant.ground, beyond, section);
                    }
                }
            };
            for (i, layer) in footprint.layers.iter().enumerate() {
                let section = i as i32 & -voxel;
                for (row, bits) in layer.iter().enumerate() {
                    put(row, *bits, plant.base + section, section);
                }
            }
            // Where the ground is a step lower, the lowest slice goes on down to it.
            for (row, bits) in footprint.roots.iter().enumerate() {
                let lower = (0..16).filter(|dx| {
                    let x = first_x + dx;
                    bits >> dx & 1 != 0
                        && surface_of(level, grounds.at(self, x, first_z + row as i32)) < plant.base
                });
                let bits = lower.fold(0, |bits, dx| bits | 1 << dx);
                put(row, bits, plant.base - voxel, 0);
            }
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

/// Height of the first voxel above the ground or water.
fn surface_of(level: usize, ground: Ground) -> i32 {
    let voxel = 1 << level;
    (ground.height.max(SEA_LEVEL) - voxel / 2 + voxel - 1).div_euclid(voxel) * voxel
}

/// Water or air, above ground of some height.
fn above_ground(level: usize, y: i32, ground: Ground) -> Voxel {
    let on_top = y + (1 << level) >= SEA_LEVEL;
    match y {
        SEA_LEVEL.. => AIR,
        _ if ground.snowy && on_top => ICE,
        _ => WATER,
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
            let [a, b] = [i, i + 1].map(|i| terrain.mood_at(i * 3, i * 2));
            assert!((a.haze - b.haze).abs() < 0.15, "{} to {}", a.haze, b.haze);
            assert!((a.sky[3] - b.sky[3]).abs() < 0.03);
        }
    }
}
