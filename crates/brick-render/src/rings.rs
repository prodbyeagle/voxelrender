//! The world in GPU memory.

use brick_core::Pod;
use brick_gpu::{Buffer, Device};
use brick_world::{
    BRICK_SIZE, Brick, Cell, CellBox, MAX_BRICKS, RING_CELLS, RING_LEVELS, RingUpdate,
};
use brick_world::{Voxel, WATER_SIDE, WaterTexel, locate};

const CELLS: usize = RING_CELLS.pow(3);
const WATER_TEXELS: usize = WATER_SIDE * WATER_SIDE;
/// Room for new versions of rings while the GPU still reads the old ones.
const SPARE_SLOTS: usize = 3;
/// Frames until the GPU is certainly done with something. At most three are in flight.
const RETIRE_FRAMES: u32 = 4;
/// Bytes copied per frame while the game runs. A whole ring at once would make a frame late.
const COPY_BYTES: usize = 5 << 20;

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
}

/// A ring that is being copied.
struct Incoming {
    update: RingUpdate,
    slot: usize,
    /// How many bricks and cells are done.
    bricks: usize,
    cells: usize,
}

struct Loaded {
    origin: [i32; 3],
    filled: CellBox,
    slot: usize,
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
        }
    }

    pub fn has_room(&self) -> bool {
        self.incoming.is_none() && !self.free_slots.is_empty()
    }

    /// Starts to copy a ring. It replaces the old one a few frames later.
    pub fn apply(&mut self, update: RingUpdate) {
        let slot = self.free_slots.pop().expect("check has_room first");
        self.incoming = Some(Incoming {
            update,
            slot,
            bricks: 0,
            cells: 0,
        });
    }

    /// Copies a part of the ring that was applied last. Returns whether the world changed.
    pub fn copy(&mut self, mut bytes: usize) -> bool {
        let Some(incoming) = &mut self.incoming else {
            return false;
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
        if incoming.cells < CELLS || incoming.bricks < update.bricks.len() {
            return false;
        }
        let Incoming { update, slot, .. } = self.incoming.take().expect("it was just there");
        self.water.write(slot * WATER_TEXELS, &update.water);
        let new = Loaded {
            origin: update.origin,
            filled: update.filled,
            slot,
        };
        let old = self.loaded[update.level].replace(new);
        self.retired.push(Retired {
            frame: self.frame,
            slot: old.map(|old| old.slot),
            bricks: update.freed,
        });
        true
    }

    /// Call once per frame. Returns brick slots that nothing uses anymore.
    pub fn advance(&mut self) -> Vec<u32> {
        self.copy(COPY_BYTES);
        self.frame = self.frame.wrapping_add(1);
        for old in self
            .retired
            .extract_if(.., |old| self.frame.wrapping_sub(old.frame) > RETIRE_FRAMES)
        {
            self.free_slots.extend(old.slot);
            self.released.extend(old.bricks);
        }
        std::mem::take(&mut self.released)
    }

    /// Reclaims everything that was replaced, without waiting. Only while the GPU is idle.
    pub fn retire_all(&mut self) -> Vec<u32> {
        self.copy(usize::MAX);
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
