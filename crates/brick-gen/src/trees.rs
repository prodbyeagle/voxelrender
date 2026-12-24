//! Trees at their places. Their shapes come from `brick-trees`.

use brick_trees::{Library, PARTS, SIZES, TURNS};
use brick_world::{BRICK_SIZE, Voxel, Voxels, materials::AIR, voxel_index};

/// A tree that stands somewhere. Giants and bushes are trees, too.
#[derive(Clone, Copy, Debug)]
pub struct Tree {
    pub x: i32,
    /// Height of the ground.
    pub base: i32,
    pub z: i32,
    /// No part is further from the middle than this.
    pub radius: i32,
    /// Nothing is above this.
    pub top: i32,
    kind: usize,
    size: usize,
    turn: u8,
    /// What its parts are made of.
    colors: [Voxel; PARTS],
}

impl Tree {
    /// `size` goes from 0 for the smallest of its kind to 1 for the largest. `h` decides about
    /// everything else that differs between trees of a kind.
    pub fn new(library: &Library, kind: usize, size: f32, at: [i32; 3], h: u32) -> Self {
        let size = ((size * SIZES as f32) as usize).min(SIZES - 1);
        let model = library.model(kind, size);
        Self {
            x: at[0],
            base: at[1],
            z: at[2],
            radius: model.radius,
            top: at[1] + model.top,
            kind,
            size,
            turn: (h & 0xFF) as u8 % TURNS,
            colors: brick_trees::colors(&library.kinds()[kind], (h >> 8 & 0xFF) as f32 / 256.0),
        }
    }

    /// Whether a voxel of this tree is part of its trunk, a branch or a root.
    pub fn is_bark(&self, voxel: Voxel) -> bool {
        self.colors[1..=2].contains(&voxel)
    }

    pub fn bark(&self) -> Voxel {
        self.colors[1]
    }

    #[cfg(test)]
    pub fn kind(&self) -> usize {
        self.kind
    }

    /// The voxel of a level that the foot is in: the first one above the ground.
    fn foot(&self, level: usize) -> [i32; 3] {
        let half = (1 << level) / 2;
        let base = (self.base - half + (1 << level) - 1) >> level;
        [self.x >> level, base, self.z >> level]
    }

    /// The part of a brick that the tree reaches into, as the lowest corner and the one past the
    /// highest, or `None` if there is none. `corner` is that of the brick in voxels of the level.
    pub fn overlap(
        &self,
        library: &Library,
        level: usize,
        corner: [i32; 3],
    ) -> Option<[[usize; 3]; 2]> {
        let foot = self.foot(level);
        let [low, high] = library.model(self.kind, self.size).bounds(level, self.turn);
        let within = |at: i32, a: usize| (at + foot[a] - corner[a]).clamp(0, BRICK_SIZE as i32);
        let low: [usize; 3] = std::array::from_fn(|a| within(low[a], a) as usize);
        let high: [usize; 3] = std::array::from_fn(|a| within(high[a], a) as usize);
        (0..3).all(|a| low[a] < high[a]).then_some([low, high])
    }

    /// The material at a place in voxels of the world.
    pub fn voxel(&self, library: &Library, level: usize, at: [i32; 3]) -> Voxel {
        let foot = self.foot(level);
        let at = std::array::from_fn(|a| (at[a] >> level) - foot[a]);
        let model = library.model(self.kind, self.size);
        self.colors[usize::from(model.part(level, at, self.turn))]
    }

    /// Copies it into the empty voxels of a brick.
    pub fn stamp(&self, library: &Library, level: usize, corner: [i32; 3], voxels: &mut Voxels) {
        let Some([low, high]) = self.overlap(library, level, corner) else {
            return;
        };
        let foot = self.foot(level);
        let [x, y, z]: [i32; 3] = std::array::from_fn(|a| corner[a] - foot[a]);
        let model = library.model(self.kind, self.size);
        for k in low[2]..high[2] {
            for j in low[1]..high[1] {
                for i in low[0]..high[0] {
                    let voxel = &mut voxels[voxel_index(i, j, k)];
                    if *voxel == AIR {
                        let at = [x + i as i32, y + j as i32, z + k as i32];
                        *voxel = self.colors[usize::from(model.part(level, at, self.turn))];
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::biome::included;
    use brick_world::Scale;

    /// Looking up single voxels, as plants do, must give the same tree as copying it.
    #[test]
    fn stamped_trees_match_single_voxels() {
        let (_, kinds) = included();
        let scale = Scale::from_centimeters(10.0);
        let library = Library::new(kinds, scale, scale.levels(3.2));
        const SIZE: i32 = BRICK_SIZE as i32;
        for (kind, turn) in [(0, 0), (1, 3), (2, 6)] {
            let tree = Tree::new(&library, kind, 0.7, [-37, 53, 20], turn);
            for level in 0..5 {
                let cell = SIZE << level;
                let cells = |from: i32, to: i32| from.div_euclid(cell)..=to.div_euclid(cell);
                let mut filled = 0;
                for z in cells(tree.z - tree.radius, tree.z + tree.radius) {
                    for y in cells(tree.base - 10, tree.top) {
                        for x in cells(tree.x - tree.radius, tree.x + tree.radius) {
                            let corner = [x, y, z].map(|c| c * SIZE);
                            let mut voxels: Voxels = [AIR; _];
                            tree.stamp(&library, level, corner, &mut voxels);
                            let is_empty = voxels.iter().all(|v| *v == AIR);
                            if tree.overlap(&library, level, corner).is_none() {
                                assert!(is_empty);
                            }
                            for (i, voxel) in voxels.iter().enumerate() {
                                let i = i as i32;
                                let at = [i % SIZE, i / SIZE % SIZE, i / (SIZE * SIZE)];
                                let middle = (1 << level) / 2;
                                let at = std::array::from_fn(|a| {
                                    ((corner[a] + at[a]) << level) + middle
                                });
                                assert_eq!(*voxel, tree.voxel(&library, level, at));
                                filled += usize::from(*voxel != AIR);
                            }
                        }
                    }
                }
                assert!(filled > 0, "nothing at level {level}");
            }
        }
    }
}
