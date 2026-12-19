//! The world is stored as nested cubes around the viewer, called rings. Every ring has the same
//! number of cells, but each level's voxels are twice as big as the last one's. Ten rings reach
//! from 5 cm voxels nearby to mountains 13 km away.

use crate::{BRICK_SIZE, Brick, Cell, Voxel, voxel_index};

/// Cells along each edge of a ring. One row of cells fits the bits of a `u128`.
pub const RING_CELLS: usize = 128;
pub const RING_LEVELS: usize = 10;
/// Voxels along each edge of a ring, counted in the ring's own voxel size.
pub const RING_VOXELS: i32 = (RING_CELLS * BRICK_SIZE) as i32;
/// Room in the brick pool.
pub const MAX_BRICKS: usize = 1 << 20;

/// Cells are stored with x varying fastest and z slowest.
pub fn cell_index([x, y, z]: [usize; 3]) -> usize {
    x + RING_CELLS * (y + RING_CELLS * z)
}

/// Two opposite corners of a box of cells. The second one is not part of it.
pub type CellBox = [[i32; 3]; 2];

/// A new version of one ring.
#[derive(Clone)]
pub struct RingUpdate {
    /// Voxels of this ring are `1 << level` world voxels wide.
    pub level: usize,
    /// The ring's lowest corner, in world voxels. A multiple of the ring's cell size.
    pub origin: [i32; 3],
    /// The box of cells that is filled, as its lowest corner and the one past its highest. Rays
    /// treat the rest as if the ring ended there.
    pub filled: CellBox,
    pub cells: Vec<Cell>,
    /// Bricks to store in the pool before using the cells.
    pub bricks: Vec<(u32, Brick)>,
    /// Pool slots the previous version used and this one does not.
    pub freed: Vec<u32>,
}

struct Ring {
    origin: [i32; 3],
    filled: CellBox,
    cells: Vec<Cell>,
}

/// A world in CPU memory, for tests. The renderer keeps its own copy on the GPU.
#[derive(Default)]
pub struct World {
    rings: [Option<Ring>; RING_LEVELS],
    bricks: Vec<Brick>,
}

impl World {
    pub fn apply(&mut self, update: &RingUpdate) {
        for (slot, brick) in &update.bricks {
            let slot = *slot as usize;
            if slot >= self.bricks.len() {
                self.bricks.resize(slot + 1, Brick::default());
            }
            self.bricks[slot] = *brick;
        }
        self.rings[update.level] = Some(Ring {
            origin: update.origin,
            filled: update.filled,
            cells: update.cells.clone(),
        });
    }

    /// Whether two worlds hold the same voxels in one ring, wherever their bricks are stored.
    pub fn same_voxels(&self, other: &Self, level: usize) -> bool {
        let (Some(a), Some(b)) = (&self.rings[level], &other.rings[level]) else {
            return false;
        };
        a.origin == b.origin
            && a.filled == b.filled
            && a.cells
                .iter()
                .zip(&b.cells)
                .all(|(a, b)| match (a.as_brick(), b.as_brick()) {
                    (Some(a), Some(b)) => self.bricks[a] == other.bricks[b],
                    _ => a == b,
                })
    }

    /// The origin and the filled box of a ring, if it is loaded.
    pub(crate) fn extent(&self, level: usize) -> Option<([i32; 3], CellBox)> {
        self.rings[level]
            .as_ref()
            .map(|ring| (ring.origin, ring.filled))
    }

    /// A cell of a loaded ring.
    pub(crate) fn cell(&self, level: usize, at: [i32; 3]) -> Cell {
        let ring = self.rings[level].as_ref().expect("ring is not loaded");
        ring.cells[cell_index(at.map(|c| c as usize))]
    }

    /// A voxel of a loaded ring, by position within the ring.
    pub(crate) fn voxel(&self, level: usize, at: [i32; 3]) -> Voxel {
        const SIZE: i32 = BRICK_SIZE as i32;
        let cell = self.cell(level, at.map(|c| c / SIZE));
        let [x, y, z] = at.map(|c| (c % SIZE) as usize);
        match cell.as_brick() {
            Some(brick) => self.bricks[brick].get(voxel_index(x, y, z)),
            None => cell.as_uniform().unwrap_or(0),
        }
    }
}

/// Records in every empty cell how far away the nearest solid cell is, up to
/// [`Cell::MAX_SKIP`]. Solid cells outside the ring are not known and not considered.
pub fn measure_empty_space(cells: &mut [Cell]) {
    const N: usize = RING_CELLS;
    // One bit per cell that is solid or within `skip` of one. Growing that region by a cell in
    // all directions is a few shifts and ORs for 128 cells at once.
    let mut near = vec![0u128; N * N];
    for (row, cells) in near.iter_mut().zip(cells.chunks(N)) {
        for (x, cell) in cells.iter().enumerate() {
            *row |= u128::from(cell.as_empty().is_none()) << x;
        }
    }
    let mut grown = near.clone();
    for skip in 1..=Cell::MAX_SKIP {
        for row in &mut grown {
            *row |= *row << 1 | *row >> 1;
        }
        for plane in grown.chunks_mut(N) {
            let mut below = 0;
            for y in 0..N {
                let above = if y + 1 < N { plane[y + 1] } else { 0 };
                let row = plane[y];
                plane[y] |= below | above;
                below = row;
            }
        }
        let mut below = [0; N];
        for z in 0..N {
            for (y, below) in below.iter_mut().enumerate() {
                let above = if z + 1 < N { grown[(z + 1) * N + y] } else { 0 };
                let row = grown[z * N + y];
                grown[z * N + y] |= *below | above;
                *below = row;
            }
        }
        let mut changed = false;
        for (i, (near, grown)) in near.iter_mut().zip(&grown).enumerate() {
            let mut reached = grown & !*near;
            changed |= reached != 0;
            while reached != 0 {
                cells[i * N + reached.trailing_zeros() as usize] = Cell::empty(skip);
                reached &= reached - 1;
            }
            *near = *grown;
        }
        if !changed {
            break;
        }
    }
    for (row, cells) in near.iter().zip(cells.chunks_mut(N)) {
        let mut far = !row;
        while far != 0 {
            cells[far.trailing_zeros() as usize] = Cell::empty(Cell::MAX_SKIP);
            far &= far - 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_space_is_measured_exactly() {
        let mut cells = vec![Cell::EMPTY; RING_CELLS.pow(3)];
        let solid = [[1, 2, 3], [100, 60, 0], [127, 127, 90]];
        for at in solid {
            cells[cell_index(at)] = Cell::uniform(1);
        }
        measure_empty_space(&mut cells);
        for z in 0..RING_CELLS {
            for y in (0..RING_CELLS).step_by(3) {
                for x in 0..RING_CELLS {
                    let at = [x, y, z];
                    let distance = |to: [usize; 3]| (0..3).map(|a| at[a].abs_diff(to[a])).max();
                    let nearest = solid.into_iter().filter_map(distance).min().unwrap() as u32;
                    let found = cells[cell_index(at)].as_empty().unwrap_or(0);
                    assert_eq!(found, nearest.min(Cell::MAX_SKIP), "{at:?}");
                }
            }
        }
    }
}
