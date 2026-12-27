//! Tells in words where the player is.

use brick_gen::Terrain;
use brick_render::Camera;

/// Where the camera is and what time it is there.
pub fn describe(terrain: &Terrain, camera: &Camera, time: f32) -> String {
    let [x, _, z] = camera.voxel();
    let minutes = (time * 60.0) as u32 % (24 * 60);
    let biome = &terrain.biome_at(x, z).name;
    format!("{biome}  ·  {}:{:02} Uhr", minutes / 60, minutes % 60)
}
