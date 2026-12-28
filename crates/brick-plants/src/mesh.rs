//! Models of plants as rectangles, for the GPU's rasterizer.

use crate::canvas::WIDTH;
use crate::{Library, MIPS, shrink};

/// Sides of voxels: towards positive x, negative x, positive y and so on.
const SIDES: usize = 6;
/// Longest edge of a rectangle. Short ones follow the bend of a plant in the wind.
const LONGEST: usize = 16;

impl Library {
    /// For every model and each of its sizes: where the rectangles of each side start, where the last
    /// ones end, and an unused number. Then come the rectangles, which `shaders/plants.metal` explains.
    pub fn mesh_data(&self) -> Vec<u32> {
        let mut data = vec![0; self.models.len() * MIPS * (SIDES + 2)];
        for (i, model) in self.models.iter().enumerate() {
            let mut voxels = model.voxels.clone();
            let mut width = WIDTH;
            for mip in 0..MIPS {
                if mip > 0 {
                    voxels = shrink(&voxels, width);
                    width /= 2;
                }
                let header = (i * MIPS + mip) * (SIDES + 2);
                for side in 0..SIDES {
                    data[header + side] = data.len() as u32;
                    add_side(&voxels, width, side, &mut data);
                }
                data[header + SIDES] = data.len() as u32;
            }
        }
        data
    }
}

/// Covers everything that shows on one side of a model.
fn add_side(voxels: &[u16], width: usize, side: usize, data: &mut Vec<u32>) {
    let size = [width, voxels.len() / (width * width), width];
    let is_solid = |at: [usize; 3]| voxels[at[0] + width * (at[2] + width * at[1])] != 0;
    let axis = side / 2;
    let [b, c] = [[1, 2], [0, 2], [0, 1]][axis];
    for slice in 0..size[axis] {
        let front = match side % 2 {
            0 => Some(slice + 1).filter(|s| *s < size[axis]),
            _ => slice.checked_sub(1),
        };
        let place = |slice, i, j| {
            let mut at = [0; 3];
            (at[axis], at[b], at[c]) = (slice, i, j);
            at
        };
        // Rectangles must cover what shows, and may cover what is hidden in front of them.
        let solid = |i, j| is_solid(place(slice, i, j));
        let mut open: Vec<bool> = (0..size[b] * size[c])
            .map(|n| (n % size[b], n / size[b]))
            .map(|(i, j)| solid(i, j) && !front.is_some_and(|s| is_solid(place(s, i, j))))
            .collect();
        for j in 0..size[c] {
            for i in 0..size[b] {
                if !open[i + j * size[b]] {
                    continue;
                }
                let end = size[b].min(i + LONGEST);
                let run = (i..end).take_while(|i| solid(*i, j));
                let last = run.filter(|i| open[i + j * size[b]]).last().unwrap_or(i);
                let mut bottom = j;
                for k in j + 1..size[c].min(j + LONGEST) {
                    if !(i..=last).all(|i| solid(i, k)) {
                        break;
                    }
                    if (i..=last).any(|i| open[i + k * size[b]]) {
                        bottom = k;
                    }
                }
                for k in j..=bottom {
                    open[k * size[b]..][i..=last].fill(false);
                }
                let parts = [slice, i, j].map(|v| v as u32);
                let sizes = [last - i, bottom - j].map(|v| v as u32);
                data.push(
                    parts[0]
                        | parts[1] << 6
                        | parts[2] << 12
                        | sizes[0] << 18
                        | sizes[1] << 22
                        | (side as u32) << 26,
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::SIDES;
    use crate::canvas::WIDTH;
    use crate::{MIPS, library, shrink};
    use std::collections::HashSet;

    /// Rectangles of one side may overlap, so only holes and what lies outside of a model count.
    #[test]
    fn rectangles_cover_every_open_side() {
        let data = library().mesh_data();
        let sizes = library()
            .models
            .iter()
            .enumerate()
            .flat_map(|(number, model)| {
                let mut voxels = model.voxels.clone();
                let mut width = WIDTH;
                (0..MIPS).map(move |mip| {
                    if mip > 0 {
                        voxels = shrink(&voxels, width);
                        width /= 2;
                    }
                    (number, mip, width, voxels.clone())
                })
            });
        for (number, mip, width, voxels) in sizes {
            let size = [width, voxels.len() / (width * width), width].map(|s| s as i32);
            let solid = |[x, y, z]: [i32; 3]| {
                let inside = [x, y, z].iter().zip(size).all(|(c, s)| (0..s).contains(c));
                inside && voxels[(x + size[0] * (z + size[2] * y)) as usize] != 0
            };
            let header = (number * MIPS + mip) * (SIDES + 2);
            for side in 0..SIDES {
                let axis = side / 2;
                let [b, c] = [[1, 2], [0, 2], [0, 1]][axis];
                let mut covered = HashSet::new();
                for quad in &data[data[header + side] as usize..data[header + side + 1] as usize] {
                    let [slice, i, j, wide, high] =
                        [(0, 63), (6, 63), (12, 63), (18, 15), (22, 15)]
                            .map(|(shift, mask)| (quad >> shift & mask) as i32);
                    for (dj, di) in (0..=high).flat_map(|dj| (0..=wide).map(move |di| (dj, di))) {
                        let mut at = [0; 3];
                        (at[axis], at[b], at[c]) = (slice, i + di, j + dj);
                        assert!(
                            solid(at),
                            "model {number}.{mip}, side {side}: {at:?} is air"
                        );
                        covered.insert(at);
                    }
                }
                for n in 0..size.iter().product() {
                    let at = [n % size[0], n / (size[0] * size[2]), n / size[0] % size[2]];
                    let mut front = at;
                    front[axis] += if side % 2 == 0 { 1 } else { -1 };
                    let is_open = solid(at) && !solid(front);
                    assert!(
                        !is_open || covered.contains(&at),
                        "model {number}.{mip}, side {side}: {at:?} is not covered"
                    );
                }
            }
        }
    }
}
