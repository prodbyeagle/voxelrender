//! Levels of detail. Each has cells twice as wide as the one before, and the map shows the one whose
//! cells are about as wide on the screen as always, however much land there is.

use brick_world::Scale;

pub const LEVELS: usize = 10;
/// The finest cells are at least this wide, in meters.
const FINEST: f32 = 0.14;
/// Cells from one side of the land to the other, at least. It is less than twice as many.
const CELLS: f64 = 132.0;
/// Heights are a multiple of this share of a cell's width.
const STEP: f32 = 0.5;
/// Where cells are wider than this, in meters, heights are raised. From far away, mountains would
/// be as flat as paper.
const TRUE_CELL: f32 = 1.0;

/// How levels relate to the voxels of a world.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Levels {
    voxel: f32,
    /// The level of detail in the world whose voxels are the finest cells.
    first: usize,
}

impl Levels {
    pub fn new(scale: Scale) -> Self {
        let voxel = scale.meters();
        let first = (FINEST / voxel).log2().ceil().max(0.0) as usize;
        Self { voxel, first }
    }

    /// The level of detail in the world with voxels as wide as cells.
    pub fn in_world(&self, level: usize) -> usize {
        self.first + level
    }

    /// Width of a cell in meters.
    pub fn cell(&self, level: usize) -> f32 {
        self.voxel * (1u32 << self.in_world(level)) as f32
    }

    /// The smallest difference in height, in meters of the map.
    pub fn step(&self, level: usize) -> f32 {
        self.cell(level) * STEP
    }

    /// How much higher everything is than in the world.
    pub fn lift(&self, level: usize) -> f32 {
        (self.cell(level) / TRUE_CELL).max(1.0).powf(0.6)
    }

    /// A height in voxels as a number of steps.
    pub fn steps(&self, level: usize, voxels: i32) -> f32 {
        voxels as f32 * self.voxel * self.lift(level) / self.step(level)
    }

    /// The level to show for some width of land, in meters.
    pub fn for_width(&self, width: f64) -> usize {
        let doublings = (width / (CELLS * f64::from(self.cell(0)))).log2().floor();
        (doublings.max(0.0) as usize).min(LEVELS - 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cells_stay_about_as_wide_on_the_screen() {
        for size in [5.0, 7.5, 10.0, 20.0] {
            let levels = Levels::new(Scale::from_centimeters(size));
            assert!(levels.cell(0) >= FINEST && levels.cell(0) < 0.3);
            for width in [60.0, 300.0, 2000.0, 9000.0] {
                let across = width / f64::from(levels.cell(levels.for_width(width)));
                assert!((CELLS..2.0 * CELLS).contains(&across), "{size}: {across}");
            }
        }
    }

    #[test]
    fn steps_of_a_level_are_two_of_the_next_finer_one() {
        let levels = Levels::new(Scale::default());
        for level in 1..LEVELS {
            assert_eq!(levels.step(level), 2.0 * levels.step(level - 1));
            assert!(levels.lift(level) >= levels.lift(level - 1));
        }
        assert_eq!(levels.lift(0), 1.0);
    }
}
