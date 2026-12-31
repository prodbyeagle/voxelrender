//! What the land is made of: ground, biomes, caves, trees and plants. Its shape comes from
//! `land`.
//!
//! Positions are in world voxels, and the sea is at height 0. Sizes are written down in steps of
//! 5 cm, and `Scale` turns them into voxels. Every function can produce the world
//! at any level of detail, where a voxel is `1 << level` world voxels wide.

use crate::biome::{
    Biome, Climate, MOISTURE_WEIGHT, MOST_GIANT_REACH, MOST_REACH, MOST_SHRUB_REACH, WEIRD_STEPS,
    included,
};
use crate::land::{COOLS_FROM, FROST, Land, Landform, Slow};
use crate::landmarks::{Landmark, LandmarkKind, layer};
use crate::noise::{STEEPEST, gradient, perlin};
use crate::stage::Stage;
use crate::trees::Tree;
use brick_core::math::{hash, smoothstep};
use brick_core::{Config, Mood};
use brick_plants::{Footprints, Habitat, Look, Shape};
use brick_trees::{Kind, Library, Rustle};
use brick_world::{
    BRICK_SIZE, MIX_STEPS, RING_VOXELS, Scale, Voxel, Voxels, WATER_SIDE, Water, WaterTexel,
    materials::*, mix, unmix, voxel_index,
};
use std::cell::OnceCell;
use std::sync::{Arc, OnceLock};

const SIZE: i32 = BRICK_SIZE as i32;
/// Water fills everything below this that is open to the sky.
const SEA_LEVEL: i32 = 0;
/// Caves reach down to this height, and are filled with lava up to another.
const CAVE_BOTTOM: i32 = -320;
const LAVA_LEVEL: i32 = -256;
/// How far one can see in the open sea, in meters.
const SEA_CLARITY: f32 = 2.0;
/// Caves stay this far below the ground, except where there are entrances.
const CAVE_COVER: i32 = 30;
/// Caves reach no deeper than this below the ground. Mountains would otherwise be full of them,
/// which takes room and time to draw, as every wall of a cave is drawn.
const CAVE_DEPTH: i32 = 480;
/// Cave walls are where the cave field crosses this value.
const CAVE_RADIUS: f32 = 0.022;
/// Crystals grow in rock where the field is below this multiple of the radius...
const CRYSTAL_REACH: f32 = 1.35;
/// ...and another noise is above this, for the normal amount of crystals.
const CRYSTAL_NOISE: f32 = 0.52;
/// Clusters of crystals are about this wide.
const CRYSTAL_SIZE: f64 = 22.0;
/// Trees stand on a jittered grid with cells this wide. No tree reaches past a neighboring cell.
const TREE_SPACING: i32 = 96;
/// Trunks of different squares are at least this far apart.
const TREE_GAP: i32 = 18;
/// Bushes and young trees have a finer grid. They keep away from trunks.
const SHRUB_SPACING: i32 = 40;
const SHRUB_GAP: i32 = 13;
/// They are there where voxels are no wider than this, in meters.
const SHRUB_VOXELS: f32 = 0.32;
/// Trees that need water stand this many times closer to each other than others.
const SHORE_CROWD: f32 = 3.0;
/// Trees of a kind stand in groups about this wide, and so do trees of an age.
const KIND_GROUPS: f64 = 620.0;
const AGE_GROUPS: f64 = 800.0;
/// Landmarks stand on a grid with cells this wide.
const LANDMARK_SPACING: i32 = 280;
/// Trees are there where voxels are no wider than this, in meters. Further away the ground is
/// speckled in their color instead.
const TREE_VOXELS: f32 = 3.2;
/// Share of the ground that looks like forest from a distance where trees stand as close as
/// possible. More than they cover when seen from above, because they hide the ground behind them.
const TREE_COVER: f32 = 0.6;
/// The same in the first ring without trees, where voxels are about as high as a tree and one on top
/// of the ground stands for its crown. Their sides and shadows cover ground, too.
const CROWN_COVER: f32 = 0.42;
/// Caves are there where voxels are no wider than this, in meters. Further away nobody can look
/// into them.
const CAVE_VOXELS: f32 = 0.4;
/// The same for plants. Further away they are smaller than a pixel.
const PLANT_VOXELS: f32 = 0.16;
/// Water lilies grow where it is at most this deep.
const LILY_DEPTH: i32 = 14;
/// Where two biomes meet, they blend over this much of the climate distance (see `pick_biome`). The
/// more biomes there are, the closer they lie together, and the less of each is left without
/// others in it. With this, that is about a quarter of its land.
const BLEND: f32 = 0.04;
/// Magic lands blend with others where magic is this close to half. It rises quickly, within tens of
/// meters, so nearly all of the way up is needed for that.
const MAGIC_BLEND: f32 = 0.48;
/// Biomes that are chosen apart from others: the usual ones, those with magic, and those of each step of
/// weirdness.
const GROUPS: usize = 2 + WEIRD_STEPS;
/// Lands of two steps of weirdness blend this close to the middle between them.
const WEIRD_BLEND: f32 = 0.018;
/// The same for the light, the air and the water.
const WEIRD_MOOD: f32 = 0.05;
/// The shape of the land goes over from one to the other in a much wider band, or there would be walls.
const WEIRD_SLOPE: f32 = 0.11;
/// Snow gets thinner over this much temperature to either side of [`FROST`].
const THAW: f32 = 0.035;
/// How much the temperature varies from place to place for that. Climate changes slowly, so more
/// would break the edge of ice up into floes over a hundred meters.
const FROST_NOISE: f32 = 0.003;

/// What can be changed about a world without touching code. Factors are 1 for normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WorldSettings {
    pub seed: u32,
    pub shape: Landform,
    pub caves: f32,
    /// Width of tunnels and caves.
    pub cave_size: f32,
    pub crystals: f32,
    pub trees: f32,
    /// Whether there is water. Without it, seas and lakes are bare ground under air.
    pub water: bool,
    /// How many landmarks there are, like arches and giant trees.
    pub landmarks: f32,
    pub plants: f32,
    pub biome_size: f32,
    pub scale: Scale,
    /// Whether this is the testing ground, see `stage`, and not a world.
    pub stage: bool,
}

/// The part of the settings that decides what the world is like.
impl From<&Config> for WorldSettings {
    fn from(config: &Config) -> Self {
        let stage = config.stage > 0.0;
        let grows = |share: f32| if stage { 0.0 } else { share };
        Self {
            seed: config.seed as u32,
            shape: Landform::from(config),
            caves: grows(config.caves),
            cave_size: config.cave_size,
            crystals: config.crystals,
            trees: grows(config.trees),
            water: config.water_world > 0.0,
            landmarks: grows(config.landmarks),
            plants: grows(config.plants),
            biome_size: config.biome_size,
            scale: Scale::from_centimeters(config.voxel_size),
            stage,
        }
    }
}

impl Default for WorldSettings {
    fn default() -> Self {
        Self::from(&Config::default())
    }
}

pub struct Terrain {
    seed: u32,
    settings: WorldSettings,
    biomes: Vec<Biome>,
    /// Of all biomes, a list for each group that is chosen apart, see [`group_of`].
    zones: [Vec<Zone>; GROUPS],
    scale: Scale,
    stage: Option<Stage>,
    sizes: Sizes,
    footprints: Footprints,
    library: Arc<Library>,
    /// The colors that forests of each biome have from far away. Common ones are in there more often.
    canopies: Vec<Vec<Voxel>>,
    /// The same as `canopies`, seen as single tree tops: air where no kind has leaves.
    crowns: Vec<Vec<Voxel>>,
    land: Land,
    /// Slopes steeper than this are bare rock, as height per width.
    steep: f32,
    /// Crystals grow where their noise is above this.
    crystal_noise: f32,
}

/// Some of the sizes above, in voxels.
struct Sizes {
    cave_bottom: i32,
    lava_level: i32,
    cave_cover: i32,
    cave_depth: i32,
    tree_spacing: i32,
    tree_radius: i32,
    tree_levels: usize,
    shrub_spacing: i32,
    shrub_radius: i32,
    shrub_levels: usize,
    landmark_spacing: i32,
    landmark_radius: i32,
    cave_levels: usize,
    plant_levels: usize,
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
    /// Bricks that reach above this are bared, once one of them asks.
    bared_below: OnceCell<i32>,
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
    landmarks: Vec<Landmark>,
    plants: Vec<Plant>,
    has_stage: bool,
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
pub(crate) struct Ground {
    pub height: i32,
    pub biome: u8,
    pub steep: bool,
    pub snowy: bool,
    entrance: bool,
    /// Sand on beds and beaches. Other shores are grass.
    pub sand: bool,
    /// What lies on top, unless it is steep: a mixture where biomes meet and where snow gets thin.
    pub top: Voxel,
    /// Two biomes whose rock there is where it is steep, and the share of the second one, up to 255.
    rocks: [u8; 2],
    rock_share: u8,
}

/// The climate that a biome wants. Apart from the rest of it, as every column of voxels looks at all
/// of them.
struct Zone {
    biome: u8,
    temperature: f32,
    moisture: f32,
}

/// The biomes that are possible in a climate, each with its share. All shares add up to 1.
struct Shares {
    biomes: [(u8, f32); Self::MOST],
    count: usize,
}

impl Shares {
    /// More never come together.
    const MOST: usize = 12;

    fn iter(&self) -> impl Iterator<Item = (u8, f32)> {
        self.biomes[..self.count].iter().copied()
    }

    /// How much of each there is in a mixture. Near a border that changes faster than the shares do,
    /// and it starts slowly, so that nobody sees where.
    fn weights(&self) -> impl Iterator<Item = (u8, f32)> {
        self.iter().map(|(biome, share)| (biome, share * share))
    }

    /// The biome that suits the climate best.
    fn best(&self) -> u8 {
        let mut best = self.biomes[0];
        for biome in self.iter() {
            if biome.1 > best.1 {
                best = biome;
            }
        }
        best.0
    }

    /// One of the biomes by its share, with `dither` from 0 to 1.
    fn pick(&self, dither: f32) -> u8 {
        let mut target = dither.clamp(0.0, 1.0);
        for (biome, share) in self.iter() {
            if target < share {
                return biome;
            }
            target -= share;
        }
        self.biomes[self.count - 1].0
    }
}

/// Of several things that each have a weight: what there is most of, another one, and how much of that
/// to mix in, from 0 to 1. Things that are the same add up.
///
/// Only two can be mixed. Where there are more, `dither` from 0 to 1 picks the other one, so that all
/// of them have their share on average.
fn mixture<T: Copy + PartialEq>(
    things: impl Iterator<Item = (T, f32)>,
    dither: f32,
) -> Option<(T, T, f32)> {
    let mut sums: [Option<(T, f32)>; Shares::MOST + 1] = [None; _];
    let mut total = 0.0;
    for (thing, weight) in things {
        let same = |sum: &&mut Option<(T, f32)>| sum.is_none_or(|(known, _)| known == thing);
        if let Some(sum) = sums.iter_mut().find(same) {
            *sum = Some((thing, sum.map_or(0.0, |(_, sum)| sum) + weight));
            total += weight;
        }
    }
    let sums = || sums.iter().flatten().copied();
    let (first, most) = sums().max_by(|a, b| a.1.total_cmp(&b.1))?;
    let mut second = first;
    let mut target = dither * (total - most);
    for (thing, weight) in sums().filter(|(thing, _)| *thing != first) {
        second = thing;
        target -= weight;
        if target < 0.0 {
            break;
        }
    }
    let is_pure = second == first;
    Some((
        first,
        second,
        if is_pure { 0.0 } else { 1.0 - most / total },
    ))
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
    /// Voxels between points where mountains, hills and bumps are worked out.
    rough_step: i32,
    rough_side: i32,
    roughs: Vec<OnceLock<f32>>,
    slow_side: i32,
    slows: Vec<OnceLock<Slow>>,
    /// One for every square that can have a tree.
    first_tree: [i32; 2],
    tree_side: i32,
    trees: Vec<OnceLock<Option<Tree>>>,
    /// The same for bushes.
    first_shrub: [i32; 2],
    shrub_side: i32,
    shrubs: Vec<OnceLock<Option<Tree>>>,
    first_landmark: [i32; 2],
    landmark_side: i32,
    landmarks: Vec<OnceLock<Option<Landmark>>>,
}

impl Grounds {
    /// Further than any plant reaches.
    const MARGIN: i32 = 2;
    /// More of the slow maps on every side, for points of the rough ones beyond the edge.
    const SLOW_MARGIN: i32 = 2;

