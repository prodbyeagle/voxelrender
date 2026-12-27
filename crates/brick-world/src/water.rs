//! What water looks like from place to place: a coarse map that comes with every ring.

use brick_core::Pod;

/// Points along each edge of a ring's map. The outer ones lie on the ring's edges. Same as in
/// `shaders/water.metal`.
pub const WATER_SIDE: usize = 49;
/// The largest values that fit into the map, in meters.
const DEEPEST: f32 = 8.0;
const CLEAREST: f32 = 8.0;

/// The water at one place.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Water {
    /// Of deep water. Linear.
    pub color: [f32; 3],
    /// How far one can see in it, in meters.
    pub clarity: f32,
    /// In meters. 0 on land.
    pub depth: f32,
    /// How much room waves have: 0 in narrow rivers, 1 at sea.
    pub open: f32,
    /// How brightly its foam glows, from 0 to 1. Up to 2, all of it glows, as lava does.
    pub glow: f32,
}

/// The same in eight bytes.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WaterTexel([u32; 2]);

unsafe impl Pod for WaterTexel {}

impl From<Water> for WaterTexel {
    fn from(water: Water) -> Self {
        let byte = |share: f32| (share.clamp(0.0, 1.0) * 255.0).round() as u32;
        // Dark colors need finer steps than bright ones.
        let [r, g, b] = water.color.map(|c| byte(c.max(0.0).sqrt()));
        let clarity = byte((water.clarity / CLEAREST).sqrt());
        let depth = byte((water.depth / DEEPEST).max(0.0).sqrt());
        Self([
            r | g << 8 | b << 16 | clarity << 24,
            depth | byte(water.open) << 8 | byte(water.glow * 0.5) << 16,
        ])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_is_packed_into_bytes() {
        let water = Water {
            color: [1.0, 0.25, 0.0],
            clarity: 2.0,
            depth: -3.0,
            open: 1.0,
            glow: 7.0,
        };
        assert_eq!(
            WaterTexel::from(water),
            WaterTexel([0x8000_80FF, 0x00FF_FF00])
        );
    }
}
