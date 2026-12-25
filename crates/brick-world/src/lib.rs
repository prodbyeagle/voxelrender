//! The voxel world: materials, bricks, rings of detail around the viewer, and a CPU ray tracer.

mod brick;
mod material;
mod ring;
mod scale;
mod trace;
mod water;

pub use brick::{
    BRICK_SIZE, BRICK_VOXELS, Brick, Cell, PALETTE_SIZE, PaletteOverflow, Voxels, voxel_index,
};
pub use material::{DEFAULT_MATERIALS, Material, PLANT, Voxel, is_plant, materials};
pub use material::{MIX_STEPS, main_material, mix, unmix};
pub use material::{find_material, parse_materials};
pub use ring::{
    CellBox, MAX_BRICKS, RING_CELLS, RING_LEVELS, RING_VOXELS, RingUpdate, World, cell_index,
    locate, measure_empty_space,
};
pub use scale::Scale;
pub use trace::{Hit, trace};
pub use water::{WATER_SIDE, Water, WaterTexel};
