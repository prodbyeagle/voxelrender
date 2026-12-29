//! The world is stored as nested cubes around the viewer, called rings. Every ring has the same
//! number of cells, but each level's voxels are twice as big as the last one's. Nine rings reach
//! from 7.5 cm voxels nearby to mountains 14 km away.

use crate::{BRICK_SIZE, Brick, Cell, Voxel, WaterTexel, voxel_index};
use std::sync::Arc;
use std::thread;

/// Cells along each edge of a ring. Same as in `shaders/common.metal`.
pub const RING_CELLS: usize = 192;
pub const RING_LEVELS: usize = 10;
/// Voxels along each edge of a ring, counted in the ring's own voxel size.
pub const RING_VOXELS: i32 = (RING_CELLS * BRICK_SIZE) as i32;
/// Room in the brick pool.
pub const MAX_BRICKS: usize = 1 << 21;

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
    pub cells: Arc<[Cell]>,
    /// A map of `WATER_SIDE`² points across the whole ring, with x varying fastest.
    pub water: Vec<WaterTexel>,
    /// Bricks to store in the pool before using the cells.
    pub bricks: Vec<(u32, Brick)>,
    /// How many of those are in each layer of cells along z.
    pub bricks_in_layers: Vec<usize>,
    /// Pool slots the previous version used and this one does not.
    pub freed: Vec<u32>,
}

struct Ring {
    origin: [i32; 3],
    filled: CellBox,
    cells: Arc<[Cell]>,
}

