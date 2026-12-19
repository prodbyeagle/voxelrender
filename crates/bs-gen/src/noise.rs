/// Mixes three integers and a seed into well-spread bits.
pub fn hash(seed: u32, x: i32, y: i32, z: i32) -> u32 {
    let mut h = seed ^ 0x9E37_79B9;
    for v in [x, y, z] {
        h = (h ^ v as u32).wrapping_mul(0xCC9E_2D51);
        h = (h ^ h >> 15).wrapping_mul(0x1B87_3593);
        h ^= h >> 13;
    }
    h
}

/// Perlin gradient noise, in about -1 to 1 and zero at integer positions. Takes `f64` because
/// `f32` gets too coarse far away from the origin.
pub fn perlin(seed: u32, x: f64, y: f64, z: f64) -> f32 {
    let cell = [x, y, z].map(f64::floor);
    let [ix, iy, iz] = cell.map(|c| c as i32);
    let [fx, fy, fz] = [x - cell[0], y - cell[1], z - cell[2]].map(|f| f as f32);
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let lerp = |a: f32, b: f32, t: f32| a + (b - a) * t;

    // All eight corners of the cell at once, in plain loops that compile to vector instructions.
    // This is the same hash as above.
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

/// Layered 2D noise: each octave has twice the detail and half the strength. `wavelength` is the
/// size of the largest features. Octaves finer than `detail` are left out.
pub fn fbm(seed: u32, x: f64, z: f64, wavelength: f64, octaves: u32, detail: f64) -> f32 {
    let (mut sum, mut strength, mut wavelength) = (0.0, 1.0, wavelength);
    for octave in 0..octaves {
        if wavelength < detail {
            break;
        }
        sum += perlin(seed + octave, x / wavelength, 0.5, z / wavelength) * strength;
        strength *= 0.5;
        wavelength *= 0.5;
    }
    sum
}
