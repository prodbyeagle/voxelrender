//! The voxel world: materials, bricks, rings of detail around the viewer, and a CPU ray tracer.

mod brick;
mod material;
mod ring;
mod trace;

pub use brick::{BRICK_SIZE, BRICK_VOXELS, Brick, Cell, PaletteOverflow, Voxels, voxel_index};
pub use material::{DEFAULT_MATERIALS, Material, Voxel, materials};
pub use material::{find_material, parse_materials};
pub use ring::{
    CellBox, MAX_BRICKS, RING_CELLS, RING_LEVELS, RING_VOXELS, RingUpdate, World, cell_index,
    locate, measure_empty_space,
};
pub use trace::{Hit, trace};

/// Edge length of a voxel in meters.
pub const VOXEL_METERS: f32 = 0.05;