/// Finds a world position in a ring of the finest level: the cell's index, and the voxel's index
/// in its brick. `None` if it is outside of what is filled.
pub fn locate(origin: [i32; 3], filled: CellBox, at: [i32; 3]) -> Option<(usize, usize)> {
    const SIZE: i32 = BRICK_SIZE as i32;
    let local: [i32; 3] = std::array::from_fn(|a| at[a] - origin[a]);
    let cell = local.map(|l| l.div_euclid(SIZE));
    let [low, high] = filled;
    let inside = (0..3).all(|a| (low[a]..high[a]).contains(&cell[a]));
    let [x, y, z] = local.map(|l| l.rem_euclid(SIZE) as usize);
    inside.then(|| (cell_index(cell.map(|c| c as usize)), voxel_index(x, y, z)))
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
            cells: Arc::clone(&update.cells),
        });
    }

    /// The finest voxel at a world position, or `None` if that ring is not loaded there.
    pub fn find(&self, at: [i32; 3]) -> Option<Voxel> {
        let ring = self.rings[0].as_ref()?;
        let (cell, voxel) = locate(ring.origin, ring.filled, at)?;
        let cell = ring.cells[cell];
        Some(match cell.as_brick() {
            Some(brick) => self.bricks[brick].get(voxel),
            None => cell.as_uniform().unwrap_or(0),
        })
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
                .zip(b.cells.iter())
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

/// One bit for each cell of a row.
type Row = [u64; RING_CELLS / 64];

/// Moves all bits towards lower or higher cells, by less than 64.
fn shift(row: Row, by: usize, down: bool) -> Row {
    std::array::from_fn(|i| {
        let next = if down {
            i.checked_add(1)
        } else {
            i.checked_sub(1)
        };
        let next = next.and_then(|i| row.get(i)).copied().unwrap_or(0);
        if down {
            row[i] >> by | next << (64 - by)
        } else {
            row[i] << by | next >> (64 - by)
        }
    })
}

fn merge(a: &mut Row, b: Row) {
    a.iter_mut().zip(b).for_each(|(a, b)| *a |= b);
}

/// Records in every empty cell how far rays can go from there. See [`Cell`]. Solid cells outside
/// the ring are not known and not considered.
pub fn measure_empty_space(cells: &mut [Cell]) {
    const N: usize = RING_CELLS;
    const ROWS: usize = N * N / 8;
    let mut solid = vec![Row::default(); N * N];
    thread::scope(|scope| {
        for (rows, cells) in solid.chunks_mut(ROWS).zip(cells.chunks_mut(ROWS * N)) {
            scope.spawn(move || {
                for (row, cells) in rows.iter_mut().zip(cells.chunks_mut(N)) {
                    for (x, cell) in cells.iter_mut().enumerate() {
                        if cell.is_empty() {
                            *cell = Cell::EMPTY;
                        } else {
                            row[x / 64] |= 1 << (x % 64);
                        }
                    }
                }
            });
        }
    });
    let digits: Vec<[Vec<Row>; 3]> = thread::scope(|scope| {
        let solid = &solid;
        let workers: Vec<_> = (0..8)
            .map(|octant| scope.spawn(move || skip_digits(solid.clone(), octant)))
            .collect();
        workers
            .into_iter()
            .map(|w| w.join().expect("measuring empty space panicked"))
            .collect()
    });
    thread::scope(|scope| {
        for (chunk, cells) in cells.chunks_mut(ROWS * N).enumerate() {
            let (digits, solid) = (&digits, &solid);
            scope.spawn(move || {
                for (i, cells) in cells.chunks_mut(N).enumerate() {
                    let row = chunk * ROWS + i;
                    for (part, cells) in cells.chunks_mut(32).enumerate() {
                        // Half of a ring lies deep in the ground.
                        if (solid[row][part / 2] >> (32 * (part % 2))) as u32 == u32::MAX {
                            continue;
                        }
                        // Bit `x` of number `i` becomes bit `i` of cell `x`.
                        let planes: [u32; 24] = std::array::from_fn(|i| {
                            (digits[i / 3][i % 3][row][part / 2] >> (32 * (part % 2))) as u32
                        });
                        let mut skips = [0u32; 32];
                        for (i, plane) in planes.into_iter().enumerate() {
                            for (x, skip) in skips.iter_mut().enumerate() {
                                *skip |= (plane >> x & 1) << i;
                            }
                        }
                        for (cell, skip) in cells.iter_mut().zip(skips) {
                            if cell.is_empty() {
                                cell.set_skips(skip);
                            }
                        }
                    }
                }
            });
        }
    });
}

/// The binary digits of every cell's choice from [`Cell::SKIPS`] for one octant, lowest first.
fn skip_digits(mut blocked: Vec<Row>, octant: usize) -> [Vec<Row>; 3] {
    let mut digits = [0; 3].map(|_| vec![Row::default(); blocked.len()]);
    for (i, sizes) in Cell::SKIPS.windows(2).enumerate() {
        // `blocked` holds cells whose cube of the last size has something in it. Spreading it
        // further against the direction of the rays makes that the next size.
        let goal = (sizes[1] - sizes[0] + 1) as usize;
        let mut reach = 1;
        while reach < goal {
            let by = reach.min(goal - reach);
            spread(&mut blocked, octant, by);
            reach += by;
        }
        // Cells that are still free choose `i + 1` instead of `i`. Change the digits that differ.
        for (digit, rows) in digits.iter_mut().enumerate() {
            if (i ^ (i + 1)) >> digit & 1 != 0 {
                for (row, blocked) in rows.iter_mut().zip(&blocked) {
                    row.iter_mut().zip(blocked).for_each(|(a, b)| *a ^= !b);
                }
            }
        }
    }
    digits
}

/// Adds to every cell what is `by` cells further in the direction of an octant, along each axis.
fn spread(rows: &mut [Row], octant: usize, by: usize) {
    const N: usize = RING_CELLS;
    for row in rows.iter_mut() {
        let moved = shift(*row, by, octant & 1 != 0);
        merge(row, moved);
    }
    // Going in the right order, no row is changed before it is read.
    for plane in rows.chunks_mut(N) {
        if octant & 2 != 0 {
            (0..N - by).for_each(|y| {
                let other = plane[y + by];
                merge(&mut plane[y], other);
            });
        } else {
            (by..N).rev().for_each(|y| {
                let other = plane[y - by];
                merge(&mut plane[y], other);
            });
        }
    }
    if octant & 4 != 0 {
        (0..(N - by) * N).for_each(|i| {
            let other = rows[i + by * N];
            merge(&mut rows[i], other);
        });
    } else {
        (by * N..N * N).rev().for_each(|i| {
            let other = rows[i - by * N];
            merge(&mut rows[i], other);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_space_is_measured_exactly() {
        let mut cells = vec![Cell::EMPTY; RING_CELLS.pow(3)];
        let solid = [[1, 2, 3], [100, 60, 0], [191, 127, 90]];
        for at in solid {
            cells[cell_index(at)] = Cell::uniform(1);
        }
        measure_empty_space(&mut cells);
        for (i, cell) in cells.iter().enumerate().step_by(7) {
            let at = [
                i % RING_CELLS,
                i / RING_CELLS % RING_CELLS,
                i / RING_CELLS.pow(2),
            ];
            if solid.contains(&at) {
                assert_eq!(cell.as_uniform(), Some(1));
                continue;
            }
            for octant in 0..8 {
                // How large a cube can get until it holds a solid cell, or `None` if never.
                let limit = |to: &[usize; 3]| {
                    (0..3).try_fold(0, |size, a| {
                        let ahead = octant >> a & 1 != 0;
                        let gap = if ahead {
                            to[a].checked_sub(at[a])
                        } else {
                            at[a].checked_sub(to[a])
                        };
                        gap.map(|gap| gap.max(size))
                    })
                };
                let limit = solid.iter().filter_map(limit).min().unwrap_or(usize::MAX);
                let fits = |size: &i32| *size as usize <= limit;
                let expected = Cell::SKIPS.into_iter().rfind(fits).unwrap();
                assert_eq!(cell.skip(octant), expected, "{at:?}, octant {octant}");
            }
        }
    }
}
