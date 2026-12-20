//! Chance, and preparing sounds to be played.

pub use crate::filter::{Filter, Tuning};
use crate::{RATE, SAMPLE_RATE, filter::one_pole};
use std::f32::consts::FRAC_PI_2;

/// Random numbers. The same seed always gives the same ones.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// From 0 to 1.
    pub fn unit(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    pub fn range(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.unit()
    }

    /// From -1 to 1.
    pub fn noise(&mut self) -> f32 {
        self.range(-1.0, 1.0)
    }

    /// Picks one of `count`, which must not be 0.
    pub fn below(&mut self, count: usize) -> usize {
        ((self.unit() * count as f32) as usize).min(count - 1)
    }
}

/// A value that wanders between 0 and 1.
#[derive(Clone, Debug)]
pub struct Drift {
    rng: Rng,
    from: f32,
    to: f32,
    t: f32,
    step: f32,
}

impl Drift {
    /// Changes its mind `hz` times per second, if `sample` is called for every sample.
    pub fn new(seed: u64, hz: f32) -> Self {
        Self::with_rate(seed, hz / RATE)
    }

    /// Changes its mind every `1 / step` calls.
    pub fn with_rate(seed: u64, step: f32) -> Self {
        let mut rng = Rng::new(seed);
        let (from, to) = (rng.unit(), rng.unit());
        Self {
            rng,
            from,
            to,
            t: 0.0,
            step,
        }
    }

    pub fn sample(&mut self) -> f32 {
        self.advance(1.0)
    }

    /// Goes ahead by some calls at once.
    pub fn advance(&mut self, calls: f32) -> f32 {
        self.t += self.step * calls;
        while self.t >= 1.0 {
            self.t -= 1.0;
            self.from = self.to;
            self.to = self.rng.unit();
        }
        let t = self.t * self.t * (3.0 - 2.0 * self.t);
        self.from + (self.to - self.from) * t
    }
}

pub fn samples(seconds: f32) -> usize {
    (seconds * RATE) as usize
}

/// A sound made by a function of the time in seconds.
pub fn make(seconds: f32, mut f: impl FnMut(f32) -> f32) -> Vec<f32> {
    (0..samples(seconds)).map(|i| f(i as f32 / RATE)).collect()
}

/// Turns the end of a sound into its beginning, so that it can repeat without a seam. It gets
/// shorter by `overlap` seconds.
pub fn close_loop(mut sound: Vec<f32>, overlap: f32) -> Vec<f32> {
    let overlap = samples(overlap).min(sound.len() / 2);
    let length = sound.len() - overlap;
    for i in 0..overlap {
        // Noise adds up by its power, so the shares do, too.
        let (into, out) = (i as f32 / overlap as f32 * FRAC_PI_2).sin_cos();
        sound[i] = sound[i] * into + sound[length + i] * out;
    }
    sound.truncate(length);
    sound
}

/// The loudest 50 milliseconds, as the root of the mean square. Low sounds count less, as ears and
/// small speakers hardly notice them.
pub fn loudest(sound: &[f32]) -> f32 {
    let (mut low, share) = (0.0, one_pole(200.0));
    let heard = |x: &f32| {
        low += (x - low) * share;
        x - low
    };
    let sound: Vec<f32> = sound.iter().map(heard).collect();
    let window = (SAMPLE_RATE / 20) as usize;
    let power = |part: &[f32]| part.iter().map(|x| x * x).sum::<f32>() / window as f32;
    sound.chunks(window).map(power).fold(0.0, f32::max).sqrt()
}

/// Brings a sound to a certain loudness without any sample beyond 1, and removes what is too low to
/// hear. Single sounds also get soft ends.
pub fn finish(mut sound: Vec<f32>, level: f32, looped: bool) -> Vec<f32> {
    let low = Tuning::new(25.0, 0.7);
    let mut filter = Filter::default();
    if looped {
        // The filter has to be where the end of the loop leaves it.
        let warm_up = sound.len().min(samples(0.5));
        for x in &sound[sound.len() - warm_up..] {
            filter.high(*x, &low);
        }
    }
    sound.iter_mut().for_each(|x| *x = filter.high(*x, &low));
    let highest = sound.iter().fold(0.0f32, |peak, x| peak.max(x.abs()));
    let gain = (level / loudest(&sound).max(1e-6)).min(0.98 / highest.max(1e-6));
    sound.iter_mut().for_each(|x| *x *= gain);
    if !looped {
        let (into, out) = (samples(0.001), samples(0.012).min(sound.len() / 2));
        let length = sound.len();
        for (i, x) in sound.iter_mut().enumerate() {
            *x *= (i as f32 / into as f32)
                .min((length - i) as f32 / out as f32)
                .min(1.0);
        }
    }
    sound
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::TAU;

    #[test]
    fn loops_have_no_seam() {
        let mut rng = Rng::new(3);
        let sound = make(2.0, |_| rng.noise());
        let sound = finish(close_loop(sound, 0.5), 0.2, true);
        assert_eq!(sound.len(), samples(1.5));
        let jumps = sound.windows(2).map(|w| (w[1] - w[0]).abs());
        let usual = jumps.fold(0.0, f32::max);
        assert!((sound[0] - sound[sound.len() - 1]).abs() <= usual);
    }

    #[test]
    fn finished_sounds_have_the_loudness_asked_for_and_soft_ends() {
        let sound = finish(make(0.5, |t| (TAU * 440.0 * t).sin()), 0.25, false);
        assert!((loudest(&sound) - 0.25).abs() < 0.01);
        assert!(sound[0].abs() < 0.01 && sound[sound.len() - 1].abs() < 0.01);
    }

    #[test]
    fn drifting_stays_between_zero_and_one() {
        let mut drift = Drift::new(1, 300.0);
        assert!((0..50_000).all(|_| (0.0..=1.0).contains(&drift.sample())));
    }
}
