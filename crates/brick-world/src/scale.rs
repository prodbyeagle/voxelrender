//! How big voxels are.

use brick_core::Config;

/// The size of the world's voxels, which can be chosen when a world is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scale {
    parts: i32,
}

impl Default for Scale {
    fn default() -> Self {
        Self::from_centimeters(Config::default().voxel_size)
    }
}

impl Scale {
    /// Width of the tiny voxels that plants are made of, in meters.
    pub const PART_METERS: f32 = 0.0125;
    /// Sizes in the generator are written down in steps of 5 cm. This many parts are one step.
    const STEP: i32 = 4;

    /// Rounds to a multiple of 1.25 cm, from 1.25 to 20 cm. Plants need a multiple of 2.5 cm, and
    /// at least 5 cm.
    pub fn from_centimeters(size: f32) -> Self {
        let parts = (size / (Self::PART_METERS * 100.0)).round() as i32;
        Self {
            parts: parts.clamp(1, 16),
        }
    }

    /// Whether plants fit into voxels of this size. Their models are only placed on a grid of
    /// 2.5 cm, and have no more than 16 layers.
    pub fn has_plants(self) -> bool {
        self.parts >= 4 && self.parts % 2 == 0
    }

    /// Tiny voxels along the edge of a voxel. Even wherever there are plants.
    pub fn parts(self) -> i32 {
        self.parts
    }

    /// Edge length of a voxel in meters.
    pub fn meters(self) -> f32 {
        self.parts as f32 * Self::PART_METERS
    }

    /// Voxels per 5 cm.
    pub fn fine(self) -> f32 {
        Self::STEP as f32 / self.parts as f32
    }

    /// Voxels for a size in steps of 5 cm, but at least one.
    pub fn size(self, steps: i32) -> i32 {
        let voxels = (steps * Self::STEP + self.parts / 2).div_euclid(self.parts);
        if steps > 0 { voxels.max(1) } else { voxels }
    }

    /// The number of levels whose voxels are no wider than this, but at least one.
    pub fn levels(self, meters: f32) -> usize {
        let doublings = (meters * 1.001 / self.meters()).log2().floor();
        (doublings.max(0.0) as usize) + 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_stay_the_same_in_meters() {
        for centimeters in [
            1.25, 2.5, 3.75, 5.0, 6.25, 7.5, 10.0, 12.5, 15.0, 17.5, 20.0,
        ] {
            let scale = Scale::from_centimeters(centimeters);
            assert!((scale.meters() * 100.0 - centimeters).abs() < 1e-4);
            let wide = scale.size(96) as f32 * scale.meters();
            assert!((wide - 4.8).abs() <= scale.meters() * 0.5 + 1e-4);
            assert_eq!(scale.size(-96), -scale.size(96));
            let coarsest = scale.meters() * (1 << (scale.levels(1.0) - 1)) as f32;
            assert!((0.5..=1.0).contains(&coarsest), "{coarsest}");
        }
    }
}
