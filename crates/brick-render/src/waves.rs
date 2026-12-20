//! The waves on water: one picture of them, made once, that the shader lays over itself at several
//! sizes. Each layer drifts another way, so that the surface never repeats and never stands still.
//!
//! Everything that needs exact numbers happens here, as positions in the world soon get too large for
//! the GPU's floats.

use brick_world::Scale;
use std::f64::consts::TAU;

/// Same as in `shaders/common.metal`. The first layer is not waves but where gusts are.
pub const LAYERS: usize = 5;
/// Pixels along each edge of the picture.
pub const TILE: usize = 256;
/// How many waves it is made of, and the lengths of the longest and the shortest, as a share of it.
const WAVES: usize = 220;
const LONGEST: f64 = 1.0 / 3.0;
const SHORTEST: f64 = 1.0 / 44.0;

/// How a layer uses the picture.
struct Layer {
    /// Width of the picture in meters. No two fit into each other evenly.
    width: f64,
    /// Where it drifts, in degrees off the wind, and how fast in strong wind, in m/s.
    aside: f64,
    speed: f64,
    /// Its share of all slopes: at a breeze, and in strong wind.
    share: [f32; 2],
}

const fn layer(width: f64, aside: f64, speed: f64, share: [f32; 2]) -> Layer {
    Layer {
        width,
        aside,
        speed,
        share,
    }
}

const PLAN: [Layer; LAYERS] = [
    layer(131.0, 8.0, 0.9, [0.0, 0.0]),
    layer(23.0, -14.0, 0.75, [0.1, 0.55]),
    layer(7.3, 27.0, 0.42, [0.5, 0.6]),
    layer(4.1, -71.0, 0.2, [0.55, 0.4]),
    layer(1.9, -35.0, 0.16, [0.65, 0.45]),
];

/// What the wind does to water.
#[derive(Clone, Copy)]
pub struct Waves {
    /// Where each layer lies: how far one goes along x of the picture per voxel along x and z of the
    /// world, and where the base is in it.
    pub places: [[f32; 4]; LAYERS],
    /// How steep each layer is, its height in voxels, its pixels per voxel as a power of two, and the
    /// picture's width in voxels.
    pub sizes: [[f32; 4]; LAYERS],
}

/// How far the wind has come from calm, at 0, to as strong as water ever shows it, at 1.
pub fn force(speed: f32) -> f32 {
    1.0 - (-speed.max(0.0) / 11.0).exp()
}

/// How fast waves drift, as a share of their full speed. Even in a storm they roll, not race.
pub fn pace(speed: f32) -> f32 {
    if speed > 0.0 {
        0.35 + 0.65 * force(speed)
    } else {
        0.0
    }
}

impl Waves {
    /// `drift` is for how many seconds they have moved at their full speed. `height` is that of the
    /// picture in relation to its slopes, see [`picture`].
    pub fn new(
        wind: [f32; 2],
        speed: f32,
        drift: f64,
        base: [i32; 3],
        scale: Scale,
        height: f32,
    ) -> Self {
        let meters = f64::from(scale.meters());
        let downwind = f64::from(wind[1]).atan2(f64::from(wind[0]));
        let force = force(speed);
        let steepest = 0.17 * force.powf(0.6);
        let places = PLAN.each_ref().map(|layer| {
            let angle = downwind + layer.aside.to_radians();
            let [x, z] = [angle.cos(), angle.sin()].map(|v| v / layer.width);
            let [east, south] = [base[0], base[2]].map(|b| f64::from(b) * meters);
            let moved = drift * layer.speed / layer.width;
            let along = (east * x + south * z - moved).rem_euclid(1.0);
            let across = (south * x - east * z).rem_euclid(1.0);
            [x * meters, z * meters, along, across].map(|v| v as f32)
        });
        let sizes = PLAN.each_ref().map(|layer| {
            let [breeze, storm] = layer.share;
            let steep = steepest * (breeze + (storm - breeze) * force);
            let voxels = (layer.width / meters) as f32;
            [
                steep,
                steep * height * voxels,
                (TILE as f32 / voxels).log2(),
                voxels,
            ]
        });
        Self { places, sizes }
    }
}

