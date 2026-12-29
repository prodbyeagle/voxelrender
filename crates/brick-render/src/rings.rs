//! The world in GPU memory.

use crate::{RETIRE_FRAMES, mesh::MeshStep};
use brick_core::Pod;
use brick_core::trace::{self, Lane};
use brick_gpu::{Buffer, Device};
use brick_world::{
    BRICK_SIZE, Brick, Cell, CellBox, MAX_BRICKS, RING_CELLS, RING_LEVELS, RingUpdate,
};
use brick_world::{Voxel, WATER_SIDE, WaterTexel, locate};
use std::time::Instant;

const CELLS: usize = RING_CELLS.pow(3);
const WATER_TEXELS: usize = WATER_SIDE * WATER_SIDE;
/// Room for new versions of rings while the GPU still reads the old ones.
pub const SPARE_SLOTS: usize = 3;
/// Bytes copied per frame while the game runs. A whole ring at once would make a frame late.
const COPY_BYTES: usize = 20 << 20;
/// New bricks that get their rectangles per frame, in whole layers of cells. Only these take the GPU
/// time: layers without any, and what is taken over from the last version, cost next to nothing.
const MESH_BRICKS: usize = 5000;
/// How many frames before there is room for another ring it should be built. Building takes about
/// that long. Rings built earlier are centered on where the viewer was, and are late when it is fast.
const PREPARE_FRAMES: usize = 8;

/// `Ring` in `shaders/common.metal`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct RingView {
    origin: [i32; 4],
    low: [f32; 4],
    first: [i32; 4],
    end: [i32; 4],
}

unsafe impl Pod for RingView {}

pub struct Rings {
    pub cells: Buffer,
    pub bricks: Buffer,
    /// A map of the water for every slot. See `shaders/water.metal`.
    pub water: Buffer,
    loaded: [Option<Loaded>; RING_LEVELS],
    free_slots: Vec<usize>,
    retired: Vec<Retired>,
    /// Brick slots that can be used again.
    released: Vec<u32>,
    frame: u32,
    incoming: Option<Incoming>,
    /// Rings in use that have no rectangles yet.
    unmeshed: Vec<MeshStep>,
    /// Slots that start over with their rectangles.
    pub fresh: Vec<usize>,
}

/// A ring that is being copied.
struct Incoming {
    update: RingUpdate,
    slot: usize,
    /// How many bricks and cells are done.
    bricks: usize,
    cells: usize,
    /// Up to which layer of cells there are rectangles.
    layer: usize,
}

impl Incoming {
    /// Whether the GPU has all it needs for the rectangles of the layers up to `end`. That includes
    /// the layer after them, which decides what can be seen of the last one.
    fn can_mesh(&self, end: usize) -> bool {
        let layers = (end + 1).min(RING_CELLS);
        self.bricks == self.update.bricks.len() && self.cells >= layers * RING_CELLS * RING_CELLS
    }

    /// How many of the next layers get their rectangles in one frame. At least one, if any are left.
    fn next_layers(&self) -> usize {
        let mut bricks = 0;
        let left = self.update.bricks_in_layers[self.layer..].iter();
        let fits = left.take_while(|count| {
            bricks += **count;
            bricks <= MESH_BRICKS
        });
        fits.count().max(1).min(RING_CELLS - self.layer)
    }

    /// About how many more frames it takes until the ring is in use.
    fn frames_left(&self) -> usize {
        let copies = (self.update.bricks.len() - self.bricks) * size_of::<Brick>()
            + (CELLS - self.cells) * size_of::<Cell>();
        let bricks: usize = self.update.bricks_in_layers[self.layer..].iter().sum();
        copies / COPY_BYTES + bricks / MESH_BRICKS
    }
}

fn mesh_step(
    update: &RingUpdate,
    old: Option<&Loaded>,
    slot: usize,
    (start, layers): (usize, usize),
) -> MeshStep {
    let cell = (BRICK_SIZE as i32) << update.level;
    let mut old_box = [[0, 0, 0, -1], [0; 4]];
    let mut moved = [0; 4];
    if let Some(old) = old {
        for a in 0..3 {
            moved[a] = (old.origin[a] - update.origin[a]) / cell;
            (0..2).for_each(|i| old_box[i][a] = old.filled[i][a] + moved[a]);
        }
        old_box[0][3] = old.slot as i32;
    }
    let [first, end] = &update.filled;
    let extend = |v: &[i32; 3]| [v[0], v[1], v[2], 0];
    MeshStep {
        slot: slot as u32,
        start: start as u32,
        layers: layers as u32,
        level: update.level as u32,
        // `Meshes` knows the squares.
        origin: extend(&update.origin),
        first: extend(first),
        end: extend(end),
        old_first: old_box[0],
        old_end: old_box[1],
        moved,
    }
}

