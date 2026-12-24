//! Colors and sizes. Change the look of everything here.
//!
//! Everything is built like the world: from blocks that are lit from above. What can be pressed
//! stands out, what holds a value is sunk in, and what is chosen has the accent color.

use crate::{Color, Fill};

/// Size of the blocks that outlines and corners are made of, in points. The same as a pixel of
/// [`crate::Style::Body`], and three whole pixels on a screen with two pixels per point.
pub const BLOCK: f32 = 1.5;

pub const ACCENT: Color = [0.98, 0.47, 0.63, 1.0];
pub const TEXT: Color = [0.96, 0.95, 0.98, 1.0];
pub const TEXT_DIM: Color = [0.66, 0.65, 0.74, 1.0];
/// For text on the accent color.
pub const INK: Color = [0.17, 0.05, 0.11, 1.0];
pub const WARNING: Color = [1.0, 0.72, 0.30, 1.0];

/// Of a control that the mouse is over, or that the keyboard has selected.
pub(crate) const HOVER: Color = [1.0, 1.0, 1.0, 0.05];
pub(crate) const FOCUS: Color = [1.0, 1.0, 1.0, 0.12];
const OUTLINE: Color = [0.025, 0.025, 0.045, 1.0];

/// Points between the edge of a panel and its contents.
pub const PADDING: f32 = 16.0;
/// Between things that belong together.
pub const GAP: f32 = 6.0;
pub(crate) const ROW: f32 = 32.0;
pub(crate) const TITLE: f32 = 48.0;

/// What everything else lies on.
pub const PANEL: Fill = Fill {
    color: [0.095, 0.095, 0.135, 0.94],
    radius: 6.0,
    border: OUTLINE,
    border_width: BLOCK,
    bevel: 0.09,
};

pub const SHADOW: Fill = Fill {
    color: [0.0, 0.0, 0.0, 0.30],
    radius: 6.0,
    border: [0.0; 4],
    border_width: 0.0,
    bevel: 0.0,
};

/// Something to press.
pub const RAISED: Fill = Fill {
    color: [0.215, 0.215, 0.285, 1.0],
    radius: 3.0,
    border: OUTLINE,
    border_width: BLOCK,
    bevel: 0.15,
};

/// The same while the mouse is over it.
pub(crate) const RAISED_HOVER: Color = [0.32, 0.32, 0.41, 1.0];

/// What a slider moves in, and the like.
pub const SUNK: Fill = Fill {
    color: [0.05, 0.05, 0.078, 1.0],
    radius: 3.0,
    border: OUTLINE,
    border_width: BLOCK,
    bevel: -0.07,
};

/// What is chosen or switched on.
pub const CHOSEN: Fill = Fill {
    color: ACCENT,
    bevel: 0.28,
    ..RAISED
};

/// A chosen picture. It is not filled with the accent color, which would swallow some of them.
pub(crate) const PICKED: Fill = Fill {
    border: ACCENT,
    border_width: 2.0 * BLOCK,
    ..RAISED
};

/// What one moves: the handles of sliders and switches.
pub(crate) const HANDLE: Fill = Fill {
    color: [0.86, 0.85, 0.90, 1.0],
    bevel: 0.35,
    ..RAISED
};
