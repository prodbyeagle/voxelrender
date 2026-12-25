//! What plants are drawn on: a block of tiny voxels, with strokes that suit stems and petals.

use brick_world::Voxel;

/// Tiny voxels along the width of a model. A voxel of the world that can hold plants is 4 to 16 of
/// them wide, see [`brick_world::Scale::parts`].
pub const WIDTH: usize = 32;

/// A material with a shade. 128 leaves the color as it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint(pub Voxel, pub u8);

impl Paint {
    pub fn lighter(self, by: f32) -> Self {
        Self(self.0, (f32::from(self.1) * by).clamp(1.0, 255.0) as u8)
    }
}

/// Positions are relative to the middle of the model's floor.
pub struct Canvas {
    pub height: usize,
    /// Material in the low byte and shade in the high one. 0 is empty.
    pub voxels: Vec<u16>,
    state: u32,
}

pub type Point = [f32; 3];

impl Canvas {
    pub fn new(height: usize, seed: u32) -> Self {
        Self {
            height,
            voxels: vec![0; WIDTH * WIDTH * height],
            state: seed.wrapping_mul(0x9E37_79B1) | 1,
        }
    }

    /// The next random number between two limits.
    pub fn random(&mut self, min: f32, max: f32) -> f32 {
        self.state ^= self.state << 13;
        self.state ^= self.state >> 17;
        self.state ^= self.state << 5;
        min + (max - min) * (self.state >> 8) as f32 / (1 << 24) as f32
    }

    pub fn dot(&mut self, [x, y, z]: Point, Paint(material, shade): Paint) {
        let half = WIDTH as f32 * 0.5;
        let at = [x + half, y, z + half].map(f32::floor);
        let size = [WIDTH, self.height, WIDTH];
        if (0..3).any(|a| at[a] < 0.0 || at[a] >= size[a] as f32) {
            return;
        }
        let [x, y, z] = at.map(|c| c as usize);
        self.voxels[x + WIDTH * (z + WIDTH * y)] = material | u16::from(shade) << 8;
    }

    /// A ball, or an egg if the radii differ.
    pub fn ball(&mut self, [x, y, z]: Point, [rx, ry, rz]: Point, paint: Paint) {
        let reach = |r: f32| -(r.ceil() as i32)..=r.ceil() as i32;
        for dy in reach(ry) {
            for dz in reach(rz) {
                for dx in reach(rx) {
                    let [dx, dy, dz] = [dx, dy, dz].map(|d| d as f32);
                    let inside = (dx / rx).powi(2) + (dy / ry).powi(2) + (dz / rz).powi(2);
                    if inside <= 1.0 {
                        // Darker below.
                        let paint = paint.lighter(1.0 + 0.16 * dy / ry);
                        self.dot([x + dx, y + dy, z + dz], paint);
                    }
                }
            }
        }
    }

    /// A curve that starts upwards and bends over towards an angle. `lean` is how far its tip is
    /// from its foot. Gets lighter and thinner towards the tip. Returns where the tip is.
    pub fn blade(
        &mut self,
        [x, y, z]: Point,
        angle: f32,
        (length, lean): (f32, f32),
        width: f32,
        paint: Paint,
    ) -> Point {
        let (sin, cos) = angle.sin_cos();
        let steps = (length.max(lean) * 2.0) as i32;
        let mut tip = [x, y, z];
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let out = lean * t * t;
            // What leans far droops.
            let up = length * (t - 0.35 * (lean / length).min(1.5) * t * t);
            tip = [x + cos * out, y + up, z + sin * out];
            let paint = paint.lighter(0.5 + 0.6 * t);
            let half = (width * (1.0 - t * t) * 0.5).max(0.1);
            let mut side = -half;
            while side <= half {
                self.dot([tip[0] - sin * side, tip[1], tip[2] + cos * side], paint);
                side += 0.5;
            }
        }
        tip
    }

    /// A straight stem. Returns its top.
    pub fn stem(&mut self, foot: Point, top: Point, width: f32, paint: Paint) -> Point {
        let length = (0..3).map(|a| (top[a] - foot[a]).abs()).fold(1.0, f32::max);
        let steps = (length * 2.0) as i32;
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            let at: Point = std::array::from_fn(|a| foot[a] + (top[a] - foot[a]) * t);
            let paint = paint.lighter(0.7 + 0.35 * t);
            let half = (width - 1.0) * 0.5;
            let mut dx = -half;
            while dx <= half {
                let mut dz = -half;
                while dz <= half {
                    self.dot([at[0] + dx, at[1], at[2] + dz], paint);
                    dz += 1.0;
                }
                dx += 1.0;
            }
        }
        top
    }

    /// Petals around a middle, seen from above. `rise` is how much higher their ends are.
    pub fn petals(
        &mut self,
        [x, y, z]: Point,
        count: u32,
        (radius, width, rise): (f32, f32, f32),
        paint: Paint,
    ) {
        let turn = self.random(0.0, 6.3);
        for petal in 0..count {
            let angle = turn + petal as f32 * std::f32::consts::TAU / count as f32;
            let (sin, cos) = angle.sin_cos();
            // Every other one is a bit darker, which tells them apart.
            let paint = paint.lighter(if petal % 2 == 0 { 1.0 } else { 0.86 });
            let mut out = 0.0;
            while out <= radius {
                let t = out / radius;
                let half = width * 0.5 * (t * std::f32::consts::PI).sin().max(0.35);
                let mut side = -half;
                while side <= half {
                    let at = [
                        x + cos * out - sin * side,
                        y + rise * t * t,
                        z + sin * out + cos * side,
                    ];
                    self.dot(at, paint.lighter(0.9 + 0.2 * t));
                    side += 0.5;
                }
                out += 0.5;
            }
        }
    }
}
