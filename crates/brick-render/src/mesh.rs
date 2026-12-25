//! The world as rectangles, for the GPU's rasterizer. The GPU makes them from the bricks of a ring, and
//! picks those that may be seen in every frame. See `shaders/mesh.metal`.

use crate::shaders::Pipelines;
use crate::{Frame, rings::Rings};
use brick_core::Pod;
use brick_gpu::{Buffer, Commands, Device, MeshDraw, Texture};
use brick_world::{RING_CELLS, RING_LEVELS, Voxel};

/// Same as in `shaders/mesh.metal`, and the sizes of the structures there.
const CLUSTER_ROOM: usize = 1 << 18;
const QUAD_ROOM: usize = 1 << 23;
const VISIBLE_ROOM: usize = 1 << 21;
const BATCH: usize = 1024;
const CLUSTER_BYTES: usize = 48;
const GROUP: usize = 64;
/// The same for `shaders/plant_mesh.metal`.
const PLANT_SIDE: usize = 800;
const PLANT_SQUARES: usize = PLANT_SIDE * PLANT_SIDE;
const PLANT_ROOM: usize = 1 << 17;
const PLANT_BYTES: usize = 32;
/// Rings that have plants in them. Further away they are smaller than a pixel.
const PLANT_LEVELS: usize = 2;
const TILE_LEVELS: usize = 7;
/// Enough for images of 8192² pixels.
const TILE_ROOM: usize = 6 << 20;

/// `MeshStep` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct MeshStep {
    pub slot: u32,
    pub start: u32,
    /// How many layers of cells.
    pub layers: u32,
    pub level: u32,
    /// Of the ring, and the width of the squares for plants.
    pub origin: [i32; 4],
    pub first: [i32; 4],
    pub end: [i32; 4],
    /// The box of the version before, if there is one. Its slot is last, or -1.
    pub old_first: [i32; 4],
    pub old_end: [i32; 4],
    /// How many cells away the old ring starts.
    pub moved: [i32; 4],
}

// SAFETY: `repr(C)`, and every field is a 4-byte integer or an array of them, so there is no
// padding and every bit pattern is a valid value.
unsafe impl Pod for MeshStep {}
const _: () = assert!(size_of::<MeshStep>() == 7 * 16);

/// `CullStep` in the shader.
#[repr(C)]
#[derive(Clone, Copy)]
struct CullStep {
    frame: Frame,
    ring: [u32; 4],
}

// SAFETY: `repr(C)` with `Frame` (itself `Pod`) and four `u32`s after it, so there is no padding.
unsafe impl Pod for CullStep {}
const _: () = assert!(size_of::<CullStep>() == size_of::<Frame>() + 16);

pub struct Meshes {
    clusters: Buffer,
    /// The cells that clusters are in.
    places: Buffer,
    quads: Buffer,
    /// Clusters and rectangles of every slot.
    counts: Buffer,
    groups: Buffer,
    arguments: Buffer,
    visible: Buffer,
    /// Clusters that were hidden in the last frame.
    doubtful: Buffer,
    /// How far one can see in each part of the image.
    tiles: Buffer,
    indices: Buffer,
    /// What grows where, for every slot.
    plant_maps: Buffer,
    plant_models: Buffer,
    plants: Buffer,
}

impl Meshes {
    pub fn new(device: &Device, slots: usize) -> Self {
        let indices: Vec<u16> = (0..BATCH as u16)
            .flat_map(|i| [0, 1, 2, 2, 1, 3].map(|corner| i * 4 + corner))
            .collect();
        // Memory that is never touched costs nothing.
        Self {
            clusters: device.new_zeroed_buffer(slots * CLUSTER_ROOM * CLUSTER_BYTES),
            places: device.new_zeroed_buffer(slots * CLUSTER_ROOM * 4),
            quads: device.new_zeroed_buffer(slots * QUAD_ROOM * 2),
            counts: device.new_zeroed_buffer(slots * 8),
            groups: device.new_zeroed_buffer((RING_LEVELS + 1) * 16),
            arguments: device.new_zeroed_buffer(96),
            visible: device.new_zeroed_buffer(3 * VISIBLE_ROOM * 8),
            doubtful: device.new_zeroed_buffer(RING_LEVELS * CLUSTER_ROOM * 4),
            tiles: device.new_zeroed_buffer(TILE_ROOM * 4),
            indices: device.new_buffer(&indices),
            plant_maps: device.new_zeroed_buffer(slots * PLANT_SQUARES * 4),
            plant_models: device.new_buffer(&brick_plants::library().mesh_data()),
            plants: device.new_zeroed_buffer(PLANT_ROOM * PLANT_BYTES),
        }
    }

    /// Empties a slot that the GPU does not use.
    pub fn clear(&self, slot: usize) {
        self.counts.write(slot, &[[0u32; 2]]);
        self.plant_maps
            .write(slot * PLANT_SQUARES, &vec![0u32; PLANT_SQUARES]);
    }

    /// The share of a slot's room for clusters or rectangles that is used, whichever is fuller.
    pub fn used_room(&self, slot: usize) -> f32 {
        let [clusters, quads]: [u32; 2] = self.counts.read_at(slot);
        let share = |count: u32, room: usize| count as f32 / room as f32;
        share(clusters, CLUSTER_ROOM).max(share(quads, QUAD_ROOM))
    }

