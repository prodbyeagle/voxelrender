//! Hills, mountains, beaches, lakes, caves with crystals and lava, trees and flowers.
//!
//! Positions are in world voxels. Every function can produce the world at any level of detail,
//! where a voxel is `1 << level` world voxels wide.

use crate::noise::{fbm, hash, perlin};
use bs_world::{BRICK_SIZE, Voxels, materials::*, voxel_index};
use std::collections::HashMap;

const SIZE: i32 = BRICK_SIZE as i32;
const SEA_LEVEL: i32 = 76;
const LAVA_LEVEL: i32 = 16;
const SNOW_LINE: i32 = 2600;
/// Trees stand on a jittered grid with cells this wide. No tree reaches past a neighboring cell.
const TREE_SPACING: i32 = 96;
const TREE_MAX_RADIUS: i32 = 44;
/// Levels with actual trees. Further away they are smaller than a voxel, and the ground is
/// speckled in their color instead.
const TREE_LEVELS: usize = 7;
/// Share of the ground that looks like forest from a distance, out of 256. More than trees cover
/// when seen from above, because from the side they hide the ground behind them.
const TREE_COVER: u32 = 105;
/// Levels where voxels are small enough to show trunks.
const TRUNK_LEVELS: usize = 4;
/// Levels with caves. Further away nobody can look into them.
const CAVE_LEVELS: usize = 3;
/// The tallest thing that grows on plain ground.
const PLANT_HEIGHT: i32 = 4;
/// Cave walls are where the cave field crosses this value.
const CAVE_RADIUS: f32 = 0.022;
/// Crystals grow in rock where the field is below this multiple of the radius...
const CRYSTAL_REACH: f32 = 1.35;
/// ...and another noise is above this.
const CRYSTAL_NOISE: f32 = 0.52;

pub struct Terrain {
    seed: u32,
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
    trees: Vec<Tree>,
}

#[derive(Clone, Copy)]
struct Ground {
    height: i32,
    steep: bool,
}

#[derive(Clone, Copy)]
struct Tree {
    x: i32,
    base: i32,
    z: i32,
    trunk: i32,
    radius: i32,
    leaves: u16,
}

/// Remembers trees, as every column near one needs it. One per thread.
#[derive(Default)]
pub struct TreeCache(HashMap<(i32, i32), Option<Tree>>);

impl Terrain {
    pub fn new(seed: u32) -> Self {
        Self { seed }
    }

    /// Ground height, leaving out features smaller than `detail`.
    fn surface(&self, x: i32, z: i32, detail: f64) -> f32 {
        let (x, z) = (f64::from(x), f64::from(z));
        let hills = fbm(self.seed, x, z, 420.0, 6, detail);
        let ridges = 1.0 - fbm(self.seed ^ 0x51D6, x, z, 700.0, 4, detail).abs() * 2.0;
        let lowland = 98.0 + hills * 78.0 + ridges.max(0.0).powi(3) * 46.0;

        // Mountains rise only in some regions, and gently at their edges.
        let region = fbm(self.seed ^ 0x3A7C, x, z, 45_000.0, 3, detail) * 2.4 - 0.12;
        let rise = region.clamp(0.0, 1.0);
        if rise == 0.0 {
            return lowland;
        }
        let rise = rise * rise * (3.0 - 2.0 * rise);
        let peaks = 1.0 - fbm(self.seed ^ 0x9EA4, x, z, 11_000.0, 8, detail).abs() * 1.7;
        lowland + rise * (700.0 + 5200.0 * peaks.max(0.0).powi(2))
    }

    /// Height of the topmost ground voxel plus one, at full detail.
    pub fn height(&self, x: i32, z: i32) -> i32 {
        self.surface(x, z, 0.0) as i32
    }

    /// Whether a spot at full detail is dry, flat and covered in grass.
    pub fn is_meadow(&self, x: i32, z: i32) -> bool {
        let height = self.height(x, z);
        let flat = (self.height(x + 4, z) - height).abs() + (self.height(x, z + 4) - height).abs();
        flat <= 3
            && (SEA_LEVEL + 8..SNOW_LINE / 2).contains(&height)
            && !self.carved(x, height - 8, z)
            && !self.trees_near(x, z, TREE_SPACING)
    }

