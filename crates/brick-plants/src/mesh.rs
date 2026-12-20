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
    use crate::{SHAPES, library};

    #[test]
    fn rectangles_cover_every_open_side_once() {
        let model = &library().models[0];
        let data = library().mesh_data();
        let width = 32;
        let solid = |x: i32, y: i32, z: i32| {
            let inside = (0..width).contains(&x)
                && (0..width).contains(&z)
                && (0..model.height as i32).contains(&y);
            inside && model.voxels[(x + width * (z + width * y)) as usize] != 0
        };
        // The tops of all voxels of the first model.
        let mut open = 0;
        for y in 0..model.height as i32 {
            for z in 0..width {
                for x in 0..width {
                    open += usize::from(solid(x, y, z) && !solid(x, y + 1, z));
                }
            }
        }
        let quads = &data[data[2] as usize..data[3] as usize];
        let mut covered = 0;
        for quad in quads {
            let [y, x, z] = [0, 6, 12].map(|shift| (quad >> shift & 63) as i32);
            for dz in 0..=(quad >> 22 & 15) as i32 {
                for dx in 0..=(quad >> 18 & 15) as i32 {
                    assert!(solid(x + dx, y, z + dz));
                    covered += usize::from(!solid(x + dx, y + 1, z + dz));
                }
            }
        }
        assert_eq!(covered, open);
        for (i, shape) in SHAPES.iter().enumerate() {
            let count = |mip| data[(i * 12 + mip) * 8 + 6] - data[(i * 12 + mip) * 8];
            println!("{}: {:?}", shape.name, [0, 1, 2, 3].map(count));
        }
    }
}
