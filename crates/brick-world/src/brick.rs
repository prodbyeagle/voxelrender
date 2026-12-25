//! 8³ voxels packed into 352 bytes, in the exact layout the shaders read.

use crate::Voxel;
use brick_core::Pod;

pub const BRICK_SIZE: usize = 8;
pub const BRICK_VOXELS: usize = BRICK_SIZE.pow(3);
pub const PALETTE_SIZE: usize = 16;

/// Unpacked voxels, ordered by [`voxel_index`].
pub type Voxels = [Voxel; BRICK_VOXELS];

pub fn voxel_index(x: usize, y: usize, z: usize) -> usize {
    x + BRICK_SIZE * (y + BRICK_SIZE * z)
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Brick {
    /// One bit per voxel, set if solid.
    mask: [u32; 16],
    /// Four bits per voxel, indexing the palette.
    indices: [[u32; 8]; 8],
    palette: [Voxel; PALETTE_SIZE],
}

unsafe impl Pod for Brick {}

#[derive(Debug, PartialEq)]
pub struct PaletteOverflow;

impl Brick {
    /// Fails if the voxels use more than 16 different solid materials.
    pub fn pack(voxels: &Voxels) -> Result<Self, PaletteOverflow> {
        let mut brick = Self::default();
        let mut used = 0;
        // Neighbors are mostly alike, so try the last material first.
        let (mut last, mut last_slot) = (0, 0);
        for (i, voxel) in voxels.iter().enumerate().filter(|(_, v)| **v != 0) {
            if *voxel != last {
                let known = brick.palette[..used].iter().position(|p| p == voxel);
                last_slot = match known {
                    Some(slot) => slot,
                    None if used == PALETTE_SIZE => return Err(PaletteOverflow),
                    None => {
                        brick.palette[used] = *voxel;
                        used += 1;
                        used - 1
                    }
                };
                last = *voxel;
            }
            brick.mask[i / 32] |= 1 << (i % 32);
            brick.indices[i / 64][i / 8 % 8] |= (last_slot as u32) << (i % 8 * 4);
        }
        Ok(brick)
    }

    pub fn get(&self, index: usize) -> Voxel {
        if self.mask[index / 32] >> (index % 32) & 1 == 0 {
            return 0;
        }
        self.palette[(self.indices[index / 64][index / 8 % 8] >> (index % 8 * 4) & 15) as usize]
    }
}

/// What fills one cell of a ring, in four bytes: nothing, a single material, or a brick.
///
/// Cells without a brick have bit 31 set. Of those, empty ones have bit 30 set too, and solid ones
/// hold their material in the low 16 bits. Other cells hold a brick index.
///
/// Empty cells also know how far rays can go: for each of the eight diagonal directions, three
/// bits choose from [`Cell::SKIPS`] the size of a cube of empty cells that starts here.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell(u32);

unsafe impl Pod for Cell {}

impl Cell {
    /// Says nothing about the cells around it.
    pub const EMPTY: Self = Self(Self::UNIFORM | Self::AIR);
    /// Sizes of empty cubes that a cell can tell apart.
    pub const SKIPS: [i32; 8] = [1, 2, 3, 5, 8, 14, 24, 40];
    const UNIFORM: u32 = 1 << 31;
    const AIR: u32 = 1 << 30;

    pub fn uniform(voxel: Voxel) -> Self {
        match voxel {
            0 => Self::EMPTY,
            _ => Self(Self::UNIFORM | u32::from(voxel)),
        }
    }

    pub fn brick(index: usize) -> Self {
        let index = u32::try_from(index).expect("too many bricks");
        assert!(index < Self::UNIFORM, "too many bricks");
        Self(index)
    }

    pub fn is_empty(self) -> bool {
        self.0 & Self::EMPTY.0 == Self::EMPTY.0
    }

    pub fn as_uniform(self) -> Option<Voxel> {
        match self.0 & Self::UNIFORM {
            0 => None,
            _ if self.is_empty() => Some(0),
            _ => Some(self.0 as Voxel),
        }
    }

    pub fn as_brick(self) -> Option<usize> {
        (self.0 & Self::UNIFORM == 0).then_some(self.0 as usize)
    }

    /// The size of the empty cube that starts at this empty cell. Bits 0, 1 and 2 of `octant` are
    /// set if it extends towards positive x, y and z.
    pub fn skip(self, octant: usize) -> i32 {
        debug_assert!(self.is_empty());
        Self::SKIPS[(self.0 >> (3 * octant) & 7) as usize]
    }

    /// Sets the choices from [`Cell::SKIPS`] of an empty cell, three bits for each octant.
    pub(crate) fn set_skips(&mut self, skips: u32) {
        debug_assert!(self.is_empty() && skips >> 24 == 0);
        self.0 = Self::EMPTY.0 | skips;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_matches_the_shader() {
        assert_eq!(size_of::<Brick>(), 352);
    }

    #[test]
    fn packing_round_trips() {
        let voxels: Voxels = std::array::from_fn(|i| (i * 7 % 17) as Voxel * 1000);
        let brick = Brick::pack(&voxels).unwrap();
        assert!((0..BRICK_VOXELS).all(|i| brick.get(i) == voxels[i]));
    }

    #[test]
    fn seventeen_materials_do_not_fit() {
        let voxels: Voxels = std::array::from_fn(|i| (i % 17) as Voxel + 1);
        assert_eq!(Brick::pack(&voxels), Err(PaletteOverflow));
    }

    #[test]
    fn cells_keep_their_kind() {
        let mut empty = Cell::EMPTY;
        empty.set_skips(7 << 21);
        assert_eq!((empty.skip(7), empty.skip(6)), (40, 1));
        assert_eq!((empty.as_uniform(), empty.as_brick()), (Some(0), None));
        assert_eq!(Cell::uniform(0), Cell::EMPTY);
        assert_eq!(Cell::uniform(u16::MAX).as_uniform(), Some(u16::MAX));
        assert!(!Cell::uniform(u16::MAX).is_empty());
        assert_eq!(Cell::uniform(1).as_brick(), None);
        assert_eq!(Cell::brick(0).as_brick(), Some(0));
        assert_eq!(Cell::brick(0).as_uniform(), None);
    }
}