/// What is there of one level of detail, for the debug menu.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RingState {
    pub level: usize,
    /// The share of its cells that is filled, along the axis with the fewest.
    pub filled: f32,
    /// How many cells the viewer is away from its middle. From about 17 on, the next level has to
    /// stand in for a part of it.
    pub off_center: f32,
    /// The share of the room for clusters or rectangles that is used, whichever is fuller. What does
    /// not fit is missing from the image.
    pub used_room: f32,
    /// Whether a new version of it is on its way to the GPU.
    pub is_arriving: bool,
}

struct Loaded {
    origin: [i32; 3],
    filled: CellBox,
    slot: usize,
    /// The frame that made the last of its rectangles.
    frame: u32,
}

struct Retired {
    frame: u32,
    slot: Option<usize>,
    bricks: Vec<u32>,
}

impl Rings {
    pub fn new(device: &Device) -> Self {
        let slots = RING_LEVELS + SPARE_SLOTS;
        Self {
            cells: device.new_zeroed_buffer(slots * CELLS * size_of::<Cell>()),
            // Memory that is never touched costs nothing.
            bricks: device.new_zeroed_buffer(MAX_BRICKS * size_of::<Brick>()),
            water: device.new_zeroed_buffer(slots * WATER_TEXELS * size_of::<WaterTexel>()),
            loaded: Default::default(),
            free_slots: (0..slots).collect(),
            retired: Vec::new(),
            released: Vec::new(),
            frame: 0,
            incoming: None,
            unmeshed: Vec::new(),
            fresh: Vec::new(),
        }
    }

    pub fn has_room(&self) -> bool {
        self.incoming.is_none() && !self.free_slots.is_empty()
    }

    /// Whether there will be room in a few frames, so that the next ring should be built now.
    pub fn will_have_room(&self) -> bool {
        let is_nearly_done = |i: &Incoming| i.frames_left() <= PREPARE_FRAMES;
        self.incoming.as_ref().is_none_or(is_nearly_done)
    }

    /// Starts to copy a ring. It replaces the old one a few frames later.
    pub fn apply(&mut self, update: RingUpdate) {
        let slot = self.free_slots.pop().expect("check has_room first");
        self.incoming = Some(Incoming {
            update,
            slot,
            bricks: 0,
            cells: 0,
            layer: 0,
        });
        self.fresh.push(slot);
    }

    /// Copies a part of the ring that was applied last.
    fn copy(&mut self, mut bytes: usize) {
        let Some(incoming) = &mut self.incoming else {
            return;
        };
        let update = &incoming.update;
        let count = (bytes / size_of::<Brick>()).min(update.bricks.len() - incoming.bricks);
        for (index, brick) in &update.bricks[incoming.bricks..][..count] {
            self.bricks
                .write(*index as usize, std::slice::from_ref(brick));
        }
        incoming.bricks += count;
        bytes -= count * size_of::<Brick>();
        let count = (bytes / size_of::<Cell>()).min(CELLS - incoming.cells);
        self.cells.write(
            incoming.slot * CELLS + incoming.cells,
            &update.cells[incoming.cells..][..count],
        );
        incoming.cells += count;
    }

    /// What has to be done before the next frame can show the world.
    pub fn missing_meshes(&mut self) -> Vec<MeshStep> {
        let mut steps = std::mem::take(&mut self.unmeshed);
        steps.retain(|step| {
            let is_used = |ring: &Loaded| ring.slot == step.slot as usize;
            self.loaded.iter().flatten().any(is_used)
        });
        steps
    }

    /// Copies the next part of the ring that was applied last, and returns the layers that get their
    /// rectangles in this frame. Starts before all of it is there, which gets the ring into view
    /// earlier.
    pub fn next_mesh(&mut self) -> Option<MeshStep> {
        let copying = Instant::now();
        self.copy(COPY_BYTES);
        trace::since(Lane::Main, "Ringe kopieren", None, copying);
        let incoming = self.incoming.as_mut()?;
        let layers = incoming.next_layers();
        if layers == 0 || !incoming.can_mesh(incoming.layer + layers) {
            return None;
        }
        let old = self.loaded[incoming.update.level].as_ref();
        // What it has can only be taken over once the GPU has made all of it.
        if old.is_some_and(|old| self.frame.wrapping_sub(old.frame) < RETIRE_FRAMES as u32) {
            return None;
        }
        let layer = incoming.layer;
        incoming.layer += layers;
        Some(mesh_step(
            &incoming.update,
            old,
            incoming.slot,
            (layer, layers),
        ))
    }

    /// Replaces the old version of a ring by the one that was copied.
    fn swap(&mut self) {
        let Incoming { update, slot, .. } = self.incoming.take().expect("a ring was copied");
        self.water.write(slot * WATER_TEXELS, &update.water);
        let new = Loaded {
            origin: update.origin,
            filled: update.filled,
            slot,
            frame: self.frame,
        };
        let old = self.loaded[update.level].replace(new);
        self.retired.push(Retired {
            frame: self.frame,
            slot: old.map(|old| old.slot),
            bricks: update.freed,
        });
    }

