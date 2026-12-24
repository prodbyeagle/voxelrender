//! What the land looks like from above, for maps: one [`Spot`] for every voxel of some level of
//! detail, without building any voxels.

use crate::landmarks::layer;
use crate::noise::hash;
use crate::terrain::{Grounds, Terrain};
use crate::{Biome, TreeKind};
use brick_world::{
    BRICK_SIZE, Voxel,
    materials::{AIR, ICE, SNOW, WATER},
};

const SIZE: i32 = BRICK_SIZE as i32;
/// Share of the ground that trees cover where they stand as close as possible, seen from above.
const COVER: f32 = 0.72;
/// Stand-ins for trees are this much lower. A forest seen from afar is a cover with an even top, and
/// not a field of towers.
const FLAT: f32 = 0.42;

/// What there is in one column of voxels. Heights are in world voxels, and the sea is at 0.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spot {
    /// Of the ground, or of the bed where there is water.
    pub height: i32,
    /// Whether there is water above the ground.
    pub is_wet: bool,
    /// What one sees from above, without trees. Water or ice where it is wet.
    pub top: Voxel,
    /// What lies below that, and further down.
    pub soil: Voxel,
    pub rock: Voxel,
    pub crown: Option<Crown>,
}

/// Something that stands on the ground, such as a tree or an arch. In voxels above the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Crown {
    /// Where it stands, seen from the ground here. All parts of a tree have the same foot, also on
    /// a slope.
    pub foot: [i32; 3],
    /// Below this, there is only the trunk, if there is one in this column.
    pub low: i32,
    pub high: i32,
    pub material: Voxel,
    /// `AIR` where one can walk underneath.
    pub trunk: Voxel,
}

impl Terrain {
    /// The land seen from above, row by row from north to south. `first` counts columns of bricks
    /// of a level of detail, 8 spots wide each, and the square is `side` of them wide.
    pub fn overview(&self, level: usize, first: [i32; 2], side: i32) -> Vec<Spot> {
        let grounds = Grounds::new(self, level, first, side);
        let across = side * SIZE;
        let mut spots = Vec::with_capacity((across * across) as usize);
        for z in 0..across {
            for x in 0..across {
                let at = [first[0] * SIZE + x, first[1] * SIZE + z];
                spots.push(self.spot(&grounds, level, at));
            }
        }
        if self.has_trees(level) {
            self.add_crowns(&grounds, level, first.map(|c| c * SIZE), &mut spots);
        }
        spots
    }

    /// Everything but trees that are made of voxels. `at` counts voxels of the level.
    fn spot(&self, grounds: &Grounds, level: usize, at: [i32; 2]) -> Spot {
        let [x, z] = at.map(|c| (c << level) + (1 << level) / 2);
        let ground = grounds.at(self, x, z);
        let biome = &self.biomes()[ground.biome as usize];
        let is_wet = ground.height < 0 && self.settings().water;
        let rock = layer(
            &biome.layers,
            ground.height as f32 * self.settings().scale.meters(),
        );
        let (top, soil) = match () {
            () if is_wet => (if ground.snowy { ICE } else { WATER }, biome.shore),
            () if ground.steep => (rock, rock),
            () if ground.snowy => (SNOW, biome.soil),
            () if ground.sand => (biome.shore, biome.shore),
            () => (biome.ground, biome.soil),
        };
        let bare = is_wet || ground.steep || ground.sand;
        let crown = if self.has_trees(level) || bare {
            None
        } else {
            self.distant_crown(biome, at, [x, z])
        };
        Spot {
            height: ground.height,
            is_wet,
            top,
            soil,
            rock: biome.rock,
            crown,
        }
    }

    /// Stands in for trees where voxels are wider than they are.
    fn distant_crown(&self, biome: &Biome, at: [i32; 2], [x, z]: [i32; 2]) -> Option<Crown> {
        let h = hash(self.settings().seed ^ 0xC201, at[0], 0, at[1]);
        let cover = self.tree_density(biome, x, z).min(1.0) * COVER;
        if (h & 0xFFFF) as f32 / 65536.0 >= cover {
            return None;
        }
        let kind = biome.kinds[(h >> 16 & 0xFF) as usize * biome.kinds.len() / 256];
        let meters = match kind {
            TreeKind::Round => 4.6,
            TreeKind::Tall => 5.6,
            TreeKind::Pine => 6.4,
            TreeKind::Umbrella => 4.0,
            TreeKind::Cactus => 1.9,
            TreeKind::Mushroom => 4.8,
        };
        let vary = 0.7 + 0.5 * (h >> 24) as f32 / 255.0;
        let leaves = match kind {
            TreeKind::Mushroom => biome.leaves[0],
            _ => biome.leaves[(h >> 20 & 0xFF) as usize * biome.leaves.len() / 256],
        };
        Some(Crown {
            foot: [0; 3],
            low: 0,
            high: ((meters * vary * FLAT / self.settings().scale.meters()) as i32).max(1),
            material: leaves,
            trunk: AIR,
        })
    }

