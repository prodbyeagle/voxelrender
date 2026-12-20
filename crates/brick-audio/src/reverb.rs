//! The echo of a room: eight delay lines that feed each other.

use crate::{RATE, filter::one_pole};

const LINES: usize = 8;
/// In samples, without common factors, so that echoes do not pile up.
const LENGTHS: [usize; LINES] = [1433, 1601, 1867, 2053, 2251, 2399, 2617, 2819];
/// What echoes lose at each turn, as walls swallow high sounds.
const DAMPING: f32 = 5200.0;

pub struct Reverb {
    lines: [Vec<f32>; LINES],
    heads: [usize; LINES],
    dull: [f32; LINES],
    keep: [f32; LINES],
    damping: f32,
}

impl Reverb {
    pub fn new() -> Self {
        Self {
            lines: LENGTHS.map(|length| vec![0.0; length]),
            heads: [0; LINES],
            dull: [0.0; LINES],
            keep: [0.0; LINES],
            damping: one_pole(DAMPING),
        }
    }

    /// Sets how many seconds echoes take to fade away.
    pub fn set_seconds(&mut self, seconds: f32) {
        let seconds = seconds.clamp(0.1, 12.0);
        self.keep = LENGTHS.map(|length| 10f32.powf(-3.0 * length as f32 / (RATE * seconds)));
    }

    /// Forgets all echoes.
    pub fn clear(&mut self) {
        self.lines.iter_mut().for_each(|line| line.fill(0.0));
        self.dull = [0.0; LINES];
    }

    pub fn process(&mut self, x: f32) -> [f32; 2] {
        let mut echoes = [0.0; LINES];
        for (i, echo) in echoes.iter_mut().enumerate() {
            let out = self.lines[i][self.heads[i]];
            self.dull[i] += (out - self.dull[i]) * self.damping;
            *echo = self.dull[i] * self.keep[i];
        }
        let mixed = echoes.iter().sum::<f32>() * (2.0 / LINES as f32);
        let mut sides = [0.0; 2];
        for (i, echo) in echoes.iter().enumerate() {
            sides[i % 2] += echo;
            // Signs differ, or all lines would start with the same push.
            let push = if i % 3 == 0 { -x } else { x };
            self.lines[i][self.heads[i]] = echo - mixed + push;
            self.heads[i] = (self.heads[i] + 1) % LENGTHS[i];
        }
        sides.map(|side| side * 0.22)
    }
}
