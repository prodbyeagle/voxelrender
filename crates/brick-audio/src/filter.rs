//! Filters that take one sample at a time.

use crate::RATE;
use std::f32::consts::TAU;

/// The share of the way that a smoothed value goes in each sample, for a limit in hertz.
pub fn one_pole(hz: f32) -> f32 {
    1.0 - (-TAU * hz / RATE).exp()
}

/// The settings of a [`Filter`]: a frequency, and how much it resonates there. 0.7 is neutral.
#[derive(Clone, Copy, Debug, Default)]
pub struct Tuning {
    g: f32,
    k: f32,
    scale: f32,
}

impl Tuning {
    pub fn new(hz: f32, resonance: f32) -> Self {
        let g = (std::f32::consts::PI * hz.clamp(10.0, RATE * 0.45) / RATE).tan();
        let k = 1.0 / resonance;
        Self {
            g,
            k,
            scale: 1.0 / (1.0 + g * (g + k)),
        }
    }
}

/// A state variable filter. It stays stable while its frequency changes, however quickly.
#[derive(Clone, Copy, Debug, Default)]
pub struct Filter {
    a: f32,
    b: f32,
}

impl Filter {
    /// Returns the low, middle and high part of the sound.
    pub fn split(&mut self, x: f32, t: &Tuning) -> [f32; 3] {
        let high = (x - (t.g + t.k) * self.a - self.b) * t.scale;
        let band = self.a + t.g * high;
        let low = self.b + t.g * band;
        self.a = band + t.g * high;
        self.b = low + t.g * band;
        [low, band * t.k, high]
    }

    pub fn low(&mut self, x: f32, tuning: &Tuning) -> f32 {
        self.split(x, tuning)[0]
    }

    pub fn band(&mut self, x: f32, tuning: &Tuning) -> f32 {
        self.split(x, tuning)[1]
    }

    pub fn high(&mut self, x: f32, tuning: &Tuning) -> f32 {
        self.split(x, tuning)[2]
    }
}