    /// Records making a part of a ring's rectangles.
    pub fn build(
        &self,
        commands: &mut Commands,
        pipelines: &Pipelines,
        rings: &Rings,
        mut step: MeshStep,
        spacing: i32,
    ) {
        step.origin[3] = spacing;
        if let Ok(old) = usize::try_from(step.old_first[3]) {
            if step.start == 0 && (step.level as usize) < PLANT_LEVELS {
                let size = (PLANT_SIDE, PLANT_SIDE);
                commands.dispatch(
                    &pipelines.copy_plants,
                    size,
                    &[&self.plant_maps],
                    &[],
                    &step,
                );
                commands.barrier();
            }
            // The GPU finished the old version long ago.
            let [clusters, _]: [u32; 2] = self.counts.read_at(old);
            let clusters = (clusters as usize).min(CLUSTER_ROOM);
            let share = |layer: u32| clusters * layer as usize / RING_CELLS;
            let (start, end) = (share(step.start), share(step.start + step.layers));
            step.moved[3] = start as i32;
            let buffers = [&self.clusters, &self.quads, &self.counts, &self.places];
            if end > start {
                let size = (end - start, 1);
                commands.dispatch_alongside(&pipelines.copy_mesh, size, &buffers, &[], &step);
            }
        }
        let size = (RING_CELLS, RING_CELLS * step.layers as usize);
        let buffers = [
            &rings.cells,
            &rings.bricks,
            &self.clusters,
            &self.quads,
            &self.counts,
            &self.plant_maps,
            &self.places,
        ];
        commands.dispatch_alongside(&pipelines.build_mesh, size, &buffers, &[], &step);
    }

    /// Records finding what every pixel sees. `inside` is the material around the camera, if one
    /// cannot see through it.
    pub fn draw(
        &self,
        commands: &mut Commands,
        pipelines: &Pipelines,
        (rings, plants): (&Rings, &Buffer),
        (surfaces, depth): (&Texture, &Texture),
        frame: &Frame,
        inside: Option<Voxel>,
    ) {
        let buffers = [&self.counts, &self.groups, &self.arguments];
        commands.dispatch(
            &pipelines.prepare_cull,
            (RING_LEVELS + 1, 1),
            &buffers,
            &[],
            frame,
        );
        let empty = if let Some(material) = inside {
            // Faces upwards, right in front of the camera.
            let kind = 2 | u32::from(material) << 8;
            [f64::from(0.01f32.to_bits()), f64::from(kind), 0.0, 0.0]
        } else {
            // Nothing, infinitely far away.
            [f64::from(f32::INFINITY.to_bits()), 0.0, 0.0, 0.0]
        };
        if inside.is_some() {
            commands.draw_meshes("draw_mesh", (surfaces, depth), Some(empty), &[], frame);
            return;
        }
        for round in 0..2 {
            let buffers = [
                &self.clusters,
                &self.quads,
                &self.groups,
                &self.visible,
                &self.arguments,
                &self.tiles,
                &self.doubtful,
                &self.places,
            ];
            commands.barrier();
            let levels = if round == 0 {
                0..RING_LEVELS
            } else {
                RING_LEVELS..RING_LEVELS + 1
            };
            for level in levels {
                let step = CullStep {
                    frame: *frame,
                    ring: [level as u32, round, 0, 0],
                };
                let groups = (&self.groups, level * 16);
                commands.dispatch_indirect(&pipelines.cull, groups, GROUP, &buffers, &[], &step);
            }
            if round == 1 {
                let buffers = [
                    &self.plant_maps,
                    &self.plant_models,
                    plants,
                    &self.tiles,
                    &self.plants,
                    &self.visible,
                    &self.arguments,
                ];
                for level in 0..PLANT_LEVELS {
                    let step = CullStep {
                        frame: *frame,
                        ring: [level as u32, 0, 0, 0],
                    };
                    let size = (PLANT_SIDE, PLANT_SIDE);
                    commands.dispatch_alongside(&pipelines.cull_plants, size, &buffers, &[], &step);
                }
            }
            let buffers = [&self.arguments, &self.visible, &self.groups];
            commands.dispatch(&pipelines.finish_cull, (BATCH, 1), &buffers, &[], &round);
            if round == 1 {
                commands.dispatch_alongside(
                    &pipelines.finish_cull,
                    (BATCH, 1),
                    &buffers,
                    &[],
                    &2u32,
                );
            }
            let draws = [
                MeshDraw {
                    pipeline: &pipelines.mesh,
                    buffers: &[&rings.cells, &rings.bricks, &self.visible],
                    indices: &self.indices,
                    arguments: (&self.arguments, round as usize * 32),
                },
                MeshDraw {
                    pipeline: &pipelines.plant_mesh,
                    buffers: &[&self.plants, &self.visible, plants],
                    indices: &self.indices,
                    arguments: (&self.arguments, 64),
                },
            ];
            // Plants only come with the second round.
            let draws = &draws[..=round as usize];
            let name = ["draw_mesh", "draw_rest"][round as usize];
            let clear = (round == 0).then_some(empty);
            commands.draw_meshes(name, (surfaces, depth), clear, draws, frame);
            if round == 1 {
                break;
            }
            // For the second round, and for the next frame. What the second one adds is little.
            for level in 0..TILE_LEVELS {
                let size =
                    [frame.size[0], frame.size[1]].map(|s| (s as usize).div_ceil(4 << level));
                commands.dispatch(
                    &pipelines.find_furthest,
                    (size[0], size[1]),
                    &[&self.tiles],
                    &[depth],
                    &(level as u32),
                );
            }
        }
    }
}