    /// Looks up the voxels of all trees and landmarks. `first` counts voxels of the level.
    fn add_crowns(&self, grounds: &Grounds, level: usize, first: [i32; 2], spots: &mut [Spot]) {
        let across = (spots.len() as f32).sqrt() as i32;
        let voxel = 1 << level;
        let middle = |c: i32| c * voxel + voxel / 2;
        let mut add = |[foot_x, foot_z]: [i32; 2],
                       radius: i32,
                       heights: [i32; 2],
                       trunk: Voxel,
                       voxel_at: &dyn Fn([i32; 3]) -> Voxel| {
            let range = |at: i32, first: i32| {
                let from = ((at - radius) >> level) - first;
                let to = ((at + radius) >> level) - first;
                from.max(0)..(to + 1).min(across)
            };
            for row in range(foot_z, first[1]) {
                for column in range(foot_x, first[0]) {
                    let spot = &mut spots[(column + row * across) as usize];
                    let [x, z] = [middle(first[0] + column), middle(first[1] + row)];
                    let crown = column_of(heights.map(|y| y >> level), trunk, |y| {
                        voxel_at([x, middle(y), z])
                    });
                    let Some((low, high, material, has_trunk)) = crown else {
                        continue;
                    };
                    let [low, high] = [low, high].map(|y| y * voxel - spot.height);
                    if high <= 0 {
                        continue;
                    }
                    let crown = Crown {
                        foot: [foot_x - x, heights[0] - spot.height, foot_z - z],
                        low: low.max(0),
                        high,
                        material,
                        trunk: if has_trunk { trunk } else { AIR },
                    };
                    // The highest one hides the others.
                    if spot.crown.is_none_or(|old| old.high < high) {
                        spot.crown = Some(crown);
                    }
                }
            }
        };
        let end = first.map(|c| (c + across) << level);
        for tree in self.trees_around(grounds, first.map(|c| c << level), end) {
            let heights = [tree.base, tree.top()];
            let radius = tree.radius + voxel;
            add(
                [tree.x, tree.z],
                radius,
                heights,
                tree.trunk_material(),
                &|at| tree.voxel(level, at),
            );
        }
        for mark in self.landmarks_around(grounds, first.map(|c| c << level), end) {
            let heights = [mark.base, mark.top()];
            add([mark.x, mark.z], mark.radius, heights, AIR, &|at| {
                mark.voxel(level, at)
            });
        }
    }
}

/// Finds the lowest and the highest voxel in a column, the material on top, and whether part of it
/// is a trunk, which does not count as the lowest unless there is nothing else.
fn column_of(
    [bottom, top]: [i32; 2],
    trunk: Voxel,
    voxel_at: impl Fn(i32) -> Voxel,
) -> Option<(i32, i32, Voxel, bool)> {
    let mut low = None;
    let mut high = None;
    let mut has_trunk = false;
    for y in bottom..=top {
        match voxel_at(y) {
            AIR => {}
            material => {
                if material == trunk {
                    has_trunk = true;
                } else {
                    low = low.or(Some(y));
                }
                high = Some((y + 1, material));
            }
        }
    }
    let (high, material) = high?;
    Some((low.unwrap_or(high), high, material, has_trunk))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The same spots as part of any square, or maps would have seams.
    #[test]
    fn squares_fit_together() {
        let terrain = Terrain::with_seed(1);
        for level in [1, 4, 8] {
            let large = terrain.overview(level, [-4, 8], 4);
            let small = terrain.overview(level, [-2, 10], 2);
            for (i, spot) in small.iter().enumerate() {
                let (x, z) = (i % 16, i / 16);
                assert_eq!(
                    *spot,
                    large[x + 16 + (z + 16) * 32],
                    "level {level}, {x} {z}"
                );
            }
        }
    }

    #[test]
    fn heights_are_those_of_the_ground() {
        let terrain = Terrain::with_seed(1);
        let spots = terrain.overview(1, [20, 20], 4);
        for (i, spot) in spots.iter().enumerate() {
            let [x, z] = [i % 32, i / 32].map(|c| (160 + c as i32) * 2 + 1);
            assert!((terrain.height(x, z) - spot.height).abs() <= 3, "{x} {z}");
            assert_eq!(spot.is_wet, spot.height < 0);
        }
    }

    #[test]
    fn forests_have_crowns_at_every_level() {
        let terrain = Terrain::with_seed(1);
        let forest = terrain.biomes().iter().position(|b| b.trees > 0.6).unwrap();
        let [x, z] = terrain.find_spot([0, 0], Some(forest)).unwrap();
        for level in [2, 4, 6, 8] {
            // Spots are good because there is no tree right there.
            let side = if level == 2 { 16 } else { 4 };
            let first = [x, z].map(|c| (c >> level).div_euclid(8) - side / 2);
            let spots = terrain.overview(level, first, side);
            let crowns = spots.iter().filter_map(|spot| spot.crown);
            let share = crowns.clone().count() as f32 / spots.len() as f32;
            assert!((0.1..0.95).contains(&share), "level {level}: {share}");
            assert!(crowns.into_iter().all(|c| c.high > 0 && c.low <= c.high));
        }
    }

    #[test]
    fn a_column_knows_its_trunk() {
        let voxels = [5, 5, 0, 7, 7, 0];
        let column = column_of([0, 5], 5, |y| voxels[y as usize]);
        assert_eq!(column, Some((3, 5, 7, true)));
        assert_eq!(column_of([0, 5], 5, |_| AIR), None);
        assert_eq!(column_of([0, 1], 5, |_| 5), Some((2, 2, 5, true)));
    }
}
