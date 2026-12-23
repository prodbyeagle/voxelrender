//! Counts holes in the world: places where the rectangles do not show land that the rings hold. For
//! tests, for measuring flights, and for the debug menu. See `shaders/coverage.metal`.

use crate::Frame;
use brick_core::Pod;
use brick_gpu::{Buffer, Device};
use brick_world::RING_LEVELS;

/// Frames until the GPU is certainly done with one. At most three are in flight.
const FRAMES: usize = 4;

/// What one frame showed, in pixels. `Holes` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Holes {
    /// How many pixels were looked at.
    pub looked: u32,
    /// Land that no level of detail draws.
    pub missing: u32,
    /// Gaps between two levels whose surfaces differ in height.
    pub cracks: u32,
    /// Not holes: pixels where a coarser level stands in for one that is not there yet.
    pub coarser: u32,
    /// Missing land and cracks by the level that should have been there.
    pub levels: [u32; RING_LEVELS],
}

// SAFETY: `repr(C)` and only `u32`s, so there is no padding and every bit pattern is valid.
unsafe impl Pod for Holes {}

/// `HolesStep` in the shader.
#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct HolesStep {
    pub frame: Frame,
    pub grid: [u32; 4],
}

// SAFETY: `repr(C)` with `Frame` (itself `Pod`) and four `u32`s after it, so there is no padding.
unsafe impl Pod for HolesStep {}
const _: () = assert!(size_of::<HolesStep>() == size_of::<Frame>() + 16);

pub(crate) struct Counter {
    pub counts: Buffer,
    /// Whether to count in views that do not show holes.
    pub on: bool,
    /// Pixels between rays along each axis, in those views.
    pub spacing: u32,
    /// Which of the last frames were counted.
    pending: [bool; FRAMES],
    latest: Option<Holes>,
}

impl Counter {
    pub fn new(device: &Device) -> Self {
        Self {
            counts: device.new_zeroed_buffer(FRAMES * size_of::<Holes>()),
            on: false,
            spacing: 1,
            pending: [false; FRAMES],
            latest: None,
        }
    }

    /// Reads what was counted `FRAMES` frames ago, and returns the place for a new frame.
    pub fn advance(&mut self, index: u32, counts: bool) -> usize {
        let place = index as usize % FRAMES;
        self.latest = self.pending[place].then(|| self.counts.read_at(place));
        self.pending[place] = counts;
        if counts {
            self.counts.write(place, &[Holes::default()]);
        }
        place
    }

    pub fn latest(&self) -> Option<Holes> {
        self.latest
    }
}