    fn trees_near(&self, x: i32, z: i32, distance: i32) -> bool {
        let cells = |at: i32| {
            (at - distance).div_euclid(TREE_SPACING)..=(at + distance).div_euclid(TREE_SPACING)
        };
        cells(z)
            .flat_map(|cell_z| cells(x).map(move |cell_x| (cell_x, cell_z)))
            .filter_map(|(cell_x, cell_z)| self.tree(cell_x, cell_z))
            .any(|tree| (tree.x - x).abs().max((tree.z - z).abs()) < distance)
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
        // Sample in the middle of voxels, with one more row to measure slopes.
        let heights: [f32; EDGE * EDGE] = std::array::from_fn(|i| {
            let (dx, dz) = ((i % EDGE) as i32, (i / EDGE) as i32);
            let middle = voxel / 2;
            self.surface(
                x + dx * voxel + middle,
                z + dz * voxel + middle,
                f64::from(voxel) * 2.0,
            )
        });
        let ground: [Ground; _] = std::array::from_fn(|i| {
            let i = i % BRICK_SIZE + i / BRICK_SIZE * EDGE;
            let dx = heights[i + 1] - heights[i];
            let dz = heights[i + EDGE] - heights[i];
            let slope = (dx * dx + dz * dz).sqrt() / voxel as f32;
            Ground {
                height: heights[i] as i32,
                steep: slope > 0.78,
            }
        });
        let bottom = ground.iter().map(|g| g.height).min().unwrap_or(0);
        let highest = ground.iter().map(|g| g.height).max().unwrap_or(0);

        let mut trees = Vec::new();
        if level < TREE_LEVELS {
            let cell = |at: i32| at.div_euclid(TREE_SPACING);
            for cell_z in cell(z - TREE_SPACING)..=cell(z + width + TREE_SPACING) {
                for cell_x in cell(x - TREE_SPACING)..=cell(x + width + TREE_SPACING) {
                    let near = |tree: &Tree| {
                        (x - tree.radius..=x + width + tree.radius).contains(&tree.x)
                            && (z - tree.radius..=z + width + tree.radius).contains(&tree.z)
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
        let top = trees
            .iter()
            .map(|tree| tree.base + tree.trunk + tree.radius)
            .fold(ground_top, i32::max);
        Column {
            level,
            x,
            z,
            ground,
            bottom,
            ground_top: ground_top + voxel,
            top: top + voxel,
            trees,
        }
    }

    fn tree(&self, cell_x: i32, cell_z: i32) -> Option<Tree> {
        let h = hash(self.seed ^ 0x7EEE, cell_x, 0, cell_z);
        if h >> 16 & 7 >= 5 {
            return None;
        }
        let jitter = |bits: u32| (bits & 0xFF) as i32 * (TREE_SPACING - 8) / 256;
        let x = cell_x * TREE_SPACING + jitter(h);
        let z = cell_z * TREE_SPACING + jitter(h >> 8);
        let base = self.height(x, z);
        let grows = (SEA_LEVEL + 7..SNOW_LINE - 400).contains(&base)
            && !self.carved(x, base - 4, z)
            && (self.height(x + 8, z) - base).abs() < 9
            && (self.height(x, z + 8) - base).abs() < 9;
        grows.then_some(Tree {
            x,
            base,
            z,
            trunk: 44 + (h >> 19 & 31) as i32,
            radius: TREE_MAX_RADIUS - 18 + (h >> 24 & 15) as i32,
            leaves: if h >> 28 < 4 { BLOSSOM } else { LEAVES },
        })
    }

    /// Distance from the center line of the nearest tunnel, in noise units. Tunnels run where two
    /// independent noise fields are both close to zero.
    fn cave_field(&self, x: i32, y: i32, z: i32) -> f32 {
        if y < 0 {
            return 1.0;
        }
        let [x, y, z] = [
            f64::from(x) / 150.0,
            f64::from(y) / 95.0,
            f64::from(z) / 150.0,
        ];
        let a = perlin(self.seed ^ 0xCA5E, x, y, z);
        let b = perlin(self.seed ^ 0x0CA5, x, y, z);
        a * a + b * b
    }

    fn carved(&self, x: i32, y: i32, z: i32) -> bool {
        self.cave_field(x, y, z) < CAVE_RADIUS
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
                && tree.base + tree.trunk + tree.radius >= low
                && overlaps(tree.x, column.x)
                && overlaps(tree.z, column.z)
        };
        let has_trees = column.trees.iter().any(|tree| reaches(&tree));
        if low >= column.ground_top && !has_trees {
            return None;
        }
        let trees: &[Tree] = if has_trees { &column.trees } else { &[] };

        // Crystals start this deep, and soil ends well above it.
        let deep = high < column.bottom - 24;
        let has_caves = column.level < CAVE_LEVELS && low < column.top && high > 0;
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
                        material = self.tree_voxel(column.level, trees, at);
                    }
                    voxels[voxel_index(x, y, z)] = material;
                }
            }
        }
        voxels
    }

    fn voxel(&self, level: usize, [x, y, z]: [i32; 3], ground: Ground, cave: f32) -> u16 {
        let depth = ground.height - y;
        if depth <= 0 {
            return self.above_ground(level, [x, y, z], ground, cave);
        }
        // Keep the beds of lakes closed.
        let sealed = ground.height <= SEA_LEVEL + 8 && depth < 14;
        if cave < CAVE_RADIUS && !sealed {
            return if y < LAVA_LEVEL { LAVA } else { AIR };
        }
        let is_wall = cave < CAVE_RADIUS * CRYSTAL_REACH && depth > 24;
        if is_wall && self.crystal_noise([x, y, z]) > CRYSTAL_NOISE {
            return CRYSTAL;
        }
        // The topmost voxel shows what is on the surface, however far down its middle is. So does
        // the one below, or coarse steps in the ground would have walls of bare rock.
        let on_top = level > 0 && depth <= 2 << level;
        match depth {
            _ if on_top && ground.height < SEA_LEVEL => WATER,
            _ if ground.steep => STONE,
            _ if (on_top || depth <= 3) && self.is_snowy(x, z, ground) => SNOW,
            _ if ground.height <= SEA_LEVEL + 4 && (on_top || depth <= 12) => SAND,
            _ if on_top && level >= TREE_LEVELS => self.distant_forest(level, x, z, ground),
            _ if on_top || depth <= 3 => GRASS,
            ..=16 => DIRT,
            _ => STONE,
        }
    }

    fn is_snowy(&self, x: i32, z: i32, ground: Ground) -> bool {
        // The line is a bit uneven.
        let uneven = || (hash(self.seed, x >> 4, 0, z >> 4) & 127) as i32;
        ground.height > SNOW_LINE && ground.height > SNOW_LINE + uneven()
    }

    /// Stands in for trees where voxels are bigger than they are.
    fn distant_forest(&self, level: usize, x: i32, z: i32, ground: Ground) -> u16 {
        let h = hash(self.seed ^ 0xF03E, x >> level, 0, z >> level);
        let wooded = (SEA_LEVEL + 7..SNOW_LINE - 400).contains(&ground.height);
        match h >> 8 & 0xFF {
            share if !wooded || share >= TREE_COVER => GRASS,
            share if share < TREE_COVER / 8 => BLOSSOM,
            // Darker than leaves, as it also stands for the shade between them.
            _ => FOREST,
        }
    }

    fn above_ground(&self, level: usize, [x, y, z]: [i32; 3], ground: Ground, cave: f32) -> u16 {
        if y < SEA_LEVEL {
            return WATER;
        }
        // Nothing grows on rock, on sand, in snow, or over a cave mouth.
        let bare = ground.steep || ground.height <= SEA_LEVEL + 4 || ground.height > SNOW_LINE;
        if level > 0 || bare || cave < CAVE_RADIUS * 1.1 {
            return AIR;
        }
        let h = hash(self.seed ^ 0xF10E, x, 0, z);
        let above = y - ground.height;
        match h % 400 {
            0 if above < PLANT_HEIGHT - 1 => GRASS,
            0 if above == PLANT_HEIGHT - 1 => FLOWER,
            1..16 if above <= (h >> 16 & 1) as i32 => GRASS,
            _ => AIR,
        }
    }

    fn tree_voxel(&self, level: usize, trees: &[Tree], [x, y, z]: [i32; 3]) -> u16 {
        // Keep trunks visible where voxels are a bit wider than they are.
        let half = (1 << level) / 2;
        for tree in trees {
            let (dx, dy, dz) = (x - tree.x, y - tree.base, z - tree.z);
            let flat = dx * dx + dz * dz;
            // The trunk starts below ground so that slopes do not expose its underside.
            let trunk = (10 + (12 - dy).max(0)).max(half * half);
            if level < TRUNK_LEVELS && (-8..tree.trunk).contains(&dy) && flat <= trunk {
                return WOOD;
            }
            let crown_y = (dy - tree.trunk) * 4 / 3;
            let distance = (flat + crown_y * crown_y) as f32 / (tree.radius * tree.radius) as f32;
            if distance < 1.0 {
                let [nx, ny, nz] = [x, y, z].map(|c| f64::from(c) / 11.0);
                // Clumps and holes blur into their average at a distance.
                let clumps = if level < 3 {
                    perlin(self.seed ^ 0x1EAF, nx, ny, nz)
                } else {
                    0.0
                };
                let holes = match level {
                    0 => (hash(self.seed, x, y, z) & 0xFF) as f32 / 256.0,
                    _ => 0.5,
                };
                if clumps + holes * 0.35 > distance * 0.9 - 0.15 {
                    return tree.leaves;
                }
            }
        }
        AIR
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
