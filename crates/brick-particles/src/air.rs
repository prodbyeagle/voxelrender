//! Particles that fill the air around the camera.
//!
//! They lie in boxes inside each other, each twice as wide as the last, with the same number of
//! particles that are twice as large. A box repeats in all directions, so that every place of the world
//! has its particles, although only those around the camera are looked at.

use crate::layer::{Layer, NumbersView};
use brick_core::Pod;

/// Same as in `shaders/particles.metal`.
pub const AIR_BOXES: usize = 5;
/// Particles in every box, for a layer with an amount of 100 %.
pub const AIR_COUNT: usize = 1 << 17;
/// Width of the closest box in meters. A multiple of the grid of 1.25 cm.
const SIDE: f64 = 19.2;
/// Width of the widest one, after which all of them repeat.
const REPEAT: f64 = SIDE * (1 << (AIR_BOXES - 1)) as f64;
/// Particles fall at one of so many speeds.
const SPEEDS: f64 = 16.0;

/// How far time and wind have carried everything in the air. Both are added up: a wind that changes
/// must change where particles go, and not where they are.
#[derive(Clone, Copy, Debug, Default)]
pub struct Drift {
    seconds: f64,
    /// In meters.
    blown: [f64; 2],
}

impl Drift {
    /// `wind` is in m/s, along x and z.
    pub fn advance(&mut self, seconds: f32, wind: [f32; 2]) {
        self.seconds += f64::from(seconds);
        for (blown, wind) in self.blown.iter_mut().zip(wind) {
            *blown += f64::from(seconds * wind);
        }
    }
}

/// `Air` in the shader. Lengths are in meters, and small enough to be exact.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Air {
    /// w: the seconds that have passed, starting over every hour.
    eye: [f32; 4],
    /// How far the slowest particles have come, and how much further the fastest.
    moved: [f32; 4],
    spread: [f32; 4],
    numbers: NumbersView,
}

// SAFETY: `repr(C)`, and all of it is `f32`s in whole vectors of four, so there is no padding.
unsafe impl Pod for Air {}

/// Where something is within the part of the world that repeats, in meters.
pub fn wrapped(place: [f64; 3]) -> [f32; 3] {
    place.map(|c| c.rem_euclid(REPEAT) as f32)
}

impl Air {
    /// A layer as seen from a place, in meters.
    pub fn new(layer: &Layer, drift: &Drift, eye: [f64; 3]) -> Self {
        let wrap = |meters: f64, after: f64| meters.rem_euclid(after) as f32;
        let numbers = &layer.numbers;
        let share = f64::from(numbers.wind);
        let fallen = |speed: f32| -f64::from(speed) * drift.seconds;
        let [x, z] = drift.blown.map(|blown| wrap(blown * share, REPEAT));
        let further = fallen(numbers.fall_to) - fallen(numbers.fall);
        Self {
            eye: [
                wrap(eye[0], REPEAT),
                wrap(eye[1], REPEAT),
                wrap(eye[2], REPEAT),
                wrap(drift.seconds, 3600.0),
            ],
            moved: [x, wrap(fallen(numbers.fall), REPEAT), z, 0.0],
            // Each speed takes a whole number of 16ths of it, which then is a whole number of boxes, too.
            spread: [0.0, wrap(further, REPEAT * SPEEDS), 0.0, 0.0],
            numbers: numbers.into(),
        }
    }
}
