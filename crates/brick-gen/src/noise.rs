/// [`perlin`] changes by less than this per unit: 3.55 is the most in 200 million places.
pub const STEEPEST: f32 = 4.0;

/// Perlin gradient noise, in about -1 to 1 and zero at integer positions. Takes `f64` because
/// `f32` gets too coarse far away from the origin.
pub fn perlin(seed: u32, x: f64, y: f64, z: f64) -> f32 {
    let cell = [x, y, z].map(f64::floor);
    let [ix, iy, iz] = cell.map(|c| c as i32);
    let [fx, fy, fz] = [x - cell[0], y - cell[1], z - cell[2]].map(|f| f as f32);
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;

    // All eight corners of the cell at once, in plain loops that compile to vector instructions.
    // This is the same hash as in `brick_core::math`.
    let mut h = [seed ^ 0x9E37_79B9; 8];
    for (axis, start) in [ix, iy, iz].into_iter().enumerate() {
        for (i, h) in h.iter_mut().enumerate() {
            let v = start.wrapping_add((i >> axis & 1) as i32) as u32;
            *h = (*h ^ v).wrapping_mul(0xCC9E_2D51);
            *h = (*h ^ *h >> 15).wrapping_mul(0x1B87_3593);
            *h ^= *h >> 13;
        }
    }
    // Dot product with one of the 12 directions from a cube's center to its edges.
    let mut corner = [0.0; 8];
    for (i, (corner, h)) in corner.iter_mut().zip(h).enumerate() {
        let x = fx - (i & 1) as f32;
        let y = fy - (i >> 1 & 1) as f32;
        let z = fz - (i >> 2) as f32;
        let h = h >> 16;
        let kind = h % 3;
        let a = if kind == 0 { x } else { z };
        let a = if kind == 1 { y } else { a };
        let b = if kind == 0 { y } else { x };
        let b = if kind == 1 { z } else { b };
        // Flip the sign bit instead of branching.
        let a = f32::from_bits(a.to_bits() ^ (h & 0x100) << 23);
        let b = f32::from_bits(b.to_bits() ^ (h & 0x200) << 22);
        *corner = a + b;
    }
    let edge = |i: usize| lerp(corner[i], corner[i + 1], fade(fx));
    let face = |i: usize| lerp(edge(i), edge(i + 2), fade(fy));
    lerp(face(0), face(4), fade(fz))
}

/// Directions for [`gradient`], 16 of them around the circle, so that no direction stands out.
const DIRECTIONS: [[f32; 2]; 16] = {
    use std::f32::consts::FRAC_1_SQRT_2 as H;
    // cos and sin of 22.5°, as `const` cannot work them out.
    const A: f32 = 0.923_879_5;
    const B: f32 = 0.382_683_43;
    const COS: [f32; 16] = [
        1.0, A, H, B, 0.0, -B, -H, -A, -1.0, -A, -H, -B, 0.0, B, H, A,
    ];
    let mut directions = [[0.0; 2]; 16];
    let mut i = 0;
    while i < 16 {
        // The sine is the cosine a quarter turn earlier.
        directions[i] = [COS[i], COS[(i + 12) % 16]];
        i += 1;
    }
    directions
};

/// 2D gradient noise, in about -1 to 1, and how fast it changes along x and z. Zero at integer
/// positions, like [`perlin`], but needs half the work.
#[inline]
pub fn gradient(seed: u32, x: f64, z: f64) -> [f32; 3] {
    let cell = [x.floor(), z.floor()];
    let [ix, iz] = cell.map(|c| c as i32);
    let [fx, fz] = [(x - cell[0]) as f32, (z - cell[1]) as f32];

    // The four corners at once, with the same hash as above.
    let mut h = [seed ^ 0x9E37_79B9; 4];
    for (axis, start) in [ix, iz].into_iter().enumerate() {
        for (i, h) in h.iter_mut().enumerate() {
            let v = start.wrapping_add((i >> axis & 1) as i32) as u32;
            *h = (*h ^ v).wrapping_mul(0xCC9E_2D51);
            *h = (*h ^ *h >> 15).wrapping_mul(0x1B87_3593);
            *h ^= *h >> 13;
        }
    }
    let g = h.map(|h| DIRECTIONS[(h >> 28) as usize]);
    let dot = |i: usize, x: f32, z: f32| g[i][0] * x + g[i][1] * z;
    let a = dot(0, fx, fz);
    let b = dot(1, fx - 1.0, fz);
    let c = dot(2, fx, fz - 1.0);
    let d = dot(3, fx - 1.0, fz - 1.0);

    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let slope = |t: f32| 30.0 * t * t * (t * (t - 2.0) + 1.0);
    let (u, v) = (fade(fx), fade(fz));
    let (du, dv) = (slope(fx), slope(fz));
    let k = a - b - c + d;
    let value = a + u * (b - a) + v * (c - a) + u * v * k;
    let axis = |n: usize| {
        g[0][n]
            + u * (g[1][n] - g[0][n])
            + v * (g[2][n] - g[0][n])
            + u * v * (g[0][n] - g[1][n] - g[2][n] + g[3][n])
    };
    let along_x = axis(0) + du * (b - a + v * k);
    let along_z = axis(1) + dv * (c - a + u * k);
    // Unit gradients reach at most √½. Stretch to about -1 to 1.
    [value, along_x, along_z].map(|n| n * std::f32::consts::SQRT_2)
}