/// Draws the picture: its slopes along x and y in red and green, its height in blue, and the square
/// of the slopes in alpha, all from -127 to 127. Returns it at ever smaller sizes, and how high waves
/// are where the picture says 1, in relation to slopes and to its width. It repeats without a seam.
pub fn picture() -> (Vec<Vec<[i8; 4]>>, f32) {
    let mut state = 0x2545_F491u32;
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        f64::from(state >> 8) / f64::from(1 << 24)
    };
    // Waves of every length and direction, more of them along x than across. Only those that fit
    // into the picture a whole number of times.
    let circle: Vec<(f64, f64)> = (0..TILE)
        .map(|i| (TAU * i as f64 / TILE as f64).sin_cos())
        .collect();
    let mut heights = vec![0.0f64; TILE * TILE];
    for _ in 0..WAVES {
        let length = LONGEST * (SHORTEST / LONGEST).powf(random());
        let angle = (random() - 0.5) * 2.0;
        let angle = angle * angle.abs().sqrt() * 1.5;
        let [x, y] = [angle.cos(), angle.sin()].map(|v| (v / length).round() as i32);
        let size = length.powf(1.15) * (0.4 + random());
        let start = (random() * TILE as f64) as i32;
        for (i, height) in heights.iter_mut().enumerate() {
            let [px, py] = [i % TILE, i / TILE].map(|p| p as i32);
            let at = (px * x + py * y + start).rem_euclid(TILE as i32);
            *height += size * circle[at as usize].0;
        }
    }
    let spread =
        |values: &[f64]| (values.iter().map(|v| v * v).sum::<f64>() / values.len() as f64).sqrt();
    // Narrow crests and wide valleys.
    let typical = spread(&heights);
    heights
        .iter_mut()
        .for_each(|h| *h = (*h / typical * 0.45).exp());
    let mean = heights.iter().sum::<f64>() / heights.len() as f64;
    heights.iter_mut().for_each(|h| *h -= mean);

    let at = |x: usize, y: usize| heights[x % TILE + y % TILE * TILE];
    let slopes: Vec<[f64; 2]> = (0..TILE * TILE)
        .map(|i| {
            let (x, y) = (i % TILE, i / TILE);
            let along = at(x + 1, y) - at(x + TILE - 1, y);
            let across = at(x, y + 1) - at(x, y + TILE - 1);
            [along, across].map(|d| d * TILE as f64 / 2.0)
        })
        .collect();
    // Slopes become 1 on average, and fit into a byte up to four times that.
    let slope = spread(slopes.as_flattened()) * std::f64::consts::SQRT_2;
    let height = spread(&heights);
    let mut level: Vec<[f64; 4]> = slopes
        .iter()
        .zip(&heights)
        .map(|([x, y], h)| {
            let [x, y, h] = [x / slope, y / slope, h / height].map(|v| v.clamp(-4.0, 4.0) / 4.0);
            [x, y, h, (x * x + y * y).min(1.0)]
        })
        .collect();
    let mut levels = Vec::new();
    let mut side = TILE;
    loop {
        let bytes = |v: &[f64; 4]| v.map(|v| (v * 127.0).round() as i8);
        levels.push(level.iter().map(bytes).collect());
        if side == 1 {
            return (levels, (height / slope) as f32);
        }
        side /= 2;
        level = (0..side * side)
            .map(|i| {
                let (x, y) = (i % side * 2, i / side * 2);
                let four = [0, 1, side * 2, side * 2 + 1].map(|d| level[x + y * side * 2 + d]);
                std::array::from_fn(|c| four.iter().map(|v| v[c]).sum::<f64>() / 4.0)
            })
            .collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIND: [f32; 2] = [0.95, 0.31];

    #[test]
    fn waves_do_not_jump_when_the_base_moves() {
        let scale = Scale::default();
        let [a, b] = [0, 256].map(|x| Waves::new(WIND, 5.0, 1234.5, [x, 0, -x], scale, 0.1));
        for (a, b) in a.places.iter().zip(&b.places) {
            let along = 256.0 * a[0] - 256.0 * a[1] + a[2] - b[2];
            let across = -256.0 * a[0] - 256.0 * a[1] + a[3] - b[3];
            for gap in [along, across] {
                assert!((gap - gap.round()).abs() < 1e-3, "{gap}");
            }
        }
    }

    #[test]
    fn wind_never_gets_out_of_hand() {
        let steepness = |speed| {
            let waves = Waves::new(WIND, speed, 0.0, [0; 3], Scale::default(), 0.1);
            waves.sizes.iter().map(|s| s[0]).sum::<f32>()
        };
        assert_eq!(steepness(0.0), 0.0);
        assert!(steepness(3.0) < steepness(20.0));
        assert!(steepness(90.0) < steepness(3.0) * 3.0);
        assert_eq!(pace(0.0), 0.0);
        assert!(pace(90.0) < pace(3.0) * 2.0);
    }

    #[test]
    fn the_picture_has_no_seam() {
        let (levels, height) = picture();
        assert_eq!(levels.len(), 9);
        assert!(height > 0.0);
        let heights = |x: usize, y: usize| i32::from(levels[0][x % TILE + y % TILE * TILE][2]);
        let steps = |x: usize| (0..TILE).map(move |y| (heights(x + 1, y) - heights(x, y)).abs());
        let steepest = (0..TILE - 1).flat_map(steps).max();
        assert!(steps(TILE - 1).max() <= steepest);
    }
}
