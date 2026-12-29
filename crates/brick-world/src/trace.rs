//! Ray tracing on the CPU. Tests compare `trace` in `shaders/tracer.metal` with it.

use crate::ring::RING_LEVELS;
use crate::{BRICK_SIZE, Voxel, World, is_plant};
use brick_core::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hit {
    /// Distance in world voxels.
    pub t: f32,
    /// The ring that was hit.
    pub level: u32,
    /// Position within that ring, in its voxels.
    pub voxel: [i32; 3],
    pub material: Voxel,
    /// `axis * 2`, plus 1 if the surface faces the negative direction.
    pub face: u32,
}

/// The axis whose boundary comes first.
fn nearest(t: [f32; 3]) -> usize {
    if t[0] <= t[1] && t[0] <= t[2] {
        0
    } else if t[1] <= t[2] {
        1
    } else {
        2
    }
}

/// Finds the first solid voxel along a ray. `origin` is relative to `base`, in world voxels.
///
/// Steps through the cells of a ring, and through the voxels of each brick it meets (Amanatides &
/// Woo). Where a cell records empty space, a single step crosses all of it. Rays move on to the
/// next ring where one ends, or, if `coarsen` is not 0, after `coarsen` voxels of the ring's size.
/// Boundaries are computed from integer positions at every step, so errors do not add up.
pub fn trace(
    world: &World,
    base: [i32; 3],
    origin: Vec3,
    direction: Vec3,
    coarsen: f32,
) -> Option<Hit> {
    const SIZE: i32 = BRICK_SIZE as i32;
    let o = origin.to_array();
    let d = direction
        .to_array()
        .map(|d| if d.abs() < 1e-8 { 1e-8 } else { d });
    let step = d.map(|d| if d > 0.0 { 1 } else { -1 });
    let ahead = d.map(|d| i32::from(d > 0.0));
    let octant = (ahead[0] + 2 * ahead[1] + 4 * ahead[2]) as usize;
    let mut axis = 1;
    let mut t = 0.0f32;

    for level in 0..RING_LEVELS {
        let Some((corner, [first, end])) = world.extent(level) else {
            continue;
        };
        // The ray in this ring's voxels. `t` keeps counting world voxels.
        let scale = (1 << level) as f32;
        let o: [f32; 3] = std::array::from_fn(|a| (o[a] - (corner[a] - base[a]) as f32) / scale);
        let d = d.map(|d| d / scale);
        let inverse = d.map(|d| 1.0 / d);
        let at = |t: f32, a: usize| (o[a] + d[a] * t).floor() as i32;
        let is_last = (level + 1..RING_LEVELS).all(|l| world.extent(l).is_none());
        let limit = if coarsen > 0.0 && !is_last {
            t + coarsen * scale
        } else {
            f32::INFINITY
        };

        let mut cell: [i32; 3] = std::array::from_fn(|a| at(t, a) >> 3);
        while (0..3).all(|a| (first[a]..end[a]).contains(&cell[a])) {
            let contents = world.cell(level, cell);
            // How many cells further the empty cube that the next step leaves extends.
            let mut reach = 0;
            if contents.is_empty() {
                reach = contents.skip(octant) - 1;
            } else {
                let low = cell.map(|c| c * SIZE);
                let mut voxel: [i32; 3] =
                    std::array::from_fn(|a| at(t, a).clamp(low[a], low[a] + SIZE - 1));
                let exit = |v: i32, a: usize| ((v + ahead[a]) as f32 - o[a]) * inverse[a];
                let mut inner: [f32; 3] = std::array::from_fn(|a| exit(voxel[a], a));
                let (mut t, mut axis) = (t, axis);
                loop {
                    let material = world.voxel(level, voxel);
                    // Only shaders look inside of plants.
                    if material != 0 && !is_plant(material) {
                        return Some(Hit {
                            t,
                            level: level as u32,
                            voxel,
                            material,
                            face: (axis * 2) as u32 + ahead[axis] as u32,
                        });
                    }
                    axis = nearest(inner);
                    t = inner[axis];
                    voxel[axis] += step[axis];
                    if voxel[axis] < low[axis] || voxel[axis] >= low[axis] + SIZE {
                        break;
                    }
                    inner[axis] = exit(voxel[axis], axis);
                }
            }
            let boundary: [i32; 3] = std::array::from_fn(|a| {
                (cell[a] + ahead[a] + step[a] * reach).clamp(first[a], end[a])
            });
            let exit: [f32; 3] =
                std::array::from_fn(|a| ((boundary[a] * SIZE) as f32 - o[a]) * inverse[a]);
            axis = nearest(exit);
            t = exit[axis];
            if t > limit && contents.is_empty() {
                break;
            }
            cell = std::array::from_fn(|a| {
                if a == axis {
                    boundary[a] + ahead[a] - 1
                } else {
                    let other = (cell[a] + step[a] * reach).clamp(first[a], end[a] - 1);
                    (at(t, a) >> 3).clamp(cell[a].min(other), cell[a].max(other))
                }
            });
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Brick, Cell, RING_CELLS, RING_VOXELS, RingUpdate, Voxels};
    use crate::{cell_index, measure_empty_space, voxel_index};
    use brick_core::math::vec3;

    /// A ring centered on zero that holds one solid voxel.
    fn ring(level: usize, voxel: [i32; 3], material: Voxel) -> RingUpdate {
        let origin = [-(RING_VOXELS << level) / 2; 3];
        let local = voxel.map(|v| (v + RING_VOXELS / 2) as usize);
        let [x, y, z] = local.map(|v| v % 8);
        let mut voxels: Voxels = [0; _];
        voxels[voxel_index(x, y, z)] = material;
        let mut cells = vec![Cell::EMPTY; RING_CELLS.pow(3)];
        cells[cell_index(local.map(|v| v / 8))] = Cell::brick(level);
        measure_empty_space(&mut cells);
        let mut bricks_in_layers = vec![0; RING_CELLS];
        bricks_in_layers[local[2] / 8] = 1;
        RingUpdate {
            level,
            origin,
            filled: [[0; 3], [RING_CELLS as i32; 3]],
            cells: cells.into(),
            water: Vec::new(),
            bricks: vec![(level as u32, Brick::pack(&voxels).unwrap())],
            bricks_in_layers,
            freed: Vec::new(),
        }
    }

    const NORMALS: [Vec3; 6] = [
        vec3(1.0, 0.0, 0.0),
        vec3(-1.0, 0.0, 0.0),
        vec3(0.0, 1.0, 0.0),
        vec3(0.0, -1.0, 0.0),
        vec3(0.0, 0.0, 1.0),
        vec3(0.0, 0.0, -1.0),
    ];

    #[test]
    fn hits_every_face() {
        const OFFSET: i32 = RING_VOXELS / 2;
        let mut world = World::default();
        world.apply(&ring(0, [11, 12, 13], 7));
        let base = [256, -512, 0];
        let center = vec3(11.5 - 256.0, 12.5 + 512.0, 13.5);
        for (face, normal) in NORMALS.into_iter().enumerate() {
            for distance in [5.0, 300.0] {
                let hit = trace(&world, base, center + normal * distance, -normal, 0.0).unwrap();
                assert_eq!(
                    (hit.voxel, hit.material),
                    ([OFFSET + 11, OFFSET + 12, OFFSET + 13], 7)
                );
                assert_eq!((hit.face, hit.level), (face as u32, 0));
                assert!((hit.t - (distance - 0.5)).abs() < 1e-3);
            }
            assert_eq!(
                trace(&world, base, center + normal * 5.0, normal, 0.0),
                None
            );
        }
    }

    #[test]
    fn rays_continue_in_coarser_rings() {
        let mut world = World::default();
        world.apply(&ring(0, [100, 0, 0], 1));
        world.apply(&ring(2, [300, 0, 0], 2));
        let x = vec3(1.0, 0.0, 0.0);
        let go = |from, coarsen| trace(&world, [0; 3], from, x, coarsen);

        let hit = go(vec3(0.0, 0.5, 0.5), 0.0).unwrap();
        assert_eq!((hit.material, hit.t), (1, 100.0));
        // The second voxel lies at 300 * 4, outside the first ring.
        let hit = go(vec3(0.0, 2.5, 0.5), 0.0).unwrap();
        assert_eq!((hit.material, hit.level, hit.t), (2, 2, 1200.0));
        // Coarsening early leaves the fine ring before its voxel.
        world.apply(&ring(2, [60, 0, 0], 3));
        let hit = trace(&world, [0; 3], vec3(0.0, 0.5, 0.5), x, 50.0).unwrap();
        assert_eq!((hit.material, hit.t), (3, 240.0));
    }
}
