//! The pattern of the clouds, worked out once. Finding it per pixel would be slow.

/// Blocks along each side, after which the pattern repeats. Same as `CLOUD_PERIOD` in
/// `shaders/sky.metal`.
pub const PERIOD: usize = 512;

/// How early a cloud appears at each block while the share of covered sky grows, from 0 to 255.
pub fn pattern() -> Vec<u8> {
    let at = |i: usize| {
        let (x, y) = (i % PERIOD, i / PERIOD);
        // Large shapes with ragged edges. Both have to fit into the period a whole number of times.
        let value = noise(x, y, 22, 1) * 0.6 + noise(x, y, 85, 2) * 0.4;
        (value * 255.0) as u8
    };
    (0..PERIOD * PERIOD).map(at).collect()
}

/// Random values at `cells` × `cells` points, blended between them. From 0 to 1.
fn noise(x: usize, y: usize, cells: usize, salt: u32) -> f32 {
    let split = |v: usize| {
        let v = v as f32 * cells as f32 / PERIOD as f32;
        let f = v.fract();
        (v as usize, f * f * (3.0 - 2.0 * f))
    };
    let ((x, fx), (y, fy)) = (split(x), split(y));
    let corner = |dx: usize, dy: usize| random((x + dx) % cells, (y + dy) % cells, salt);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t;
    let near = mix(corner(0, 0), corner(1, 0), fx);
    let far = mix(corner(0, 1), corner(1, 1), fx);
    mix(near, far, fy)
}

fn random(x: usize, y: usize, salt: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h = (h ^ salt.wrapping_mul(0xC2B2_AE3D)).wrapping_mul(0x27D4_EB2F);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    (h ^ h >> 13) as f32 / u32::MAX as f32
}

#[cfg(test)]
mod tests {
    use super::*;
    use brick_gpu::{Device, Math};
    use brick_sys::AutoreleasePool;

    /// Runs `cloud_shade` of the shaders on a sky where every block has the same value.
    fn shade(value: u8, limit: u32) -> f32 {
        let probe = "kernel void probe(const device uchar *pattern [[buffer(0)]],
                     device float *out [[buffer(1)]], constant uint &limit [[buffer(2)]]) {
                     out[0] = cloud_shade(float2(-3.3, 700.8), limit, pattern); }";
        let source = [
            include_str!("../shaders/common.metal"),
            include_str!("../shaders/sky.metal"),
            probe,
        ]
        .join("\n");
        let _pool = AutoreleasePool::new();
        let device = Device::system_default().expect("no Metal device");
        let library = device.compile(&source, Math::Fast).expect("shaders");
        let pipeline = library.pipeline("probe").expect("probe");
        let pattern = device.new_buffer(&vec![value; PERIOD * PERIOD]);
        let out = device.new_zeroed_buffer(size_of::<f32>());
        let mut commands = device.new_queue().new_commands();
        commands.dispatch(&pipeline, (1, 1), &[&pattern, &out], &[], &limit);
        commands.commit().wait().expect("GPU");
        out.read_at(0)
    }

    #[test]
    fn a_clear_sky_lets_all_sunlight_through_and_a_full_cloud_the_least() {
        // Same as `CLOUD_SHADE` in `shaders/sky.metal`.
        assert!((shade(0, 128) - 1.0).abs() < 1e-3);
        assert!((shade(255, 128) - 0.35).abs() < 1e-3);
    }

    #[test]
    fn more_cover_means_more_clouds_up_to_all_of_the_sky() {
        let pattern = pattern();
        let share = |limit: u8| {
            let covered = pattern.iter().filter(|value| **value > limit).count();
            covered as f32 / pattern.len() as f32
        };
        assert!((0.2..0.8).contains(&share(128)));
        assert!(share(200) < 0.1);
        assert!(share(50) > 0.9);
    }
}
