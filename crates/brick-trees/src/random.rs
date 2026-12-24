//! Random numbers and noise that are the same on every computer.

/// Xorshift.
pub struct Random(u32);

impl Random {
    pub fn new(seed: u32) -> Self {
        let mut random = Self(seed.wrapping_mul(0x9E37_79B1) | 1);
        // The first numbers of similar seeds are similar.
        (0..4).for_each(|_| {
            random.unit();
        });
        random
    }

    /// From 0 to 1.
    pub fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }

    pub fn between(&mut self, min: f32, max: f32) -> f32 {
        min + (max - min) * self.unit()
    }

    pub fn angle(&mut self) -> f32 {
        self.between(0.0, std::f32::consts::TAU)
    }
}

/// A number from 0 to 1 for a place.
pub fn hash(seed: u32, at: [i32; 3]) -> f32 {
    let mut h = seed ^ 0x9E37_79B9;
    for v in at {
        h = (h ^ v as u32).wrapping_mul(0xCC9E_2D51);
        h = (h ^ h >> 15).wrapping_mul(0x1B87_3593);
        h ^= h >> 13;
    }
    (h >> 8) as f32 / (1 << 24) as f32
}

/// Smooth noise from -1 to 1 that changes over a distance of about 1.
pub fn noise(seed: u32, at: [f32; 3]) -> f32 {
    let cell = at.map(f32::floor);
    let [ix, iy, iz] = cell.map(|c| c as i32);
    let [tx, ty, tz]: [f32; 3] = std::array::from_fn(|a| {
        let t = at[a] - cell[a];
        t * t * (3.0 - 2.0 * t)
    });
    let corner = |i: i32| hash(seed, [ix + (i & 1), iy + (i >> 1 & 1), iz + (i >> 2)]);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let edge = |i| mix(corner(i), corner(i + 1), tx);
    let face = |i| mix(edge(i), edge(i + 2), ty);
    mix(face(0), face(4), tz) * 2.0 - 1.0
}