    /// Call once per frame. Returns brick slots that nothing uses anymore.
    pub fn advance(&mut self) -> Vec<u32> {
        if self
            .incoming
            .as_ref()
            .is_some_and(|i| i.layer == RING_CELLS)
        {
            self.swap();
        }
        self.frame = self.frame.wrapping_add(1);
        for old in self.retired.extract_if(.., |old| {
            self.frame.wrapping_sub(old.frame) > RETIRE_FRAMES as u32
        }) {
            self.free_slots.extend(old.slot);
            self.released.extend(old.bricks);
        }
        std::mem::take(&mut self.released)
    }

    /// Reclaims everything that was replaced, without waiting. Only while the GPU is idle.
    pub fn retire_all(&mut self) -> Vec<u32> {
        self.copy(usize::MAX);
        if let Some(incoming) = &self.incoming {
            let slot = incoming.slot;
            // It may have some of its rectangles already.
            if incoming.layer > 0 {
                self.fresh.push(slot);
            }
            // A ring that was replaced before any frame showed it may have left its slot to this one.
            self.unmeshed.retain(|step| step.slot as usize != slot);
            let step = mesh_step(&incoming.update, None, slot, (0, RING_CELLS));
            self.unmeshed.push(step);
            self.swap();
        }
        for old in self.retired.drain(..) {
            self.free_slots.extend(old.slot);
            self.released.extend(old.bricks);
        }
        std::mem::take(&mut self.released)
    }

    /// The finest voxel at a world position, or `None` if that ring is not loaded there.
    pub fn find(&self, at: [i32; 3]) -> Option<Voxel> {
        let ring = self.loaded[0].as_ref()?;
        let (cell, voxel) = locate(ring.origin, ring.filled, at)?;
        let cell: Cell = self.cells.read_at(ring.slot * CELLS + cell);
        Some(match cell.as_brick() {
            Some(brick) => self.bricks.read_at::<Brick>(brick).get(voxel),
            None => cell.as_uniform().unwrap_or(0),
        })
    }

    /// The share of the first `levels` rings that is loaded and has a place well inside.
    pub fn coverage(&self, at: [i32; 3], levels: usize) -> f32 {
        let share = |(level, ring): (usize, &Option<Loaded>)| {
            let Some(ring) = ring else { return 0.0 };
            let size = (RING_CELLS * BRICK_SIZE) as i32;
            let margin = size / 8;
            let is_inside = (0..3).all(|a| {
                let inside = (at[a] - ring.origin[a]) >> level;
                (margin..size - margin).contains(&inside)
            });
            let [first, end] = ring.filled;
            let filled = (0..3).map(|a| (end[a] - first[a]) as f32 / RING_CELLS as f32);
            if is_inside { filled.product() } else { 0.0 }
        };
        let rings = self.loaded[..levels].iter().enumerate();
        rings.map(share).sum::<f32>() / levels as f32
    }

    /// The state of every ring that is loaded. `used_room` belongs to a slot, see `Meshes`.
    pub fn states(&self, at: [i32; 3], used_room: impl Fn(usize) -> f32) -> Vec<RingState> {
        let arriving = self.incoming.as_ref().map(|i| i.update.level);
        let rings = self.loaded.iter().enumerate();
        let rings = rings.filter_map(|(level, ring)| Some((level, ring.as_ref()?)));
        rings
            .map(|(level, ring)| {
                let cell = ((BRICK_SIZE as i32) << level) as f32;
                let middle = RING_CELLS as f32 / 2.0;
                let square = |a: usize| {
                    let from_corner = (at[a] - ring.origin[a]) as f32 / cell;
                    (from_corner - middle).powi(2)
                };
                let [first, end] = ring.filled;
                let filled = (0..3).map(|a| end[a] - first[a]).min().unwrap_or(0);
                RingState {
                    level,
                    filled: filled as f32 / RING_CELLS as f32,
                    off_center: (0..3).map(square).sum::<f32>().sqrt(),
                    used_room: used_room(ring.slot),
                    is_arriving: arriving == Some(level),
                }
            })
            .collect()
    }

    /// The rings as shaders see them, without those past `levels`.
    pub fn views(&self, base: [i32; 3], levels: usize) -> [RingView; RING_LEVELS] {
        let last = self.loaded[..levels].iter().rposition(Option::is_some);
        std::array::from_fn(|level| match &self.loaded[level] {
            Some(ring) if level < levels => {
                let low = |a: usize| (ring.origin[a] - base[a]) as f32;
                let state = if last == Some(level) { 2.0 } else { 1.0 };
                let [first, end] = ring.filled;
                let extend = |v: [i32; 3], w| [v[0], v[1], v[2], w];
                RingView {
                    origin: extend(ring.origin, 0),
                    low: [low(0), low(1), low(2), state],
                    first: extend(first, (ring.slot * CELLS) as i32),
                    end: extend(end, ring.slot as i32),
                }
            }
            _ => RingView::default(),
        })
    }
}

#[cfg(test)]
#[path = "rings.tests.rs"]
mod tests;
