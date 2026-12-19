//! 8³ voxels packed into 352 bytes, in the exact layout the shaders read.

use crate::Voxel;
use bs_core::Pod;

pub const BRICK_SIZE: usize = 8;
pub const BRICK_VOXELS: usize = BRICK_SIZE.pow(3);
const PALETTE_SIZE: usize = 16;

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
/// Bit 31 marks cells without a brick. They hold their material in the low 16 bits and, if empty,
/// a skip distance above it. Other cells hold a brick index.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell(u32);

unsafe impl Pod for Cell {}

impl Cell {
    pub const EMPTY: Self = Self::empty(1);
    pub const MAX_SKIP: u32 = 64;
    const UNIFORM: u32 = 1 << 31;

    /// An empty cell with nothing solid less than `skip` cells away along any axis or diagonal.
    /// Rays use this to cross open space quickly. The smallest distance, 1, says nothing.
    pub const fn empty(skip: u32) -> Self {
        assert!(skip >= 1 && skip <= Self::MAX_SKIP);
        Self(Self::UNIFORM | skip << 16)
    }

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

    pub fn as_uniform(self) -> Option<Voxel> {
        (self.0 & Self::UNIFORM != 0).then_some(self.0 as Voxel)
    }

    pub fn as_brick(self) -> Option<usize> {
        (self.0 & Self::UNIFORM == 0).then_some(self.0 as usize)
    }

    /// The skip distance, if the cell is empty.
    pub fn as_empty(self) -> Option<u32> {
        (self.as_uniform() == Some(0)).then_some(self.0 >> 16 & 0xFF)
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
        assert_eq!(Cell::empty(64).as_uniform(), Some(0));
        assert_eq!(Cell::empty(64).as_empty(), Some(64));
        assert_eq!(Cell::uniform(0), Cell::EMPTY);
        assert_eq!(Cell::uniform(7).as_empty(), None);
        assert_eq!(Cell::uniform(u16::MAX).as_uniform(), Some(u16::MAX));
        assert_eq!(Cell::uniform(1).as_brick(), None);
        assert_eq!(Cell::brick(0).as_brick(), Some(0));
        assert_eq!(Cell::brick(0).as_uniform(), None);
    }
}
