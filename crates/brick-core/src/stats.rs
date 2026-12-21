//! Timing samples and their summaries.

use std::fmt;

/// Collects durations in milliseconds.
#[derive(Default)]
pub struct FrameStats(Vec<f32>);

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    pub mean: f32,
    pub p50: f32,
    pub p99: f32,
    pub max: f32,
}

impl FrameStats {
    pub fn push(&mut self, ms: f64) {
        self.0.push(ms as f32);
    }

    pub fn clear(&mut self) {
        self.0.clear();
    }

    /// How many of the samples took longer than this, from 0 to 1.
    pub fn share_above(&self, ms: f32) -> f32 {
        let above = self.0.iter().filter(|&&sample| sample > ms).count();
        above as f32 / self.0.len().max(1) as f32
    }

    pub fn summary(&self) -> Option<Summary> {
        let mut sorted = self.0.clone();
        sorted.sort_by(f32::total_cmp);
        let last = sorted.len().checked_sub(1)?;
        let at = |q: f32| sorted[(last as f32 * q).round() as usize];
        Some(Summary {
            mean: sorted.iter().sum::<f32>() / sorted.len() as f32,
            p50: at(0.5),
            p99: at(0.99),
            max: sorted[last],
        })
    }
}

impl fmt::Display for Summary {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let Self {
            mean,
            p50,
            p99,
            max,
        } = self;
        write!(
            f,
            "mean {mean:.3} ms, p50 {p50:.3}, p99 {p99:.3}, max {max:.3}"
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summarizes_samples() {
        let mut stats = FrameStats::default();
        assert_eq!(stats.summary(), None);
        assert_eq!(stats.share_above(1.0), 0.0);
        (0..=100).rev().for_each(|i| stats.push(i as f64));
        let expected = Summary {
            mean: 50.0,
            p50: 50.0,
            p99: 99.0,
            max: 100.0,
        };
        assert_eq!(stats.summary(), Some(expected));
        assert_eq!(stats.share_above(90.0), 10.0 / 101.0);
    }
}
