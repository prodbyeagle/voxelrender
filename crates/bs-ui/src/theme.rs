//! Colors and sizes. Change the look of everything here.

use crate::{Color, Fill};

pub const ACCENT: Color = [0.98, 0.47, 0.63, 1.0];
pub const TEXT: Color = [1.0, 1.0, 1.0, 0.94];
pub const TEXT_DIM: Color = [1.0, 1.0, 1.0, 0.56];
pub const WARNING: Color = [1.0, 0.72, 0.30, 1.0];

pub(crate) const GROOVE: Color = [1.0, 1.0, 1.0, 0.14];
pub(crate) const HOVER: Color = [1.0, 1.0, 1.0, 0.06];
pub(crate) const RAISED: Color = [1.0, 1.0, 1.0, 0.20];
pub(crate) const KNOB: Color = [1.0, 1.0, 1.0, 1.0];

/// Points between the edge of a panel and its contents.
pub const PADDING: f32 = 16.0;
pub(crate) const ROW: f32 = 32.0;
pub(crate) const TITLE: f32 = 48.0;

pub const PANEL: Fill = Fill {
    color: [0.075, 0.08, 0.105, 0.88],
    radius: 14.0,
    border: [1.0, 1.0, 1.0, 0.10],
    border_width: 1.0,
    softness: 0.0,
};

pub const SHADOW: Fill = Fill {
    color: [0.0, 0.0, 0.0, 0.35],
    radius: 18.0,
    border: [0.0; 4],
    border_width: 0.0,
    softness: 18.0,
};