/// Octaves of [`gradient`] noise: each has twice the detail, is turned a little against the last,
/// and is weaker by `gain`. Lattices of different octaves never line up.
#[derive(Clone, Copy, Debug)]
pub struct Octaves {
    pub seed: u32,
    /// Of the largest features, in the units of the positions.
    pub wavelength: f64,
    pub count: u32,
    pub gain: f32,
}

/// One octave of [`Octaves`]: its value, how fast it changes in world units, and its strength.
pub struct Octave {
    pub value: f32,
    pub slope: [f32; 2],
    pub strength: f32,
}

impl Octaves {
    /// Calls `each` for every octave whose features are at least `detail` wide.
    #[inline]
    pub fn each(&self, x: f64, z: f64, detail: f64, mut each: impl FnMut(&Octave)) {
        // Turned by about 37° each time, with an odd shift so that origins do not line up.
        const COS: f64 = 0.8;
        const SIN: f64 = 0.6;
        let (mut cos, mut sin) = (1.0f64, 0.0f64);
        let (mut wavelength, mut strength) = (self.wavelength, 1.0f32);
        for octave in 0..self.count {
            if wavelength < detail {
                break;
            }
            let shift = f64::from(octave) * 31.416;
            let [u, v] = [
                (x * cos - z * sin) / wavelength + shift,
                (x * sin + z * cos) / wavelength - shift * 0.618,
            ];
            let [value, du, dv] = gradient(self.seed.wrapping_add(octave * 0x9E37), u, v);
            // Back into world directions: the transpose of the turn.
            let (c, s) = (cos as f32, sin as f32);
            let per = 1.0 / wavelength as f32;
            each(&Octave {
                value,
                slope: [du * c + dv * s, -du * s + dv * c].map(|d| d * per),
                strength,
            });
            (cos, sin) = (cos * COS - sin * SIN, cos * SIN + sin * COS);
            wavelength *= 0.5;
            strength *= self.gain;
        }
    }

    /// The sum of all octaves, and how fast it changes in world units.
    #[inline]
    pub fn sum(&self, x: f64, z: f64, detail: f64) -> [f32; 3] {
        let mut sum = [0.0; 3];
        self.each(x, z, detail, |o| {
            sum[0] += o.value * o.strength;
            sum[1] += o.slope[0] * o.strength;
            sum[2] += o.slope[1] * o.strength;
        });
        sum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn perlin_noise_is_never_steeper_than_it_says() {
        let step = 1e-3;
        let mut steepest = 0.0f32;
        for i in 0..2_000_000 {
            let [x, y, z] = [0.618_034, 0.414_214, 0.732_051].map(|s| f64::from(i) * s % 997.0);
            let value = perlin(9, x, y, z);
            let slope = [(step, 0.0, 0.0), (0.0, step, 0.0), (0.0, 0.0, step)]
                .map(|(dx, dy, dz)| (perlin(9, x + dx, y + dy, z + dz) - value) / step as f32);
            steepest = steepest.max(slope.iter().map(|s| s * s).sum::<f32>().sqrt());
        }
        assert!((3.0..STEEPEST).contains(&steepest), "{steepest}");
    }

    #[test]
    fn gradients_match_the_change_of_the_noise() {
        let step = 1e-3;
        for i in 0..2000 {
            let [x, z] = [i as f64 * 0.1371 - 40.0, i as f64 * 0.0913 + 7.0];
            let [value, dx, dz] = gradient(9, x, z);
            assert!(value.abs() <= 1.0001, "{value}");
            let ahead_x = gradient(9, x + step, z)[0];
            let ahead_z = gradient(9, x, z + step)[0];
            assert!(((ahead_x - value) / step as f32 - dx).abs() < 0.02);
            assert!(((ahead_z - value) / step as f32 - dz).abs() < 0.02);
        }
    }

    #[test]
    fn octaves_know_their_slope() {
        let octaves = Octaves {
            seed: 3,
            wavelength: 50.0,
            count: 4,
            gain: 0.5,
        };
        let step = 1e-3;
        for i in 0..500 {
            let [x, z] = [i as f64 * 3.71 - 900.0, i as f64 * -1.13 + 70.0];
            let [value, dx, dz] = octaves.sum(x, z, 0.0);
            let ahead_x = octaves.sum(x + step, z, 0.0)[0];
            let ahead_z = octaves.sum(x, z + step, 0.0)[0];
            assert!(((ahead_x - value) / step as f32 - dx).abs() < 2e-3);
            assert!(((ahead_z - value) / step as f32 - dz).abs() < 2e-3);
        }
    }
}
