//! What the land looks like from above, for maps: one [`Spot`] for every voxel of some level of
//! detail, without building any voxels.

use crate::Biome;
use crate::landmarks::layer;
use crate::noise::hash;
use crate::terrain::{Grounds, Terrain};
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
/// Where there is this much air between leaves in a column, in meters, only what is above it counts.
/// Small mushrooms grow at the foot of large ones, for example.
const GAP: f32 = 1.0;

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
    /// 0 where it comes out of the ground, as a trunk does. One can walk under it elsewhere.
    pub low: i32,
    /// Up to here it is bark, of a trunk or a branch, and from here on `material`.
    pub stem: i32,
    pub high: i32,
    pub material: Voxel,
    /// `AIR` where there is none.
    pub bark: Voxel,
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
            self.distant_crown(biome, at, [x, ground.height, z])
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
    fn distant_crown(&self, biome: &Biome, at: [i32; 2], [x, y, z]: [i32; 3]) -> Option<Crown> {
        let h = hash(self.settings().seed ^ 0xC201, at[0], 0, at[1]);
        let cover = self.tree_density(biome, x, z).min(1.0) * COVER;
        if (h & 0xFFFF) as f32 / 65536.0 >= cover {
            return None;
        }
        let own = |shift: u32| (h >> shift & 0xFF) as f32 / 255.0;
        let kind = &self.trees()[self.kind_of_tree(biome, [x, y, z], own(16) - 0.5)?];
        let [small, large] = kind.height;
        let meters = small + (large - small) * (0.35 + 0.5 * own(24));
        let [.., main, light, _, cover] = brick_trees::colors(kind, own(20));
        let material = match () {
            () if own(18) < kind.cover.1 => cover,
            // Seen from above, most leaves are in the sun.
            () if own(22) < 0.6 => light,
            () => main,
        };
        Some(Crown {
            foot: [0; 3],
            low: 0,
            stem: 0,
            high: ((meters * FLAT / self.settings().scale.meters()) as i32).max(1),
            material,
            bark: AIR,
        })
    }

    /// Looks up the voxels of all trees and landmarks. `first` counts voxels of the level.
    fn add_crowns(&self, grounds: &Grounds, level: usize, first: [i32; 2], spots: &mut [Spot]) {
        let across = (spots.len() as f32).sqrt() as i32;
        let voxel = self.settings().scale.meters() * (1 << level) as f32;
        let gap = ((GAP / voxel) as i32).max(2);
        let from = first.map(|c| c << level);
        let to = first.map(|c| (c + across) << level);
        for tree in self.trees_around(grounds, from, to) {
            let thing = Thing {
                foot: [tree.x, tree.base, tree.z],
                radius: tree.radius + (1 << level),
                // Roots reach into the ground.
                heights: [tree.base - (2 << level), tree.top],
                bark: Some(tree.bark()),
                gap,
            };
            thing.add(level, first, spots, |at| {
                let voxel = self.tree_voxel(&tree, level, at);
                (voxel, tree.is_bark(voxel))
            });
        }
        for mark in self.landmarks_around(grounds, from, to) {
            // Those are among the trees.
            if mark.tree.is_some() {
                continue;
            }
            let thing = Thing {
                foot: [mark.x, mark.base, mark.z],
                radius: mark.radius,
                heights: [mark.base, mark.top()],
                bark: None,
                gap,
            };
            thing.add(level, first, spots, |at| (mark.voxel(level, at), false));
        }
    }
}

/// A tree or a landmark. In world voxels.
struct Thing {
    foot: [i32; 3],
    radius: i32,
    /// Nothing of it is outside of these.
    heights: [i32; 2],
    /// What its trunk is made of, if it has one.
    bark: Option<Voxel>,
    /// See [`GAP`], in voxels of the level.
    gap: i32,
}

impl Thing {
    /// Adds it to all spots that it covers. `voxel_at` gives the material at a place, and whether that
    /// is part of a trunk or a branch. `first` counts voxels of the level.
    fn add(
        &self,
        level: usize,
        first: [i32; 2],
        spots: &mut [Spot],
        voxel_at: impl Fn([i32; 3]) -> (Voxel, bool),
    ) {
        let across = (spots.len() as f32).sqrt() as i32;
        let voxel = 1 << level;
        let middle = |c: i32| c * voxel + voxel / 2;
        let range = |at: i32, first: i32| {
            let from = ((at - self.radius) >> level) - first;
            let to = ((at + self.radius) >> level) - first;
            from.max(0)..(to + 1).min(across)
        };
        for row in range(self.foot[2], first[1]) {
            for column in range(self.foot[0], first[0]) {
                let spot = &mut spots[(column + row * across) as usize];
                let [x, z] = [middle(first[0] + column), middle(first[1] + row)];
                // Voxels whose middle is above the ground.
                let ground = (spot.height + voxel / 2 - 1) >> level;
                let [bottom, top] = self.heights.map(|y| y >> level);
                // On a slope, trunks may start above the ground here. They still reach down to it.
                let foot = ground.max(self.foot[1] >> level);
                let found = column_of([bottom.max(ground), top], (foot, self.gap), |y| {
                    voxel_at([x, middle(y), z])
                });
                let Some(found) = found else {
                    continue;
                };
                let [low, stem, high] =
                    [found.low, found.stem, found.high].map(|y| (y * voxel - spot.height).max(0));
                // The highest one hides the others.
                if high <= 0 || spot.crown.is_some_and(|old| old.high >= high) {
                    continue;
                }
                let [foot_x, foot_y, foot_z] = self.foot;
                spot.crown = Some(Crown {
                    foot: [foot_x - x, foot_y - spot.height, foot_z - z],
                    low: if found.is_rooted { 0 } else { low },
                    stem,
                    high,
                    material: found.material,
                    bark: self.bark.filter(|_| stem > low).unwrap_or(AIR),
                });
            }
        }
    }
}