    /// For `side`² columns, of which the first is at `first`.
    pub fn new(terrain: &Terrain, level: usize, first: [i32; 2], side: i32) -> Self {
        let side = side + 2 * Self::MARGIN;
        // Up to 5 m apart nearby. Far away, nobody sees the difference.
        let voxel = terrain.scale.meters() * (1 << level) as f32;
        let slow_step = match 5.0 / voxel {
            8.0.. => 8,
            4.0.. => 4,
            _ => 2,
        };
        let slow_side = side * SIZE / slow_step + 1 + 2 * Self::SLOW_MARGIN;
        // Up to a third of a meter apart, or every voxel where voxels are wider.
        let rough_step = match 0.31 / voxel {
            8.0.. => 8,
            4.0.. => 4,
            2.0.. => 2,
            _ => 1,
        };
        let rough_side = if rough_step > 1 {
            side * SIZE / rough_step + 4
        } else {
            0
        };
        // Trees reach into neighboring squares, and plants look a little further.
        let spacing = terrain.sizes.tree_spacing;
        let first_tree = first.map(|c| ((c * SIZE) << level).div_euclid(spacing) - 3);
        let tree_side = if level < terrain.sizes.tree_levels {
            ((side * SIZE) << level) / spacing + 7
        } else {
            0
        };
        let spacing = terrain.sizes.shrub_spacing;
        let first_shrub = first.map(|c| ((c * SIZE) << level).div_euclid(spacing) - 3);
        let shrub_side = if level < terrain.sizes.shrub_levels {
            ((side * SIZE) << level) / spacing + 7
        } else {
            0
        };
        let spacing = terrain.sizes.landmark_spacing;
        let first_landmark = first.map(|c| ((c * SIZE) << level).div_euclid(spacing) - 3);
        let landmark_side = if level < terrain.sizes.tree_levels {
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
            rough_step,
            rough_side,
            roughs: (0..rough_side * rough_side)
                .map(|_| OnceLock::new())
                .collect(),
            first_tree,
            tree_side,
            trees: (0..tree_side * tree_side)
                .map(|_| OnceLock::new())
                .collect(),
            first_shrub,
            shrub_side,
            shrubs: (0..shrub_side * shrub_side)
                .map(|_| OnceLock::new())
                .collect(),
            first_landmark,
            landmark_side,
            landmarks: (0..landmark_side * landmark_side)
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
        *self.trees[index as usize].get_or_init(|| {
            let landmark = |x, z| self.landmark(terrain, x, z);
            terrain.tree(x, z, landmark)
        })
    }

    fn shrub(&self, terrain: &Terrain, x: i32, z: i32) -> Option<Tree> {
        let index = x - self.first_shrub[0] + (z - self.first_shrub[1]) * self.shrub_side;
        *self.shrubs[index as usize].get_or_init(|| {
            let tree = |x, z| self.tree(terrain, x, z);
            let landmark = |x, z| self.landmark(terrain, x, z);
            terrain.shrub(x, z, tree, landmark)
        })
    }

    fn landmark(&self, terrain: &Terrain, x: i32, z: i32) -> Option<Landmark> {
        let index = x - self.first_landmark[0] + (z - self.first_landmark[1]) * self.landmark_side;
        *self.landmarks[index as usize].get_or_init(|| terrain.landmark(x, z))
    }

    /// The slow maps at one of the points that are worked out.
    fn slow(&self, terrain: &Terrain, [x, z]: [i32; 2]) -> &Slow {
        let from = self
            .first
            .map(|c| c * SIZE / self.slow_step - Self::SLOW_MARGIN);
        let index = x - from[0] + (z - from[1]) * self.slow_side;
        self.slows[index as usize].get_or_init(|| {
            let voxel = 1 << self.level;
            let [x, z] = [x, z].map(|c| c * self.slow_step * voxel + voxel / 2);
            terrain.slow(x, z)
        })
    }

    /// The slow maps between those points, for a voxel of this level.
    fn slow_between(&self, terrain: &Terrain, at: [i32; 2]) -> Slow {
        let [x, z] = at.map(|c| c.div_euclid(self.slow_step));
        let [tx, tz] = at.map(|c| c.rem_euclid(self.slow_step) as f32 / self.slow_step as f32);
        let corner = |dx, dz| self.slow(terrain, [x + dx, z + dz]);
        let near = Slow::mix(corner(0, 0), corner(1, 0), tx);
        Slow::mix(&near, &Slow::mix(corner(0, 1), corner(1, 1), tx), tz)
    }

    /// [`Land::rough`] at one of the points where it is worked out.
    fn rough(&self, terrain: &Terrain, [x, z]: [i32; 2], detail: f64) -> f32 {
        let from = self.first.map(|c| c * SIZE / self.rough_step - 1);
        let index = x - from[0] + (z - from[1]) * self.rough_side;
        *self.roughs[index as usize].get_or_init(|| {
            let at = [x, z].map(|c| c * self.rough_step);
            let slow = self.slow_between(terrain, at);
            let voxel = 1 << self.level;
            let [x, z] = at.map(|c| c * voxel + voxel / 2);
            terrain.rough(&slow, x, z, detail)
        })
    }

    /// The ground at a place, in world voxels.
    pub(crate) fn at(&self, terrain: &Terrain, x: i32, z: i32) -> Ground {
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

impl Terrain {
    /// `trees` are the kinds that the biomes name by their numbers.
    pub fn new(settings: WorldSettings, biomes: Vec<Biome>, trees: &[Kind]) -> Self {
        assert!(!biomes.is_empty() && biomes.len() < 256);
        let scale = settings.scale;
        let voxels = |meters: f32| (meters / scale.meters()).ceil() as i32;
        let tree_levels = scale.levels(TREE_VOXELS);
        let canopies = biomes.iter().map(|biome| canopy(biome, trees)).collect();
        let crowns = biomes.iter().map(|biome| crowns(biome, trees)).collect();
        let zones = std::array::from_fn(|group| {
            let all = biomes.iter().enumerate();
            let here = all.filter(|(_, biome)| group_of(&biome.climate) == group);
            here.map(|(i, biome)| Zone {
                biome: i as u8,
                temperature: biome.climate.temperature,
                moisture: biome.climate.moisture,
            })
            .collect()
        });
        Self {
            seed: settings.seed,
            settings,
            biomes,
            zones,
            scale,
            stage: settings.stage.then(Stage::new),
            sizes: Sizes {
                cave_bottom: scale.size(CAVE_BOTTOM),
                lava_level: scale.size(LAVA_LEVEL),
                cave_cover: scale.size(CAVE_COVER),
                cave_depth: scale.size(CAVE_DEPTH),
                tree_spacing: scale.size(TREE_SPACING),
                tree_radius: voxels(MOST_REACH),
                shrub_spacing: scale.size(SHRUB_SPACING),
                shrub_radius: voxels(MOST_SHRUB_REACH),
                shrub_levels: scale.levels(SHRUB_VOXELS),
                landmark_spacing: scale.size(LANDMARK_SPACING),
                landmark_radius: voxels(MOST_GIANT_REACH),
                tree_levels,
                cave_levels: scale.levels(CAVE_VOXELS),
                plant_levels: scale.levels(PLANT_VOXELS),
            },
            footprints: Footprints::new(scale),
            library: Library::shared(trees, scale, tree_levels),
            canopies,
            crowns,
            land: Land::new(settings.seed, settings.shape, settings.biome_size),
            steep: settings
                .shape
                .rock_slope
                .clamp(1.0, 89.0)
                .to_radians()
                .tan(),
            crystal_noise: if settings.crystals > 0.0 {
                CRYSTAL_NOISE + (1.0 - settings.crystals) * 0.12
            } else {
                f32::INFINITY
            },
        }
    }

    /// A world with the biomes and settings that come with the game.
    pub fn with_seed(seed: u32) -> Self {
        let (biomes, trees) = included();
        let settings = WorldSettings {
            seed,
            ..WorldSettings::default()
        };
        Self::new(settings, biomes, &trees)
    }

    pub fn settings(&self) -> &WorldSettings {
        &self.settings
    }

    pub fn biomes(&self) -> &[Biome] {
        &self.biomes
    }

    /// The kinds of trees that biomes name by their numbers.
    pub fn trees(&self) -> &[Kind] {
        self.library.kinds()
    }

    /// The share of the trees in a biome that sound in the wind in some way.
    pub fn rustling(&self, biome: usize, sound: Rustle) -> f32 {
        let kinds = &self.biomes[biome].kinds;
        let all: f32 = kinds.iter().map(|(_, share)| share).sum();
        let sounding = kinds
            .iter()
            .filter(|(kind, _)| self.trees()[*kind].sound == sound);
        sounding.map(|(_, share)| share / all).sum()
    }

    /// The slow maps at a place in voxels.
    fn slow(&self, x: i32, z: i32) -> Slow {
        let meters = f64::from(self.scale.meters());
        let mut slow = self.land.slow(f64::from(x) * meters, f64::from(z) * meters);
        // Only where there is rock. Holes in flat meadows look like mistakes.
        let [px, pz] = [x, z].map(|c| f64::from(c) / (900.0 * f64::from(self.scale.fine())));
        let opening = perlin(self.seed ^ 0xE27, px, 0.5, pz);
        // Rare, or tunnels just under the ground would lie open as trenches all over mountains.
        slow.entrance = (opening - 0.55).min((slow.mountains - 25.0) / 25.0);
        // Blend what biomes do to the ground, or there would be steps between them. Each group of
        // biomes is blended apart, and then over the wide edge of magic and of weird lands, as hills
        // that shrink within a few meters would be cliffs.
        let parts = group_parts(slow.soft_magic, slow.weirdness, WEIRD_SLOPE);
        let mut factors = [0.0f32; 9];
        let mut all = 0.0;
        for (group, part) in parts.into_iter().enumerate() {
            if part <= 0.0 || self.zones[group].is_empty() {
                continue;
            }
            let mut sum = [0.0f32; 9];
            let mut total = 0.0;
            for zone in &self.zones[group] {
                let biome = &self.biomes[usize::from(zone.biome)];
                let t = slow.temperature - zone.temperature;
                let m = (slow.moisture - zone.moisture) * MOISTURE_WEIGHT;
                let weight = (-(t * t + m * m) * 5.0).exp() + 1e-9;
                let own = [
                    biome.hills,
                    biome.dunes,
                    biome.terraces,
                    biome.cliffs,
                    biome.mesas,
                    biome.towers,
                    biome.canyons,
                    biome.domes,
                    biome.columns,
                ];
                for (sum, value) in sum.iter_mut().zip(own) {
                    *sum += value * weight;
                }
                total += weight;
            }
            for (factor, value) in factors.iter_mut().zip(sum) {
                *factor += value / total * part;
            }
            all += part;
        }
        let factors = if all > 0.0 {
            factors.map(|factor| factor / all)
        } else {
            [1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
        };
        let [
            hills,
            dunes,
            terraces,
            cliffs,
            mesas,
            towers,
            canyons,
            domes,
            columns,
        ] = factors;
        slow.towers *= towers;
        slow.canyons *= canyons;
        slow.domes *= domes;
        slow.columns *= columns;
        slow.hills *= hills;
        // Dunes have sharp crests. Low ones beyond deserts would run across the land as lines.
        slow.dunes *= dunes * smoothstep(0.25, 0.6, dunes);
        slow.cliffs *= cliffs;
        // At the edge of their biome there are fewer, not lower ones.
        slow.mesa_share *= smoothstep(0.35, 0.6, mesas);
        slow.terraces = terraces;
        slow
    }

    /// Climate on the ground at some height, in voxels. It gets colder higher up.
    fn climate(&self, slow: &Slow, height: f32) -> Climate {
        if self.stage.is_some() {
            // The first biome is a meadow, whose light has no color of its own.
            return self.biomes[0].climate;
        }
        let meters = height * self.scale.meters();
        Climate {
            temperature: slow.temperature - (meters - COOLS_FROM).max(0.0) / self.land.lapse(),
            moisture: slow.moisture,
            magic: slow.magic,
            weirdness: slow.weirdness,
        }
    }

    /// Ground height in voxels, leaving out features smaller than `detail` voxels.
    fn surface(&self, slow: &Slow, x: i32, z: i32, detail: f64) -> f32 {
        let meters = self.scale.meters();
        if self.stage.is_some() {
            return Stage::height(x as f32 * meters, z as f32 * meters) / meters;
        }
        let [x, z, detail] = [f64::from(x), f64::from(z), detail].map(|c| c * f64::from(meters));
        self.land.surface(slow, x, z, detail) / meters
    }

    /// See [`Land::rough`]. In meters.
    fn rough(&self, slow: &Slow, x: i32, z: i32, detail: f64) -> f32 {
        let meters = f64::from(self.scale.meters());
        let [x, z, detail] = [f64::from(x), f64::from(z), detail].map(|c| c * meters);
        self.land.rough(slow, x, z, detail)
    }

    /// Height of the topmost ground voxel plus one, at full detail.
    pub fn height(&self, x: i32, z: i32) -> i32 {
        self.surface(&self.slow(x, z), x, z, 0.0).floor() as i32
    }

    /// The biomes for a climate. Where two of them meet, both are possible: each one's share falls
    /// off linearly over `BLEND`. So the edge becomes a blend instead of a line. Those with magic and
    /// those without are chosen apart, and then share a place by how much magic there is.
    fn shares(&self, climate: &Climate) -> Shares {
        let magic = smoothstep(0.5 - MAGIC_BLEND, 0.5 + MAGIC_BLEND, climate.magic);
        let parts = group_parts(magic, climate.weirdness, WEIRD_BLEND);
        // Whoever has no biomes leaves the land to the others.
        let all: f32 = (parts.iter().zip(&self.zones))
            .map(|(part, zones)| if zones.is_empty() { 0.0 } else { *part })
            .sum();
        let mut shares = Shares {
            biomes: [(0, 0.0); _],
            count: 0,
        };
        for (group, zones) in self.zones.iter().enumerate() {
            if zones.is_empty() || (parts[group] <= 0.0 && all > 0.0) {
                continue;
            }
            let part = if all > 0.0 {
                parts[group] / all
            } else if shares.count == 0 {
                1.0
            } else {
                continue;
            };
            let distance = |zone: &Zone| {
                let temperature = climate.temperature - zone.temperature;
                let moisture = (climate.moisture - zone.moisture) * MOISTURE_WEIGHT;
                temperature * temperature + moisture * moisture
            };
            let best = zones.iter().map(distance).fold(f32::INFINITY, f32::min);
            let first = shares.count;
            let mut total = 0.0;
            for zone in zones {
                let share = BLEND - (distance(zone) - best);
                if share > 0.0 && shares.count < Shares::MOST {
                    shares.biomes[shares.count] = (zone.biome, share);
                    shares.count += 1;
                    total += share;
                }
            }
            for (_, share) in &mut shares.biomes[first..shares.count] {
                *share *= part / total;
            }
        }
        shares
    }

    /// Tells how much each biome has to do with a place, for what changes over a longer distance than
    /// the ground. All of it adds up to 1. The larger `sharp`, the shorter that distance.
    fn blend(&self, climate: &Climate, sharp: f32, mut add: impl FnMut(&Biome, f32)) {
        let magic = smoothstep(0.40, 0.60, climate.magic);
        let parts = group_parts(magic, climate.weirdness, WEIRD_MOOD);
        let there = |group: usize| !self.zones[group].is_empty() && parts[group] > 0.0;
        let all: f32 = (0..GROUPS).filter(|g| there(*g)).map(|g| parts[g]).sum();
        if all <= 0.0 {
            return add(&self.biomes[usize::from(self.shares(climate).best())], 1.0);
        }
        for group in (0..GROUPS).filter(|g| there(*g)) {
            let weight = |zone: &Zone| {
                let t = climate.temperature - zone.temperature;
                let m = (climate.moisture - zone.moisture) * MOISTURE_WEIGHT;
                (-(t * t + m * m) * sharp).exp() + 1e-9
            };
            let total: f32 = self.zones[group].iter().map(weight).sum();
            for zone in &self.zones[group] {
                let share = parts[group] / all * weight(zone) / total;
                add(&self.biomes[usize::from(zone.biome)], share);
            }
        }
    }

    /// One of the biomes for a climate. `dither` from 0 to 1 picks it by its share.
    fn pick_biome(&self, climate: &Climate, dither: f32) -> u8 {
        self.shares(climate).pick(dither)
    }

    /// Decides where biomes blend which one things belong to that cannot be mixed, from 0 to 1. It is
    /// smooth, so that trees and flowers of one biome stand together, and the same for all of them.
    fn dither(&self, x: i32, z: i32) -> f32 {
        (self.blobs(x, z) + 0.5).clamp(0.0, 1.0)
    }

    /// Smooth noise from about -1 to 1, in blobs a few meters wide.
    fn blobs(&self, x: i32, z: i32) -> f32 {
        self.patches(0xB10B, 110.0, x, z)
    }

    /// Smooth noise from about -1 to 1, in patches about `size` steps of 5 cm wide. It puts things
    /// that have something in common next to each other.
    fn patches(&self, salt: u32, size: f64, x: i32, z: i32) -> f32 {
        let size = size * f64::from(self.scale.fine());
        gradient(self.seed ^ salt, f64::from(x) / size, f64::from(z) / size)[0]
    }

    /// The biome at a place, for showing its name.
    pub fn biome_at(&self, x: i32, z: i32) -> &Biome {
        &self.biomes[self.shares(&self.climate_at(x, z)).best() as usize]
    }

    /// All biomes that a place is a mix of, by their numbers, with their shares.
    pub fn biomes_at(&self, x: i32, z: i32) -> Vec<(usize, f32)> {
        let shares = self.shares(&self.climate_at(x, z));
        shares
            .iter()
            .map(|(biome, share)| (usize::from(biome), share))
            .collect()
    }

    /// Temperature, moisture and magic at a place, after height has cooled it.
    pub fn climate_at(&self, x: i32, z: i32) -> Climate {
        let slow = self.slow(x, z);
        let height = self.surface(&slow, x, z, 0.0);
        self.climate(&slow, height)
    }

    /// What there is at a place, leaving out features of the ground smaller than `detail`, in voxels.
    pub fn site(&self, x: i32, z: i32, detail: f64) -> Site {
        let slow = self.slow(x, z);
        let height = self.surface(&slow, x, z, detail);
        let biome = self.shares(&self.climate(&slow, height)).best() as usize;
        let is_below_sea = height < SEA_LEVEL as f32;
        let is_water = is_below_sea && self.settings.water;
        let water = is_water.then_some(if slow.inland < 0.0 {
            WaterKind::Sea
        } else if self.land.is_river(&slow) {
            WaterKind::River
        } else {
            WaterKind::Lake
        });
        // No trees grow below the sea, with water or without.
        let trees = if is_below_sea {
            0.0
        } else {
            self.tree_density(&self.biomes[biome], x, z).clamp(0.0, 1.0)
        };
        Site {
            height: height.floor() as i32,
            water,
            biome,
            trees,
        }
    }

    /// Share of possible places that have a tree.
    pub(crate) fn tree_density(&self, biome: &Biome, x: i32, z: i32) -> f32 {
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
        let climate = self.climate(&self.slow(x, z), 0.0);
        let mut mood = Mood::default();
        let mut total = 0.0;
        self.blend(&climate, 9.0, |biome, weight| {
            if weight > 1e-6 {
                total += weight;
                mood = mood.towards(&biome.mood, weight / total);
            }
        });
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

    /// The color of deep water at a place. It changes slowly, over many meters.
    pub fn water_color(&self, x: i32, z: i32) -> [f32; 3] {
        self.water(x, z, 0.0).color
    }

    /// The water at a place, leaving out features of the ground smaller than `detail`.
    fn water(&self, x: i32, z: i32, detail: f64) -> Water {
        let slow = self.slow(x, z);
        let height = self.surface(&slow, x, z, detail);
        let climate = self.climate(&slow, 0.0);
        let mut water = Water::default();
        let mut far_out = [0.0; 3];
        // Water mixes, so that its color changes over a longer distance than the ground.
        self.blend(&climate, 12.0, |biome, weight| {
            for i in 0..3 {
                water.color[i] += biome.water[i] * weight;
                far_out[i] += biome.sea[i] * weight;
            }
            water.clarity += biome.clarity * weight;
            water.glow += biome.water_glow * weight;
        });
        // Far out, the sea looks the same everywhere, with only a touch of the closest land.
        let open = smoothstep(-0.02, -0.25, slow.inland);
        let sea = |own: f32, sea: f32| own + (sea - own) * open * 0.85;
        Water {
            color: std::array::from_fn(|i| sea(water.color[i], far_out[i])),
            clarity: sea(water.clarity, SEA_CLARITY),
            depth: -height * self.scale.meters(),
            open,
            glow: water.glow,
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
                slow.inland > 0.04 && slow.mountains < 20.0 && slow.lake < 0.5
            })?,
            Some(biome) => self.find_biome(from, biome)?,
        };
        let spot = ring_search(start, self.scale.size(24), 120, |x, z| {
            self.is_good_spot(x, z)
        })?;
        let is_here = |[x, z]: [i32; 2]| {
            biome.is_none_or(|biome| std::ptr::eq(self.biome_at(x, z), &self.biomes[biome]))
        };
        if is_here(spot) {
            return Some(spot);
        }
        // Where biomes blend everywhere, the closest spot may belong to another one.
        ring_search(start, self.scale.size(24), 120, |x, z| {
            is_here([x, z]) && self.is_good_spot(x, z)
        })
    }

    /// A place in the climate of a biome. Best is one without any blending. If there is none close
    /// by, it only has to suit the biome best.
    fn find_biome(&self, from: [i32; 2], biome: usize) -> Option<[i32; 2]> {
        let step = self.biomes[biome].climate.weird_step();
        let is_closest = |climate: &Climate| {
            let own = climate.distance(&self.biomes[biome].climate);
            let mut all = self.biomes.iter();
            all.all(|other| climate.distance(&other.climate) >= own)
        };
        self.find_unmixed(from, biome)
            .or_else(|| self.find_climate(from, step, is_closest))
    }

    /// The closest place where a biome is without others, whatever the dither.
    fn find_unmixed(&self, from: [i32; 2], biome: usize) -> Option<[i32; 2]> {
        let step = self.biomes[biome].climate.weird_step();
        self.find_climate(from, step, |climate| {
            [0.0, 1.0]
                .iter()
                .all(|&dither| self.pick_biome(climate, dither) as usize == biome)
        })
    }

    /// Looks in large steps for low land whose climate fits, also a little around it.
    fn find_climate(
        &self,
        from: [i32; 2],
        weird_step: usize,
        fits: impl Fn(&Climate) -> bool,
    ) -> Option<[i32; 2]> {
        // Weird lands are rare and far away.
        let step = if weird_step > 0 { 4400 } else { 700 };
        ring_search(from, self.scale.size(step), 130, |x, z| {
            let slow = self.slow(x, z);
            if self.climate(&slow, 0.0).weird_step() != weird_step {
                return false;
            }
            let around = [(0, 0), (500, 0), (-500, 0), (0, 500), (0, -500)]
                .map(|(dx, dz)| (self.scale.size(dx), self.scale.size(dz)));
            let ground = self.scale.size(60) as f32;
            slow.inland > 0.06
                && slow.mountains < 20.0
                && slow.lake < 0.5
                && around
                    .iter()
                    .all(|(dx, dz)| fits(&self.climate(&self.slow(x + dx, z + dz), ground)))
        })
    }

    /// The closest good spot within some meters, for arriving at a place that was chosen on a map.
    pub fn find_spot_near(&self, from: [i32; 2]) -> Option<[i32; 2]> {
        ring_search(from, self.scale.size(12), 24, |x, z| {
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
            && !self.is_at_landmark(x, z, |x, z| self.landmark(x, z))
    }

    /// Whether a tree's crown is overhead or right in front of one's face, or a bush is.
    fn is_under_tree(&self, x: i32, z: i32) -> bool {
        let landmark = |x, z| self.landmark(x, z);
        let gap = self.scale.size(20);
        let distance = self.sizes.shrub_radius + gap;
        let in_shrubs = squares_around([x, z], [x, z], distance, self.sizes.shrub_spacing)
            .filter_map(|[cell_x, cell_z]| {
                let tree = |x, z| self.tree(x, z, landmark);
                self.shrub(cell_x, cell_z, tree, landmark)
            })
            .any(|bush| (bush.x - x).pow(2) + (bush.z - z).pow(2) < (bush.radius + gap).pow(2));
        if in_shrubs {
            return true;
        }
        let gap = self.scale.size(10);
        let distance = self.sizes.tree_radius + gap;
        squares_around([x, z], [x, z], distance, self.sizes.tree_spacing)
            .filter_map(|[cell_x, cell_z]| self.tree(cell_x, cell_z, landmark))
            .any(|tree| (tree.x - x).pow(2) + (tree.z - z).pow(2) < (tree.radius + gap).pow(2))
    }

    /// Whether a place is within the reach of a landmark. `landmark` finds the one in a square.
    fn is_at_landmark(
        &self,
        x: i32,
        z: i32,
        landmark: impl Fn(i32, i32) -> Option<Landmark>,
    ) -> bool {
        let (reach, spacing) = (self.sizes.landmark_radius, self.sizes.landmark_spacing);
        squares_around([x, z], [x, z], reach, spacing)
            .filter_map(|[cell_x, cell_z]| landmark(cell_x, cell_z))
            .any(|mark| (mark.x - x).pow(2) + (mark.z - z).pow(2) < mark.radius.pow(2))
    }

    /// Whether voxels of a level are fine enough for trees and landmarks.
    pub(crate) fn has_trees(&self, level: usize) -> bool {
        level < self.sizes.tree_levels
    }

    /// Gets the models of the trees ready that a level can show in a ring with its lowest corner at
    /// `origin`, on several threads. Weird land that it only has little of may be missed. Its trees
    /// grow once they are needed.
    pub(crate) fn grow_trees(&self, level: usize, origin: [i32; 3], threads: usize) {
        if !self.has_trees(level) {
            return;
        }
        let has_trees = self.settings.trees > 0.0;
        let has_shrubs = has_trees && level < self.sizes.shrub_levels;
        const LOOKS: i32 = 12;
        let step = (RING_VOXELS << level) / LOOKS;
        let mut is_there = [false; GROUPS];
        for i in 0..LOOKS * LOOKS {
            let [x, z] = [i % LOOKS, i / LOOKS].map(|c| c * step + step / 2);
            let slow = self.slow(origin[0] + x, origin[2] + z);
            let parts = group_parts(slow.magic, slow.weirdness, WEIRD_BLEND);
            for (is_there, part) in is_there.iter_mut().zip(parts) {
                *is_there |= part > 0.0;
            }
        }
        let mut kinds = Vec::new();
        for biome in &self.biomes {
            if !is_there[group_of(&biome.climate)] {
                continue;
            }
            if self.settings.landmarks > 0.0 {
                kinds.push(biome.giant);
            }
            if has_trees {
                kinds.extend(biome.kinds.iter().map(|(kind, _)| *kind));
            }
            if has_shrubs {
                kinds.extend(biome.shrubs.iter().map(|(kind, _)| *kind));
            }
        }
        kinds.sort_unstable();
        kinds.dedup();
        self.library.grow(&kinds, threads);
    }

    /// All trees that may reach into the land between two corners, in voxels. Bushes are among them
    /// where voxels are fine enough, and so are giants.
    pub(crate) fn trees_around(
        &self,
        grounds: &Grounds,
        from: [i32; 2],
        to: [i32; 2],
    ) -> Vec<Tree> {
        let sizes = &self.sizes;
        let mut trees: Vec<Tree> = squares_around(from, to, sizes.tree_radius, sizes.tree_spacing)
            .filter_map(|[x, z]| grounds.tree(self, x, z))
            .collect();
        if grounds.level < sizes.shrub_levels {
            let squares = squares_around(from, to, sizes.shrub_radius, sizes.shrub_spacing);
            trees.extend(squares.filter_map(|[x, z]| grounds.shrub(self, x, z)));
        }
        let giants = self.landmarks_around(grounds, from, to);
        trees.extend(giants.iter().filter_map(|mark| mark.tree));
        trees
    }

    /// The voxel of a tree at a place in the world.
    pub(crate) fn tree_voxel(&self, tree: &Tree, level: usize, at: [i32; 3]) -> Voxel {
        tree.voxel(&self.library, level, at)
    }

    /// All landmarks that may reach into the land between two corners, in voxels.
    pub(crate) fn landmarks_around(
        &self,
        grounds: &Grounds,
        from: [i32; 2],
        to: [i32; 2],
    ) -> Vec<Landmark> {
        let sizes = &self.sizes;
        let cells = squares_around(from, to, sizes.landmark_radius, sizes.landmark_spacing);
        cells
            .filter_map(|[x, z]| grounds.landmark(self, x, z))
            .collect()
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

        // Mountains, hills and bumps are worked out for points a third of a meter apart. Smooth
        // curves lead through them: straight lines would show up as a pattern in crests and in
        // the edges of rock, because slopes would jump at every point.
        let rough_step = grounds.rough_step;
        // Features narrower than three voxels would only flicker.
        let detail = f64::from(voxel * (rough_step * 2).max(3));
        let mut rough = [0.0; EDGE * EDGE];
        if rough_step == 1 {
            for (i, rough) in rough.iter_mut().enumerate() {
                let (dx, dz) = ((i % EDGE) as i32, (i / EDGE) as i32);
                let (x, z) = (x + dx * voxel + middle, z + dz * voxel + middle);
                *rough = self.rough(&slow_at(dx, dz), x, z, detail);
            }
        } else {
            let first = [brick_x, brick_z].map(|c| c * SIZE / rough_step - 1);
            // One more than the points in a brick, and one on either side. At most 7.
            let rows = SIZE / rough_step + 3;
            let curve = |i: usize| {
                let cell = (i as i32 / rough_step).min(SIZE / rough_step - 1);
                let t = (i as i32 - cell * rough_step) as f32 / rough_step as f32;
                (cell, curve_weights(t))
            };
            let mut lines = [[0.0; EDGE]; 7];
            for (dz, line) in (0..rows).zip(&mut lines) {
                let mut points = [0.0; 7];
                for (dx, point) in (0..rows).zip(&mut points) {
                    *point = grounds.rough(self, [first[0] + dx, first[1] + dz], detail);
                }
                for (dx, value) in line.iter_mut().enumerate() {
                    let (cell, weights) = curve(dx);
                    *value = (0..4).map(|i| points[cell as usize + i] * weights[i]).sum();
                }
            }
            for (dz, row) in rough.as_chunks_mut::<EDGE>().0.iter_mut().enumerate() {
                let (cell, weights) = curve(dz);
                for (dx, value) in row.iter_mut().enumerate() {
                    *value = (0..4)
                        .map(|i| lines[cell as usize + i][dx] * weights[i])
                        .sum();
                }
            }
        }

        // Sample in the middle of voxels, with one more row to measure slopes.
        let meters = self.scale.meters();
        let samples: [(Slow, f32); EDGE * EDGE] = std::array::from_fn(|i| {
            let (dx, dz) = ((i % EDGE) as i32, (i / EDGE) as i32);
            let slow = slow_at(dx, dz);
            let height = if self.stage.is_some() {
                let [x, z] = [x + dx * voxel + middle, z + dz * voxel + middle];
                Stage::height(x as f32 * meters, z as f32 * meters)
            } else {
                self.land.finish(&slow, rough[i])
            };
            (slow, height / meters)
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

        let sizes = &self.sizes;
        let (from, to) = ([x, z], [x + width, z + width]);
        // Plants look for trees a little further out.
        let margin = 2 * brick_plants::spacing(self.scale);
        let is_near = |x: i32, z: i32, reach: i32| {
            (from[0] - reach..=to[0] + reach).contains(&x)
                && (from[1] - reach..=to[1] + reach).contains(&z)
        };
        let mut trees = Vec::new();
        let mut landmarks = Vec::new();
        if level < sizes.tree_levels {
            let reach = sizes.tree_radius + margin;
            let squares = squares_around(from, to, sizes.tree_spacing, sizes.tree_spacing);
            let near = squares.filter_map(|[x, z]| grounds.tree(self, x, z));
            trees.extend(near.filter(|tree| is_near(tree.x, tree.z, reach)));

            let reach = sizes.landmark_radius + margin;
            for [x, z] in squares_around(from, to, reach, sizes.landmark_spacing) {
                let mark = grounds.landmark(self, x, z);
                let mark = mark.filter(|mark| is_near(mark.x, mark.z, reach));
                trees.extend(mark.and_then(|mark| mark.tree));
                landmarks.extend(mark.filter(|mark| mark.tree.is_none()));
            }
        }
        if level < sizes.shrub_levels {
            let reach = sizes.shrub_radius + margin;
            let squares = squares_around(from, to, reach, sizes.shrub_spacing);
            let near = squares.filter_map(|[x, z]| grounds.shrub(self, x, z));
            trees.extend(near.filter(|shrub| is_near(shrub.x, shrub.z, reach)));
        }
        let plants = if level < self.sizes.plant_levels {
            self.plants(grounds, [x, z], &trees, &landmarks)
        } else {
            Vec::new()
        };
        let grown = plants.iter().map(|plant| {
            let footprint = self.footprints.get(plant.shape, &plant.look);
            plant.base + footprint.layers.len() as i32
        });
        let ground_top = grown.fold((highest + 1).max(SEA_LEVEL), i32::max);
        let top = trees.iter().map(|tree| tree.top).fold(ground_top, i32::max);
        let top = landmarks.iter().map(Landmark::top).fold(top, i32::max);
        let meters = self.scale.meters();
        let corners = [from, to].map(|corner| corner.map(|c| c as f32 * meters));
        let stage = self.stage.as_ref();
        let stage = stage.and_then(|_| Stage::top(corners[0], corners[1]));
        let top = stage.map_or(top, |stage| top.max((stage / meters) as i32));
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
            landmarks,
            plants,
            has_stage: stage.is_some(),
            bared_below: OnceCell::new(),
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
        let fine = hash(self.seed ^ 0x5EED, x >> level, 0, z >> level);
        let speckle = (fine & 0xFF) as f32;
        let blobs = self.blobs(x, z);
        let dither = (blobs + 0.5).clamp(0.0, 1.0);
        let ragged = (speckle / 255.0 - 0.5) * 0.5 + blobs;
        let climate = self.climate(slow, height);
        // Beds are sand, and so are beaches by the sea. Rivers and lakes have grass down to the
        // water, with sand in places.
        let above = height - SEA_LEVEL as f32;
        let sand = above <= 0.0
            || above <= self.scale.size(3) as f32 && {
                if self.land.coast(slow) > 0.5 + ragged * 0.15 {
                    true
                } else {
                    let bars = self.patches(0x5A4D, 230.0, x, z) + (speckle / 255.0 - 0.5) * 0.15;
                    bars > 0.3 && above <= self.scale.size(1) as f32
                }
            };
        let steep = slope > self.steep * (1.0 + ragged * 0.24);
        let shares = self.shares(&climate);
        let warmth = climate.temperature + blobs * FROST_NOISE - FROST;
        let snow = smoothstep(THAW, -THAW, warmth);
        let cover = |biome: u8| {
            let biome = &self.biomes[biome as usize];
            if sand { biome.shore } else { biome.ground }
        };
        let usual = cover(shares.biomes[0].0);
        let top = if snow <= 0.0 && shares.iter().all(|(i, _)| cover(i) == usual) {
            usual
        } else {
            let all: f32 = shares.weights().map(|(_, weight)| weight).sum();
            let covers = shares
                .weights()
                .map(|(i, weight)| (cover(i), weight / all * (1.0 - snow)));
            let snow = (snow > 0.0).then_some((SNOW, snow));
            let [early, other] = [8, 16].map(|shift| (fine >> shift & 0xFF) as f32 / 256.0);
            let (first, second, share) =
                mixture(covers.chain(snow), other).expect("there is always a biome");
            // Single voxels that are a step ahead hide the steps.
            mix(first, second, (share * f32::from(MIX_STEPS) + early) as u8)
        };
        let (rocks, rock_share) = if steep {
            self.rocks(&shares, dither)
        } else {
            ([shares.best(); 2], 0)
        };
        Ground {
            height: height.floor() as i32,
            biome: shares.pick(dither),
            steep,
            snowy: warmth < 0.0,
            entrance: slow.entrance > 0.0,
            sand,
            top,
            rocks,
            rock_share,
        }
    }

    /// Two biomes for the rock where several meet, and the share of the second one, up to 255.
    fn rocks(&self, shares: &Shares, dither: f32) -> ([u8; 2], u8) {
        // Of those with the same rock, the first one stands for all.
        let same = |i: u8| {
            let layers = &self.biomes[i as usize].layers;
            let first = shares
                .iter()
                .find(|(other, _)| self.biomes[*other as usize].layers == *layers);
            first.map_or(i, |(first, _)| first)
        };
        let two = mixture(
            shares.weights().map(|(i, weight)| (same(i), weight)),
            dither,
        );
        let (first, second, share) = two.expect("there is always a biome");
        ([first, second], (share * 255.0) as u8)
    }

    /// The rock at a height, in voxels. Its layers are level, and so are the steps of mixtures.
    pub(crate) fn rock(&self, ground: &Ground, y: f32) -> Voxel {
        let height = y * self.scale.meters();
        let [a, b] = ground
            .rocks
            .map(|i| layer(&self.biomes[i as usize].layers, height));
        let share = f32::from(ground.rock_share) / 255.0;
        mix(a, b, (share * f32::from(MIX_STEPS) + 0.5) as u8)
    }

    /// The tree in one square of the land, if there is one. See [`Terrain::is_at_landmark`].
    fn tree(
        &self,
        cell_x: i32,
        cell_z: i32,
        landmark: impl Fn(i32, i32) -> Option<Landmark>,
    ) -> Option<Tree> {
        let h = hash(self.seed ^ 0x7EEE, cell_x, 0, cell_z);
        let spacing = self.sizes.tree_spacing;
        let room = spacing - self.scale.size(TREE_GAP);
        let jitter = |bits: u32| (bits & 0xFF) as i32 * room / 256;
        let x = cell_x * spacing + jitter(h);
        let z = cell_z * spacing + jitter(h >> 8);
        let slow = self.slow(x, z);
        let climate = self.climate(&slow, 0.0);
        let biome = &self.biomes[self.pick_biome(&climate, self.dither(x, z)) as usize];
        // Those that need water crowd at the shore.
        let lot = (h >> 16) as f32 / 65536.0;
        let density = self.tree_density(biome, x, z);
        let needs_shore = lot >= density;
        if needs_shore && (lot >= density * SHORE_CROWD || !self.has_shore_trees(biome)) {
            return None;
        }
        let base = self.place_for_tree(&slow, [x, z], self.scale.size(8))?;
        // Roots need ground that is not steep around the trunk, so that no tree stands on a wall
        // or on the edge of a cliff. Eight places around the trunk are measured, at a distance
        // that covers the roots, and each must stay under the steepness that rock starts at.
        let reach = self.scale.size(24);
        let limit = reach as f32 * self.steep * 0.8;
        let gentle = [-1, 0, 1].into_iter().all(|dz| {
            [-1, 0, 1].into_iter().all(|dx| {
                let height = || self.height_near(&slow, [x, z], [dx * reach, dz * reach]);
                (dx, dz) == (0, 0) || (height() - base).abs() as f32 <= limit
            })
        });
        if !gentle || self.is_at_landmark(x, z, landmark) {
            return None;
        }

        // Neighbors are mostly of the same kind and age.
        let h = hash(self.seed ^ 0x71EE, cell_x, 1, cell_z);
        let own = |bits: u32| (bits & 0xFF) as f32 / 256.0 - 0.5;
        let kind = self.kind_of_tree(biome, [x, base, z], own(h))?;
        if needs_shore && self.trees()[kind].shore.is_none() {
            return None;
        }
        let age = 0.5 + self.patches(0xA6E5, AGE_GROUPS, x, z) * 0.7 + own(h >> 8) * 0.75;
        let size = age.clamp(0.0, 1.0);
        Some(Tree::new(&self.library, kind, size, [x, base, z], h >> 16))
    }

    fn has_shore_trees(&self, biome: &Biome) -> bool {
        let mut kinds = biome.kinds.iter();
        kinds.any(|(kind, _)| self.trees()[*kind].shore.is_some())
    }

    /// Which kind of tree stands at a place, if one does. `own`, from -0.5 to 0.5, is what makes it
    /// differ from its neighbors.
    pub(crate) fn kind_of_tree(
        &self,
        biome: &Biome,
        [x, base, z]: [i32; 3],
        own: f32,
    ) -> Option<usize> {
        // About as often close to 0 as in the middle.
        let group = 1.0 / (1.0 + (-4.6 * self.patches(0x61D5, KIND_GROUPS, x, z)).exp());
        let pick = (group + own * 0.3).rem_euclid(1.0);
        let above = (base - SEA_LEVEL) as f32 * self.scale.meters();
        self.pick_kind(&biome.kinds, above, pick)
    }

    /// Chooses a kind of tree by a number from 0 to 1. Those that need water close by only grow
    /// there.
    fn pick_kind(&self, kinds: &[(usize, f32)], above: f32, pick: f32) -> Option<usize> {
        let share = |(kind, share): &(usize, f32)| match self.trees()[*kind].shore {
            Some(most) if above > most => 0.0,
            _ => *share,
        };
        let mut left = pick * kinds.iter().map(share).sum::<f32>();
        let chosen = kinds.iter().find(|kind| {
            left -= share(kind);
            left < 0.0
        });
        chosen.map(|(kind, _)| *kind)
    }

    /// The height of the ground where a tree can grow, or `None` where it cannot. The ground may rise
    /// or fall by `slack` over the same distance.
    fn place_for_tree(&self, slow: &Slow, [x, z]: [i32; 2], slack: i32) -> Option<i32> {
        let height = |dx, dz| self.height_near(slow, [x, z], [dx, dz]);
        let base = height(0, 0);
        let grows = base > SEA_LEVEL + 5
            && self.climate(slow, base as f32).temperature > -1.25
            && (height(slack, 0) - base).abs() <= slack
            && (height(0, slack) - base).abs() <= slack
            && !self.carved(x, base - 4, z, base);
        grows.then_some(base)
    }

    /// Height of the ground some voxels away from a place, of which only the slow maps are known.
    fn height_near(&self, slow: &Slow, [x, z]: [i32; 2], [dx, dz]: [i32; 2]) -> i32 {
        let by = [dx, dz].map(|d| d as f32 * self.scale.meters());
        let slow = self.land.moved(slow, by);
        self.surface(&slow, x + dx, z + dz, 0.0).floor() as i32
    }

    /// The bush or young tree in one of the smaller squares, if there is one. `tree` finds the trees
    /// that it must not grow into.
    fn shrub(
        &self,
        cell_x: i32,
        cell_z: i32,
        tree: impl Fn(i32, i32) -> Option<Tree>,
        landmark: impl Fn(i32, i32) -> Option<Landmark>,
    ) -> Option<Tree> {
        let h = hash(self.seed ^ 0x5B0B, cell_x, 0, cell_z);
        let spacing = self.sizes.shrub_spacing;
        let jitter = |bits: u32| (bits & 0xFF) as i32 * spacing / 256;
        let x = cell_x * spacing + jitter(h);
        let z = cell_z * spacing + jitter(h >> 8);
        let slow = self.slow(x, z);
        let climate = self.climate(&slow, 0.0);
        let biome = &self.biomes[self.pick_biome(&climate, self.dither(x, z)) as usize];
        // Most of them grow at the edges of forests, where there is light.
        let density = self.tree_density(biome, x, z).clamp(0.0, 1.0);
        let light = 0.45 + 2.2 * density * (1.0 - density);
        let share = |(_, share): &(usize, f32)| share * self.settings.trees * light;
        let mut left = (h >> 16) as f32 / 65536.0;
        let (kind, _) = biome.shrubs.iter().find(|kind| {
            left -= share(kind);
            left < 0.0
        })?;
        let base = self.place_for_tree(&slow, [x, z], self.scale.size(6))?;
        let above = (base - SEA_LEVEL) as f32 * self.scale.meters();
        self.pick_kind(&[(*kind, 1.0)], above, 0.0)?;
        let gap = self.scale.size(SHRUB_GAP);
        let cells = |at: i32| {
            (at - gap).div_euclid(self.sizes.tree_spacing)
                ..=(at + gap).div_euclid(self.sizes.tree_spacing)
        };
        let is_free = cells(z)
            .flat_map(|cell_z| cells(x).map(move |cell_x| (cell_x, cell_z)))
            .filter_map(|(cell_x, cell_z)| tree(cell_x, cell_z))
            .all(|tree| (tree.x - x).pow(2) + (tree.z - z).pow(2) > gap * gap);
        if !is_free || self.is_at_landmark(x, z, landmark) {
            return None;
        }
        let h = hash(self.seed ^ 0x5B0C, cell_x, 1, cell_z);
        let size = (h & 0xFF) as f32 / 256.0;
        Some(Tree::new(&self.library, *kind, size, [x, base, z], h >> 8))
    }

    /// Kinds and places of all trees and shrubs around a place.
    #[cfg(test)]
    pub fn census(&self, [x, z]: [i32; 2], reach: i32) -> [Vec<(usize, [i32; 3])>; 2] {
        let landmark = |x, z| self.landmark(x, z);
        let tree = |x, z| self.tree(x, z, landmark);
        let squares = |spacing: i32| {
            let cells = move |at: i32| (at - reach) / spacing..(at + reach) / spacing;
            cells(z).flat_map(move |z| cells(x).map(move |x| (x, z)))
        };
        let place = |tree: Tree| (tree.kind(), [tree.x, tree.base, tree.z]);
        let trees = squares(self.sizes.tree_spacing).filter_map(|(x, z)| tree(x, z));
        let shrubs = squares(self.sizes.shrub_spacing);
        let shrubs = shrubs.filter_map(|(x, z)| self.shrub(x, z, tree, landmark));
        [trees.map(place).collect(), shrubs.map(place).collect()]
    }

    /// The landmark in one square of the land, if there is one.
    fn landmark(&self, cell_x: i32, cell_z: i32) -> Option<Landmark> {
        let h = hash(self.seed ^ 0x1A4D, cell_x, 0, cell_z);
        let spacing = self.sizes.landmark_spacing;
        let jitter = |bits: u32| (bits & 0xFF) as i32 * (spacing - 8) / 256;
        let x = cell_x * spacing + jitter(h);
        let z = cell_z * spacing + jitter(h >> 8);
        let slow = self.slow(x, z);
        let climate = self.climate(&slow, 0.0);
        let biome = &self.biomes[self.pick_biome(&climate, self.dither(x, z)) as usize];
        let mut left = (h >> 16) as f32 / 65536.0;
        let (kind, _) = biome.landmarks.iter().find(|(_, share)| {
            let share = share * self.settings.landmarks;
            left -= share;
            left < 0.0
        })?;
        let height = |x, z| self.surface(&slow, x, z, 0.0).floor() as i32;
        let base = height(x, z);
        let h = hash(self.seed ^ 0x1A4E, cell_x, 1, cell_z);
        let at = [x, base, z];
        let giant = || {
            let size = (h & 0xFF) as f32 / 256.0;
            Tree::new(&self.library, biome.giant, size, at, h >> 8)
        };
        let tree = (*kind == LandmarkKind::GiantTree).then(giant);
        let bark = self.trees()[biome.giant].bark;
        let mark = Landmark::new(*kind, (biome, bark), at, h, self.scale, tree);
        let reach = mark.radius * 3 / 4;
        let slack = (kind.slack() / self.scale.meters()) as i32;
        let stands = base > SEA_LEVEL + self.scale.size(8)
            && [(reach, 0), (-reach, 0), (0, reach), (0, -reach)]
                .iter()
                .all(|(dx, dz)| (self.height(x + dx, z + dz) - base).abs() <= slack)
            && !self.carved(x, base - 4, z, base);
        stands.then_some(mark)
    }

    /// Distance from the center line of the nearest tunnel, in noise units. Tunnels run where two
    /// independent noise fields are both close to zero.
    fn cave_field(&self, x: i32, y: i32, z: i32) -> f32 {
        if y < self.sizes.cave_bottom || self.settings.caves <= 0.0 {
            return 1.0;
        }
        let [a, b] = self.cave_noise([x, y, z]);
        (a * a + b * b) / self.settings.caves
    }

    /// The two noises of [`Terrain::cave_field`].
    fn cave_noise(&self, [x, y, z]: [i32; 3]) -> [f32; 2] {
        let size = f64::from(self.scale.fine()) * f64::from(self.settings.cave_size.max(0.1));
        let [x, y, z] = [
            f64::from(x) / (250.0 * size),
            f64::from(y) / (150.0 * size),
            f64::from(z) / (250.0 * size),
        ];
        [
            perlin(self.seed ^ 0xCA5E, x, y, z),
            perlin(self.seed ^ 0x0CA5, x, y, z),
        ]
    }

    /// Whether a cave opens to the surface here.
    fn carved(&self, x: i32, y: i32, z: i32, height: i32) -> bool {
        // Asked for every tree, and the slow maps are most of the work.
        if self.settings.caves <= 0.0 {
            return false;
        }
        let covered = self.slow(x, z).entrance <= 0.0 && height - y < self.sizes.cave_cover;
        !covered && self.cave_field(x, y, z) < CAVE_RADIUS
    }

    /// The voxels of one brick. `brick_y` counts bricks of the
    /// column's level.
    pub fn brick(&self, grounds: &Grounds, column: &Column, brick_y: i32) -> Filling {
        let land = self.land_brick(grounds, column, brick_y);
        let Some(stage) = self.stage.as_ref().filter(|_| column.has_stage) else {
            return land;
        };
        let low = (brick_y * SIZE) << column.level;
        // The ground around it goes much deeper.
        if low + (SIZE << column.level) <= -2 * SIZE || low >= column.top {
            return land;
        }
        let mut voxels = match land {
            Filling::Uniform(material) => Box::new([material; _]),
            Filling::Mixed(voxels) => voxels,
        };
        let meters = self.scale.meters();
        let corner = [column.x, low, column.z].map(|c| c as f32 * meters);
        stage.build(corner, meters * (1 << column.level) as f32, &mut voxels);
        Filling::Mixed(voxels)
    }

    fn land_brick(&self, grounds: &Grounds, column: &Column, brick_y: i32) -> Filling {
        let voxel = 1 << column.level;
        let low = brick_y * SIZE * voxel;
        if low >= column.top {
            return Filling::Uniform(AIR);
        }
        let high = low + SIZE * voxel;
        // Soil ends and caves start above this.
        let deep = high < column.bottom - self.sizes.cave_cover;
        let may_have_caves = self.settings.caves > 0.0 && column.level < self.sizes.cave_levels;
        // About half of a ring. Nothing else reaches down here.
        if deep && !may_have_caves {
            return self.deep_brick(grounds, column, low);
        }
        let corner = [column.x, low, column.z].map(|c| c >> column.level);
        let width = SIZE * voxel;
        let has_landmarks = column.landmarks.iter().any(|mark| {
            let overlaps = |at: i32, start: i32| {
                at + mark.radius >= start && at - mark.radius <= start + width
            };
            mark.bottom() <= high
                && mark.top() >= low
                && overlaps(mark.x, column.x)
                && overlaps(mark.z, column.z)
        });
        let reaches = |tree: &&Tree| tree.overlap(&self.library, column.level, corner).is_some();
        let trees: Vec<&Tree> = column.trees.iter().filter(reaches).collect();
        if low >= column.ground_top && !has_landmarks {
            if trees.is_empty() {
                return Filling::Uniform(AIR);
            }
            // Most bricks with trees are up here, where nothing else is.
            let mut voxels: Box<Voxels> = Box::new([AIR; _]);
            for tree in trees {
                tree.stamp(&self.library, column.level, corner, &mut voxels);
            }
            return Filling::Mixed(voxels);
        }
        let landmarks: &[Landmark] = if has_landmarks {
            &column.landmarks
        } else {
            &[]
        };
        let things = (trees.as_slice(), landmarks);

        let cave_top = column.top.min(column.ground_top);
        let cave_floor = self
            .sizes
            .cave_bottom
            .max(column.bottom - self.sizes.cave_depth);
        let has_caves = may_have_caves
            && high > cave_floor
            && low
                < cave_top
                    - if column.has_entrance {
                        0
                    } else {
                        self.sizes.cave_cover
                    };
        let cave = has_caves.then(|| self.sample_cave(column, low)).flatten();
        let Some(cave) = cave else {
            return if deep {
                self.deep_brick(grounds, column, low)
            } else {
                Filling::Mixed(Box::new(self.fill(grounds, column, low, things, &[1.0; _])))
            };
        };
        let floor = (cave_floor - low).clamp(0, SIZE * voxel) >> column.level;
        let cave = interpolate(&cave, self.settings.caves, floor as usize);
        Filling::Mixed(Box::new(if deep {
            self.fill_deep(grounds, column, low, &cave)
        } else {
            self.fill(grounds, column, low, things, &cave)
        }))
    }

    /// A brick that lies entirely in rock, without caves. Only where it is bared does it matter
    /// what rock it is, and others take no room.
    fn deep_brick(&self, grounds: &Grounds, column: &Column, low: i32) -> Filling {
        if self.is_bared(grounds, column, low) {
            Filling::Mixed(Box::new(self.bedrock(column, low)))
        } else {
            Filling::Uniform(STONE)
        }
    }

    /// Whether a neighboring column is low enough to bare a brick, and there is rock to show.
    fn is_bared(&self, grounds: &Grounds, column: &Column, low: i32) -> bool {
        let width = SIZE << column.level;
        // All bricks of a column ask, and looking through the ground costs time.
        let below = *column.bared_below.get_or_init(|| {
            if self.is_stone_below(column) {
                return i32::MAX;
            }
            let [x, z] = [column.x, column.z].map(|c| c.div_euclid(width));
            [[x - 1, z], [x + 1, z], [x, z - 1], [x, z + 1]]
                .into_iter()
                .flat_map(|at| grounds.column(self, at))
                .map(|g| g.height)
                .min()
                .expect("there are neighbors")
        });
        below < low + width
    }

    /// Whether there is nothing but stone below the soil of a column.
    fn is_stone_below(&self, column: &Column) -> bool {
        let stone = |biome: u8| self.biomes[biome as usize].layers == [STONE; 4];
        // Coarse voxels show the surface further down than the soil reaches.
        2 << column.level <= self.sizes.cave_cover
            && column.ground.iter().all(|ground| {
                if ground.steep {
                    ground.rocks.into_iter().all(stone)
                } else {
                    self.biomes[ground.biome as usize].rock == STONE
                }
            })
    }

    /// The voxels of a brick below the soil, as [`Terrain::voxel`] has them where there are no caves.
    fn bedrock(&self, column: &Column, low: i32) -> Voxels {
        let voxel = 1 << column.level;
        std::array::from_fn(|i| {
            let [x, y, z] =
                [i, i / BRICK_SIZE, i / BRICK_SIZE / BRICK_SIZE].map(|c| c % BRICK_SIZE);
            let at = [(column.x, x), (low, y), (column.z, z)]
                .map(|(from, step)| from + step as i32 * voxel + voxel / 2);
            self.voxel(column.level, at, column.ground[x + z * BRICK_SIZE], 1.0)
        })
    }

    /// Fills a brick that lies entirely in rock. Most bricks do, so this takes shortcuts.
    fn fill_deep(&self, grounds: &Grounds, column: &Column, low: i32, cave: &CaveField) -> Voxels {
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
        // The rock shows in cave walls, and where the brick is bared.
        let has_wall = || cave.iter().any(|c| *c < CAVE_RADIUS * CRYSTAL_REACH);
        let shows_rock =
            self.is_bared(grounds, column, low) || has_wall() && !self.is_stone_below(column);
        let mut voxels = if shows_rock {
            self.bedrock(column, low)
        } else {
            [STONE; _]
        };
        for (i, material) in voxels.iter_mut().enumerate() {
            if cave[i] < CAVE_RADIUS {
                *material = hollow[i / BRICK_SIZE % BRICK_SIZE];
            }
        }
        // The noise takes time and changes slowly. Where it is low in the middle of 2³ voxels, it is
        // high enough in none of them.
        let size = CRYSTAL_SIZE * f64::from(self.scale.fine());
        let away = (0.75f64.sqrt() * f64::from(voxel) / size) as f32;
        let lowest = self.crystal_noise - away * STEEPEST;
        let is_wall = |i: &usize| (CAVE_RADIUS..CAVE_RADIUS * CRYSTAL_REACH).contains(&cave[*i]);
        let corner = [column.x, low, column.z];
        for block in 0..(BRICK_SIZE / 2).pow(3) {
            let first = [block % 4, block / 4 % 4, block / 16].map(|c| c * 2);
            let place = |i: usize| [i & 1, i >> 1 & 1, i >> 2];
            let index = |i: usize| {
                let [x, y, z] = place(i);
                voxel_index(first[0] + x, first[1] + y, first[2] + z)
            };
            if !(0..8).any(|i| is_wall(&index(i))) {
                continue;
            }
            // Of the first voxel.
            let at: [i32; 3] =
                std::array::from_fn(|a| corner[a] + first[a] as i32 * voxel + voxel / 2);
            let middle = at.map(|c| f64::from(c) + f64::from(voxel) * 0.5);
            if self.crystal_noise(middle) < lowest {
                continue;
            }
            for i in (0..8).filter(|i| is_wall(&index(*i))) {
                let by = place(i);
                let at = std::array::from_fn(|a| f64::from(at[a] + by[a] as i32 * voxel));
                if self.crystal_noise(at) > self.crystal_noise {
                    voxels[index(i)] = CRYSTAL;
                }
            }
        }
        voxels
    }

    fn crystal_noise(&self, at: [f64; 3]) -> f32 {
        let [x, y, z] = at.map(|c| c / (CRYSTAL_SIZE * f64::from(self.scale.fine())));
        perlin(self.seed ^ 0xC275, x, y, z)
    }

    fn fill(
        &self,
        grounds: &Grounds,
        column: &Column,
        low: i32,
        (trees, landmarks): (&[&Tree], &[Landmark]),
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
                        let found = landmarks.iter().map(|mark| mark.voxel(column.level, at));
                        material = found.into_iter().find(|m| *m != AIR).unwrap_or(AIR);
                    }
                    voxels[voxel_index(x, y, z)] = material;
                }
            }
        }
        let corner = [column.x, low, column.z].map(|c| c >> column.level);
        for tree in trees {
            tree.stamp(&self.library, column.level, corner, &mut voxels);
        }
        self.add_plants(grounds, column, low, cave, &mut voxels);
        voxels
    }

    // `fill` spends most of its time here. With a second caller, it is no longer inlined by itself.
    #[inline(always)]
    fn voxel(&self, level: usize, [x, y, z]: [i32; 3], ground: Ground, cave: f32) -> u16 {
        let depth = ground.height - y;
        let biome = &self.biomes[ground.biome as usize];
        if depth <= 0 {
            // The first voxel above the ground.
            if level == self.sizes.tree_levels && depth > -(1 << level) {
                let crown = self.crown(level, x, z, &ground);
                if crown != AIR {
                    return crown;
                }
            }
            return if self.settings.water {
                above_ground(level, y, ground)
            } else {
                AIR
            };
        }
        // Keep the beds of lakes closed, and the ground without entrances.
        let covered = !ground.entrance || ground.height <= SEA_LEVEL + self.scale.size(6);
        if cave < CAVE_RADIUS && !(covered && depth < self.sizes.cave_cover) {
            return if y < self.sizes.lava_level { LAVA } else { AIR };
        }
        let is_wall = cave < CAVE_RADIUS * CRYSTAL_REACH && depth > self.sizes.cave_cover;
        if is_wall && self.crystal_noise([x, y, z].map(f64::from)) > self.crystal_noise {
            return CRYSTAL;
        }
        // The topmost voxel shows what is on the surface, however far down its middle is. So does
        // the one below, or coarse steps in the ground would have walls of bare rock.
        let on_top = level > 0 && depth <= 2 << level;
        match depth {
            // The bed itself stays visible through the water.
            _ if self.settings.water
                && on_top
                && ground.height < SEA_LEVEL
                && y + (1 << level) >= SEA_LEVEL =>
            {
                if ground.snowy {
                    ICE
                } else {
                    WATER
                }
            }
            _ if ground.steep => self.rock(&ground, y as f32),
            _ if ground.snowy && (on_top || depth <= self.scale.size(4)) => ground.top,
            _ if ground.sand && (on_top || depth <= self.scale.size(12)) => ground.top,
            _ if on_top && level >= self.sizes.tree_levels => {
                self.distant_ground(level, x, z, &ground)
            }
            _ if on_top || depth <= self.scale.size(3) => ground.top,
            _ if depth <= self.scale.size(18) => biome.soil,
            _ => biome.rock,
        }
    }

    /// Ground with stand-ins for trees, where voxels are bigger than they are.
    fn distant_ground(&self, level: usize, x: i32, z: i32, ground: &Ground) -> u16 {
        let leaf = self.forest_at(level, x, z, ground.biome);
        leaf.map_or(ground.top, |i| {
            let canopy = &self.canopies[ground.biome as usize];
            canopy[i * canopy.len() / 256]
        })
    }

    /// The tree top that stands on the ground of a column, or air. The ground under it has the color
    /// of its leaves, unless it is snowy and stays plain.
    fn crown(&self, level: usize, x: i32, z: i32, ground: &Ground) -> u16 {
        // Where trees can stand, see `place_for_tree`.
        if ground.steep || ground.sand || ground.height <= SEA_LEVEL + 5 {
            return AIR;
        }
        let leaf = self.forest_at(level, x, z, ground.biome);
        leaf.map_or(AIR, |i| {
            let crowns = &self.crowns[ground.biome as usize];
            crowns[i * crowns.len() / 256]
        })
    }

    /// Whether a column of a level without trees looks like forest, and if so, a number below 256 for
    /// the kind of its leaves. Forests have the same clearings and edges as where trees stand.
    fn forest_at(&self, level: usize, x: i32, z: i32, biome: u8) -> Option<usize> {
        let h = hash(self.seed ^ 0xF03E, x >> level, 0, z >> level);
        let density = self.tree_density(&self.biomes[biome as usize], x, z);
        let most = if level == self.sizes.tree_levels {
            CROWN_COVER
        } else {
            TREE_COVER
        };
        let cover = density.min(1.0) * most;
        let is_forest = ((h >> 8 & 0xFFFF) as f32 / 65536.0) < cover;
        is_forest.then_some((h >> 24) as usize)
    }

    /// Looks for plants that reach into the column of bricks with this corner.
    fn plants(
        &self,
        grounds: &Grounds,
        [x, z]: [i32; 2],
        trees: &[Tree],
        landmarks: &[Landmark],
    ) -> Vec<Plant> {
        let spacing = brick_plants::spacing(self.scale);
        let width = SIZE << grounds.level;
        let squares =
            |from: i32| from.div_euclid(spacing) - 1..=(from + width - 1).div_euclid(spacing);
        let squares = squares(z).flat_map(|z| squares(x).map(move |x| [x, z]));
        let mut plants: Vec<Plant> = squares
            .filter_map(|square| self.plant(grounds, square, trees, landmarks))
            .collect();
        // Where plants meet, the smallest one wins. It would be hidden otherwise.
        plants.sort_by_key(|plant| {
            let footprint = self.footprints.get(plant.shape, &plant.look);
            (footprint.count, plant.square)
        });
        plants
    }

    /// The plant in one square of the land, if there is one.
    fn plant(
        &self,
        grounds: &Grounds,
        square: [i32; 2],
        trees: &[Tree],
        landmarks: &[Landmark],
    ) -> Option<Plant> {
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
        // Without water there is nothing for water plants to float on.
        if habitat == Habitat::Water && !self.settings.water {
            return None;
        }
        let biome = &self.biomes[ground.biome as usize];
        // Only plants that belong there poke through snow.
        if ground.snowy && (biome.ground != SNOW || habitat == Habitat::Water) {
            return None;
        }
        let shape = self.plant_shape(biome, habitat, [x, z], h)?;

        // The first voxel above the ground. See `voxel`.
        let level = grounds.level;
        let water = self.settings.water;
        let base = surface_of(level, ground, water);
        let footprint = self.footprints.get(shape, &look);
        let start = look.start(self.scale);
        for (dz, row) in footprint.roots.iter().enumerate() {
            for dx in (0..16).filter(|dx| row >> dx & 1 != 0) {
                let at = [corner[0] + start[0] + dx, corner[1] + start[1] + dz as i32];
                let step = surface_of(level, grounds.at(self, at[0], at[1]), water) - base;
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
        let in_tree = |tree: &Tree| tree.voxel(&self.library, level, [x, base + middle, z]) != AIR;
        let in_landmark = |mark: &Landmark| mark.voxel(level, [x, base + middle, z]) != AIR;
        if trees.iter().any(in_tree) || landmarks.iter().any(in_landmark) {
            return None;
        }
        // Blades only have the colors of pure ground, so those of both kinds stand side by side.
        let (first, second, step) = unmix(ground.top);
        let is_second = (h >> 4 & 0xF) as u8 * MIX_STEPS < step * 16;
        Some(Plant {
            square,
            look,
            base,
            shape,
            ground: if is_second { second } else { first },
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
                    bits >> dx & 1 != 0 && {
                        let ground = grounds.at(self, x, first_z + row as i32);
                        surface_of(level, ground, self.settings.water) < plant.base
                    }
                });
                let bits = lower.fold(0, |bits, dx| bits | 1 << dx);
                put(row, bits, plant.base - voxel, 0);
            }
        }
    }

    /// The noises of the cave field at the corners of a brick, or `None` where no part of it is
    /// close enough to a tunnel for caves or crystals. The noises are smooth enough to blend.
    fn sample_cave(&self, column: &Column, low: i32) -> Option<CaveCorners> {
        if self.settings.caves <= 0.0 {
            return None;
        }
        let span = SIZE << column.level;
        let corners: CaveCorners = std::array::from_fn(|i| {
            let i = i as i32;
            self.cave_noise([
                column.x + (i & 1) * span,
                low + (i >> 1 & 1) * span,
                column.z + (i >> 2) * span,
            ])
        });
        // Blended, each noise stays between its values at the corners. Where one of them is far
        // from zero at all corners, it is everywhere in between.
        let reach = (CAVE_RADIUS * CRYSTAL_REACH * self.settings.caves).sqrt();
        let far = |n: usize| {
            corners.iter().all(|c| c[n] > reach) || corners.iter().all(|c| c[n] < -reach)
        };
        (!far(0) && !far(1)).then_some(corners)
    }
}

/// The number of the group that a biome belongs to.
fn group_of(climate: &Climate) -> usize {
    match climate.weird_step() {
        0 => usize::from(climate.magic > 0.5),
        step => 1 + step,
    }
}

/// How much each group of biomes has of a place. One step of weirdness turns into the next halfway
/// between them, over `blend` to both sides.
#[inline]
fn group_parts(magic: f32, weirdness: f32, blend: f32) -> [f32; GROUPS] {
    let mut parts = [0.0; GROUPS];
    if weirdness < 0.375 - blend {
        // Nearly everywhere.
        (parts[0], parts[1]) = (1.0 - magic, magic);
        return parts;
    }
    let past = |step: usize| {
        let middle = (step as f32 + 0.5) / 4.0;
        smoothstep(middle - blend, middle + blend, weirdness)
    };
    let usual = 1.0 - past(1);
    (parts[0], parts[1]) = (usual * (1.0 - magic), usual * magic);
    for step in 1..=GROUPS - 2 {
        let next = if step < GROUPS - 2 {
            past(step + 1)
        } else {
            0.0
        };
        parts[1 + step] = (past(step) - next).max(0.0);
    }
    parts
}

/// The colors of the leaves in a biome, each as often as fits its share.
fn canopy(biome: &Biome, trees: &[Kind]) -> Vec<Voxel> {
    let parts = canopy_parts(biome, trees).into_iter();
    let mut canopy: Vec<Voxel> = parts.flat_map(|(_, leaves)| leaves).collect();
    if canopy.is_empty() {
        canopy.push(biome.ground);
    }
    canopy
}

/// For each color of leaves of each kind in a biome, the kind and its entries in [`canopy`].
fn canopy_parts(biome: &Biome, trees: &[Kind]) -> Vec<(usize, Vec<Voxel>)> {
    const COLORS: f32 = 32.0;
    let all: f32 = biome.kinds.iter().map(|(_, share)| share).sum();
    let mut parts = Vec::new();
    for (kind, share) in &biome.kinds {
        let leaves = &trees[*kind].leaves;
        for [main, light] in leaves {
            let count = (share / all * COLORS / leaves.len() as f32).round() as usize;
            // Seen from above, most of them are in the sun.
            let colors = (0..count).map(|i| if i % 2 == 0 { *light } else { *main });
            parts.push((*kind, colors.collect()));
        }
    }
    parts
}

/// Like [`canopy`], with the same kind at the same place, but of single tree tops: what lies on top
/// of its leaves where the sun would shine on them, and air if no kind has leaves.
fn crowns(biome: &Biome, trees: &[Kind]) -> Vec<Voxel> {
    let mut crowns = Vec::new();
    for (kind, leaves) in canopy_parts(biome, trees) {
        let (cover, share) = trees[kind].cover;
        let covered = (leaves.len() as f32 * share).round() as usize;
        let tops = leaves.iter().enumerate();
        crowns.extend(tops.map(|(i, leaf)| if i < covered { cover } else { *leaf }));
    }
    if crowns.is_empty() {
        crowns.push(AIR);
    }
    crowns
}

/// Shares of four neighboring points in a smooth curve through the middle two, `t` of the way from
/// the second to the third.
fn curve_weights(t: f32) -> [f32; 4] {
    let [t2, t3] = [t * t, t * t * t];
    [
        (-t + 2.0 * t2 - t3) * 0.5,
        (2.0 - 5.0 * t2 + 3.0 * t3) * 0.5,
        (t + 4.0 * t2 - 3.0 * t3) * 0.5,
        (t3 - t2) * 0.5,
    ]
}

/// Height of the first voxel above the ground, or above the sea where there is `water`.
fn surface_of(level: usize, ground: Ground, water: bool) -> i32 {
    let voxel = 1 << level;
    let height = if water {
        ground.height.max(SEA_LEVEL)
    } else {
        ground.height
    };
    (height - voxel / 2 + voxel - 1).div_euclid(voxel) * voxel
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

/// The squares of a grid that come within `reach` of the land between two corners.
fn squares_around(
    from: [i32; 2],
    to: [i32; 2],
    reach: i32,
    spacing: i32,
) -> impl Iterator<Item = [i32; 2]> {
    let range =
        move |a: usize| (from[a] - reach).div_euclid(spacing)..=(to[a] + reach).div_euclid(spacing);
    range(1).flat_map(move |z| range(0).map(move |x| [x, z]))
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

/// Both noises of the cave field at the corners of a brick: x changes first, then y, then z.
type CaveCorners = [[f32; 2]; 8];

/// Blends the noises between the corners of a brick, at the middle of each voxel. Layers below
/// `floor` have no caves.
fn interpolate(corners: &CaveCorners, caves: f32, floor: usize) -> CaveField {
    let lerp =
        |a: [f32; 2], b: [f32; 2], t: f32| [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
    let at = |i: usize| (i as f32 + 0.5) / BRICK_SIZE as f32;
    let mut field = [1.0; _];
    for (z, plane) in field.as_chunks_mut::<64>().0.iter_mut().enumerate() {
        let edges: [[f32; 2]; 4] = std::array::from_fn(|k| lerp(corners[k], corners[k + 4], at(z)));
        for (y, row) in plane
            .as_chunks_mut::<8>()
            .0
            .iter_mut()
            .enumerate()
            .skip(floor)
        {
            let left = lerp(edges[0], edges[2], at(y));
            let right = lerp(edges[1], edges[3], at(y));
            for (x, value) in row.iter_mut().enumerate() {
                let [a, b] = lerp(left, right, at(x));
                *value = (a * a + b * b) / caves;
            }
        }
    }
    field
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn forests_have_tree_tops_in_the_first_ring_without_trees() {
        let terrain = Terrain::with_seed(1);
        let level = terrain.sizes.tree_levels;
        let voxel = 1 << level;
        let tops = |name: &str, level: usize, steep: bool| {
            let biomes = terrain.biomes();
            let biome = biomes.iter().position(|biome| biome.name == name);
            let ground = Ground {
                height: 100 * voxel,
                biome: biome.expect("the biome comes with the game") as u8,
                steep,
                snowy: false,
                entrance: false,
                sand: false,
                top: STONE,
                rocks: [0; 2],
                rock_share: 0,
            };
            let above = ground.height + voxel / 2;
            let columns = (0..10_000).map(|i| [i % 100, i / 100].map(|c| c * voxel * 7));
            columns
                .filter(|&[x, z]| terrain.voxel(level, [x, above, z], ground, 1.0) != AIR)
                .inspect(|&[x, z]| {
                    let below = terrain.voxel(level, [x, above - voxel, z], ground, 1.0);
                    assert_ne!(below, STONE, "a tree top on bare ground");
                })
                .count()
        };
        let forest = tops("Wald", level, false);
        assert!((2000..5000).contains(&forest), "{forest}");
        assert!(tops("Wiese", level, false) < forest / 3);
        assert_eq!(tops("Wald", level, true), 0);
        assert_eq!(tops("Wald", level + 1, false), 0);
    }

    #[test]
    fn every_biome_can_be_found() {
        for seed in 1..=8 {
            let terrain = Terrain::with_seed(seed);
            for (i, biome) in terrain.biomes().iter().enumerate() {
                let spot = terrain.find_spot([0, 0], Some(i));
                let [x, z] = spot.unwrap_or_else(|| panic!("no {} in world {seed}", biome.name));
                assert_eq!(terrain.biome_at(x, z).name, biome.name);
                assert!(terrain.height(x, z) > 0);
                // Biomes whose climates are too much alike only exist as a mix.
                let unmixed = terrain.find_unmixed([0, 0], i);
                assert!(unmixed.is_some(), "{} is never alone in {seed}", biome.name);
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
    fn without_water_no_place_is_water() {
        let (biomes, trees) = included();
        let settings = WorldSettings {
            seed: 1,
            water: false,
            ..WorldSettings::default()
        };
        let dry = Terrain::new(settings, biomes, &trees);
        let wet = Terrain::with_seed(1);
        let mut found = [0; 3];
        for i in 0..20_000 {
            let [x, z] = [(i % 141 - 70) * 997, (i / 141 - 70) * 997];
            let with = wet.site(x, z, 0.0);
            if let Some(kind) = with.water {
                found[kind as usize] += 1;
            }
            // Nothing else is different.
            let expected = Site {
                water: None,
                ..with
            };
            assert_eq!(dry.site(x, z, 0.0), expected, "at {x} {z}");
        }
        assert!(found.iter().all(|&count| count > 0), "{found:?}");
    }

    /// Down to the sea floor and below it, a plant stands on the first voxel of air.
    #[test]
    fn dry_plants_stand_on_the_ground() {
        let terrain = Terrain::with_seed(1);
        let mut ground = Grounds::new(&terrain, 0, [0, 0], 1).column(&terrain, [0, 0])[0];
        for (level, height) in [(0, -1), (0, -40), (0, 7), (3, -20)] {
            ground.height = height;
            let base = surface_of(level, ground, false);
            let middle = (1 << level) / 2;
            assert!(
                base + middle >= height,
                "{level} {height}: {base} is in the ground"
            );
            assert!(
                base - (1 << level) + middle < height,
                "{level} {height}: {base} floats"
            );
        }
        ground.height = -40;
        assert_eq!(surface_of(0, ground, true), SEA_LEVEL);
    }

    /// Where a neighbor is low enough to bare a brick below the soil, it shows the rock of its
    /// biome, and coarse ones the surface on top.
    #[test]
    fn bared_bricks_below_the_soil_show_their_rock() {
        // Steps in the ground, which the land of a new world has few of.
        let (biomes, trees) = included();
        let mut settings = WorldSettings {
            seed: 1,
            ..WorldSettings::default()
        };
        settings.shape.cliffs = 1.0;
        settings.shape.mesas = 1.0;
        let terrain = Terrain::new(settings, biomes, &trees);
        let biomes = terrain.biomes();
        let desert = biomes.iter().position(|b| b.name == "Wüste").unwrap();
        let spot = terrain.find_spot([0, 0], Some(desert)).unwrap();
        for level in [0, 5] {
            let width = SIZE << level;
            let first = spot.map(|c| c.div_euclid(width) - 16);
            let grounds = Grounds::new(&terrain, level, first, 32);
            let mut rocky = 0;
            for x in first[0]..first[0] + 32 {
                for z in first[1]..first[1] + 32 {
                    let column = terrain.column(&grounds, x, z);
                    let y = (column.bottom - terrain.sizes.cave_cover - 1).div_euclid(width) - 1;
                    let Filling::Mixed(voxels) = terrain.deep_brick(&grounds, &column, y * width)
                    else {
                        continue;
                    };
                    rocky += voxels.iter().filter(|v| **v != STONE).count();
                }
            }
            assert!(rocky > 0, "level {level} is all stone");
        }
    }

    /// With caves, a brick below the soil that no cave comes near and no neighbor bares is stone
    /// but for crystals, and takes no room.
    #[test]
    fn unbared_bricks_away_from_caves_stay_stone() {
        let (biomes, trees) = included();
        let settings = WorldSettings {
            seed: 1,
            caves: 1.0,
            ..WorldSettings::default()
        };
        let terrain = Terrain::new(settings, biomes, &trees);
        let biomes = terrain.biomes();
        let desert = biomes.iter().position(|b| b.name == "Wüste").unwrap();
        let spot = terrain.find_spot([0, 0], Some(desert)).unwrap();
        let first = spot.map(|c| c.div_euclid(SIZE) - 8);
        let grounds = Grounds::new(&terrain, 0, first, 16);
        let mut found = 0;
        for x in first[0]..first[0] + 16 {
            for z in first[1]..first[1] + 16 {
                let column = terrain.column(&grounds, x, z);
                let top = (column.bottom - terrain.sizes.cave_cover).div_euclid(SIZE) - 1;
                for y in top - 8..=top {
                    let low = y * SIZE;
                    let Some(corners) = terrain.sample_cave(&column, low) else {
                        continue;
                    };
                    let cave = interpolate(&corners, terrain.settings.caves, 0);
                    if cave.iter().any(|c| *c < CAVE_RADIUS * CRYSTAL_REACH)
                        || terrain.is_bared(&grounds, &column, low)
                    {
                        continue;
                    }
                    let voxels = terrain.fill_deep(&grounds, &column, low, &cave);
                    assert!(voxels.iter().all(|v| *v == STONE), "{x} {y} {z}");
                    found += 1;
                }
            }
        }
        assert!(found > 0);
    }

    /// Large voxels make wide bricks, whose middle says little about their edges.
    #[test]
    fn crystals_grow_in_deep_rock_at_every_voxel_size() {
        for size in [7.5, 20.0] {
            let (biomes, trees) = included();
            let settings = WorldSettings {
                seed: 1,
                caves: 1.0,
                scale: Scale::from_centimeters(size),
                ..WorldSettings::default()
            };
            let terrain = Terrain::new(settings, biomes, &trees);
            let grounds = Grounds::new(&terrain, 0, [-16, -16], 32);
            let mut found = 0;
            for (x, z) in (-16..16).flat_map(|x| (-16..16).map(move |z| (x, z))) {
                let column = terrain.column(&grounds, x, z);
                let top = (column.bottom - terrain.sizes.cave_cover).div_euclid(SIZE) - 1;
                for low in (top - 8..=top).map(|y| y * SIZE) {
                    let Some(corners) = terrain.sample_cave(&column, low) else {
                        continue;
                    };
                    let cave = interpolate(&corners, terrain.settings.caves, 0);
                    let voxels = terrain.fill_deep(&grounds, &column, low, &cave);
                    for (i, voxel) in voxels.iter().enumerate() {
                        let [dx, dy, dz] = [i, i / 8, i / 64].map(|c| c as i32 % SIZE);
                        let at = [column.x + dx, low + dy, column.z + dz];
                        let is_wall = (CAVE_RADIUS..CAVE_RADIUS * CRYSTAL_REACH).contains(&cave[i]);
                        let grows = is_wall
                            && terrain.crystal_noise(at.map(f64::from)) > terrain.crystal_noise;
                        assert_eq!(*voxel == CRYSTAL, grows, "{size} cm at {at:?}");
                        found += usize::from(grows);
                    }
                }
            }
            assert!(found > 0, "no crystals at {size} cm");
        }
    }

    #[test]
    fn mixtures_have_everything_by_its_share() {
        let things = [('a', 0.2), ('b', 0.3), ('c', 0.1), ('b', 0.2), ('d', 0.2)];
        let mut sums = std::collections::HashMap::new();
        for i in 0..1000 {
            let dither = (i as f32 + 0.5) / 1000.0;
            let (first, second, share) = mixture(things.into_iter(), dither).unwrap();
            *sums.entry(first).or_insert(0.0) += (1.0 - share) / 1000.0;
            *sums.entry(second).or_insert(0.0) += share / 1000.0;
        }
        for (thing, share) in [('a', 0.2), ('b', 0.5), ('c', 0.1), ('d', 0.2)] {
            assert!(
                (sums[&thing] - share).abs() < 0.01,
                "{thing}: {}",
                sums[&thing]
            );
        }
        assert_eq!(
            mixture([('a', 0.3)].into_iter(), 0.9),
            Some(('a', 'a', 0.0))
        );
        assert_eq!(mixture(std::iter::empty::<(char, f32)>(), 0.5), None);
    }

    /// A cold place at sea. The climate changes so slowly there that a little noise is enough to
    /// break the ice up into thousands of pieces.
    #[test]
    fn ice_is_a_closed_sheet() {
        let terrain = Terrain::with_seed(1);
        let (level, side) = (2, 128);
        let middle = [-480.0, 600.0].map(|meters| (meters / terrain.scale.meters()) as i32);
        let first = middle.map(|c| (c >> level) / SIZE - side / 2);
        let spots = terrain.overview(level, first, side);
        let row = (side * SIZE) as usize;
        let ice = spots.iter().filter(|spot| spot.top == ICE).count();
        let edges = spots
            .chunks(row)
            .flat_map(|row| row.windows(2))
            .filter(|pair| pair.iter().all(|spot| spot.is_wet) && pair[0].top != pair[1].top)
            .count();
        println!("{ice} of ice, {edges} edges in {row} rows");
        assert!(ice > spots.len() / 50);
        assert!(edges < 4 * row, "{edges} edges");
    }

    #[test]
    fn moods_change_gradually() {
        let terrain = Terrain::with_seed(1);
        for i in 0..4000 {
            let [a, b] = [i, i + 1].map(|i| terrain.mood_at(i * 3, i * 2));
            assert!((a.haze - b.haze).abs() < 0.15, "{} to {}", a.haze, b.haze);
            assert!((a.sky[3] - b.sky[3]).abs() < 0.03);
        }
        // But there is more than one.
        let haze = (0..400).map(|i| terrain.mood_at(i % 20 * 4000, i / 20 * 4000).haze);
        let (low, high) = haze.fold((f32::MAX, f32::MIN), |(low, high), haze| {
            (low.min(haze), high.max(haze))
        });
        println!("haze from {low} to {high}");
        assert!(high - low > 0.2, "{low} to {high}");
    }

    #[test]
    fn forests_with_leaves_have_tree_tops_at_every_voxel_size() {
        let (biomes, trees) = included();
        for size in [2.5, 5.0, 7.5, 10.0, 12.5, 15.0, 20.0] {
            let settings = WorldSettings {
                scale: Scale::from_centimeters(size),
                ..WorldSettings::default()
            };
            let terrain = Terrain::new(settings, biomes.clone(), &trees);
            for (biome, crowns) in biomes.iter().zip(&terrain.crowns) {
                let has_leaves = |&(kind, _): &(usize, f32)| !trees[kind].leaves.is_empty();
                if biome.kinds.iter().any(has_leaves) {
                    assert!(!crowns.contains(&AIR), "{size} cm: {}", biome.name);
                }
            }
        }
    }
}