/// What there is in a column of voxels.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Column {
    /// The lowest voxel, the first one that is not bark, and the one above the highest. Trunks are
    /// crooked, so that a part of one may be all there is under a crown.
    low: i32,
    stem: i32,
    high: i32,
    /// Of the highest.
    material: Voxel,
    /// Whether a trunk or a root comes out of the ground here.
    is_rooted: bool,
}

/// Looks through a column. Bark that starts at `foot` or lower comes out of the ground.
fn column_of(
    [bottom, top]: [i32; 2],
    (foot, gap): (i32, i32),
    voxel_at: impl Fn(i32) -> (Voxel, bool),
) -> Option<Column> {
    let mut found: Option<Column> = None;
    let mut has_crown = false;
    for y in bottom..=top {
        let (material, is_bark) = voxel_at(y);
        if material == AIR {
            continue;
        }
        if has_crown && found.is_some_and(|column| y - column.high >= gap) {
            (found, has_crown) = (None, false);
        }
        let column = found.get_or_insert(Column {
            low: y,
            stem: y,
            high: y,
            material,
            // It may start a little higher, where the ground is coarser than the tree.
            is_rooted: is_bark && y <= foot + 1,
        });
        if !has_crown {
            has_crown = !is_bark;
            column.stem = if is_bark { y + 1 } else { y };
        }
        (column.high, column.material) = (y + 1, material);
    }
    found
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
        // 5 is bark, and 7 are leaves.
        let look = |voxels: &[Voxel]| {
            let last = voxels.len() as i32 - 1;
            column_of([0, last], (0, 3), |y| {
                let voxel = voxels[y as usize];
                (voxel, voxel == 5)
            })
        };
        let column = |[low, stem, high]: [i32; 3], material, is_rooted| {
            Some(Column {
                low,
                stem,
                high,
                material,
                is_rooted,
            })
        };
        assert_eq!(look(&[5, 5, 7, 7, 0]), column([0, 2, 4], 7, true));
        // A gap below the leaves counts as trunk.
        assert_eq!(look(&[5, 5, 0, 7, 7]), column([0, 3, 5], 7, true));
        // A crooked trunk that comes from the side, and a branch between leaves.
        assert_eq!(look(&[0, 0, 5, 7, 7]), column([2, 3, 5], 7, false));
        assert_eq!(look(&[0, 0, 7, 5, 7]), column([2, 2, 5], 7, false));
        // Something small below something large.
        assert_eq!(look(&[5, 7, 0, 0, 0, 5, 7]), column([5, 6, 7], 7, false));
        assert_eq!(look(&[5, 7, 0, 0, 7, 7]), column([0, 1, 6], 7, true));
        assert_eq!(look(&[5, 5]), column([0, 2, 2], 5, true));
        assert_eq!(look(&[0, 0]), None);
    }

    /// Trees must stand on the ground, and not on air or on every branch.
    #[test]
    fn trees_have_one_trunk() {
        let terrain = Terrain::with_seed(1);
        let forest = terrain.biomes().iter().position(|b| b.name == "Wald");
        let [x, z] = terrain.find_spot([0, 0], forest).unwrap();
        let first = [x, z].map(|c| (c >> 2).div_euclid(8) - 8);
        let spots = terrain.overview(2, first, 16);
        let crowns: Vec<Crown> = spots.iter().filter_map(|spot| spot.crown).collect();
        let rooted = |crown: &&Crown| crown.bark != AIR && crown.low == 0;
        let trunks = crowns.iter().filter(rooted).count();
        let share = trunks as f32 / crowns.len() as f32;
        assert!((0.01..0.35).contains(&share), "{share} of all are trunks");
        let hanging = crowns.iter().filter(|crown| crown.low > 0);
        assert!(hanging.count() > trunks, "leaves hang over the ground");
        assert!(crowns.iter().all(|c| c.low <= c.stem && c.stem <= c.high));
    }
}
