//! Colors and sizes. Change the look of everything here.
//!
//! Everything is built from what the world is made of. A panel is a piece of land that was cut
//! out: turf on top, then soil, then rock. What can be pressed is a board of wood, what holds a
//! value is a hole in the ground, and what is chosen or switched on glows. Whoever uses this crate
//! says which [`Materials`] there are, and may change them at any time.

use crate::painter::Pattern;
use crate::{Color, Fill};

/// Size of the blocks that outlines and corners are made of, in points. The same as a pixel of
/// [`crate::Style::Body`], and three whole pixels on a screen with two pixels per point.
pub const BLOCK: f32 = 1.5;
/// Size of the voxels that turf, soil and rock are made of.
pub const VOXEL: f32 = 4.0 * BLOCK;

pub const TEXT: Color = [0.98, 0.96, 0.92, 1.0];
pub const TEXT_DIM: Color = [0.76, 0.72, 0.67, 1.0];
pub const WARNING: Color = [1.0, 0.72, 0.30, 1.0];

/// Of a control that the mouse is over, or that the keyboard has selected.
pub(crate) const HOVER: Color = [1.0, 1.0, 1.0, 0.05];
pub(crate) const FOCUS: Color = [1.0, 1.0, 1.0, 0.12];
const OUTLINE: Color = [0.045, 0.032, 0.03, 1.0];

/// Points between the edge of a panel and its contents.
pub const PADDING: f32 = 18.0;
/// Between things that belong together.
pub const GAP: f32 = 6.0;
/// How far turf hangs down from its upper edge.
pub(crate) const TURF: f32 = 2.0 * VOXEL;
/// How much of the lower edge of a panel is missing voxels.
pub(crate) const RAGGED: f32 = 3.0 * VOXEL;
/// How far a board stands out, which shows at its lower edge.
pub(crate) const THICK: f32 = 2.0 * BLOCK;
pub(crate) const ROW: f32 = 32.0;
pub(crate) const TITLE: f32 = 58.0;

/// Red, green and blue as on screen, of what the world is made of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Materials {
    pub turf: [f32; 3],
    pub soil: [f32; 3],
    pub rock: [f32; 3],
    pub wood: [f32; 3],
    /// What glows.
    pub accent: [f32; 3],
}

impl Default for Materials {
    fn default() -> Self {
        Self {
            turf: [0.44, 0.61, 0.27],
            soil: Theme::EARTH,
            rock: [0.60, 0.59, 0.58],
            wood: [0.49, 0.36, 0.25],
            accent: [0.95, 0.81, 0.27],
        }
    }
}

impl Materials {
    /// Goes the given share of the way to others.
    pub(crate) fn towards(&self, to: &Self, share: f32) -> Self {
        let mix = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|i| a[i] + (b[i] - a[i]) * share);
        Self {
            turf: mix(self.turf, to.turf),
            soil: mix(self.soil, to.soil),
            rock: mix(self.rock, to.rock),
            wood: mix(self.wood, to.wood),
            accent: mix(self.accent, to.accent),
        }
    }
}

/// How bright a color looks, from 0 to 1.
pub(crate) fn brightness([r, g, b]: [f32; 3]) -> f32 {
    0.30 * r + 0.59 * g + 0.11 * b
}

/// The same hue at another brightness. Text has to be readable on it, whatever the world is made
/// of. `strength` is how much of the color is left. Dark things may have more, or they look gray.
fn lit(color: [f32; 3], goal: f32, strength: f32) -> Color {
    // Black has no hue, and becomes gray.
    let color = color.map(|c| c + 0.01);
    let before = brightness(color);
    let scaled = color.map(|c| goal + (c * goal / before - goal) * strength);
    // Too much of one channel turns into more of the others.
    let most = scaled.into_iter().fold(goal, f32::max);
    let back = if most > 1.0 {
        (1.0 - goal) / (most - goal)
    } else {
        1.0
    };
    let [r, g, b] = scaled.map(|c| (goal + (c - goal) * back).clamp(0.0, 1.0));
    [r, g, b, 1.0]
}

/// The look of everything, made from [`Materials`].
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub materials: Materials,
    pub accent: Color,
    /// For text on the accent color.
    pub ink: Color,
    /// A piece of land, without the turf on it.
    pub panel: Fill,
    /// What lies over the world while playing, and hides less of it.
    pub sign: Fill,
    pub shadow: Fill,
    pub turf: Fill,
    /// Something to press: a board seen from the front, and what one sees of its lower side.
    pub raised: Fill,
    pub(crate) raised_side: Fill,
    /// The same while the mouse is over it.
    pub(crate) raised_hover: Color,
    /// What a slider moves in, and the like.
    pub sunk: Fill,
    /// What is chosen or switched on.
    pub chosen: Fill,
    /// Bright rock.
    pub stone: Color,
    /// What one moves: the handles of sliders and switches.
    pub(crate) handle: Fill,
}

impl Theme {
    const EARTH: [f32; 3] = [0.54, 0.41, 0.29];

    pub fn new(materials: Materials) -> Self {
        let Materials {
            turf,
            soil,
            rock,
            wood,
            accent,
        } = materials;
        // Dark sand would look like moss. Some earth keeps it warm.
        let usual = Self::EARTH;
        let soil = std::array::from_fn(|i| (soil[i] + usual[i]) * 0.5);
        let accent = lit(accent, brightness(accent).max(0.62), 1.0);
        let shape = Fill {
            radius: 3.0,
            border: OUTLINE,
            border_width: BLOCK,
            ..Fill::default()
        };
        let sunk = Fill {
            color: lit(soil, 0.075, 1.2),
            bevel: -0.18,
            pattern: Pattern::Voxels,
            grain: 0.10,
            ..shape
        };
        let raised = Fill {
            color: lit(wood, 0.33, 0.9),
            bevel: 0.16,
            pattern: Pattern::Wood,
            grain: 0.20,
            ..shape
        };
        let [r, g, b, _] = lit(soil, 0.165, 1.25);
        Self {
            materials,
            accent,
            ink: lit([accent[0], accent[1], accent[2]], 0.10, 0.7),
            panel: Fill {
                color: [r, g, b, 1.0],
                under: lit(rock, 0.145, 1.0),
                bevel: 0.10,
                pattern: Pattern::Voxels,
                grain: 0.13,
                ..shape
            },
            sign: Fill {
                color: [r * 0.8, g * 0.8, b * 0.8, 0.86],
                bevel: 0.10,
                pattern: Pattern::Voxels,
                grain: 0.13,
                ..shape
            },
            shadow: Fill {
                color: [0.0, 0.0, 0.0, 0.30],
                radius: 3.0,
                ..Fill::default()
            },
            turf: Fill {
                color: [turf[0], turf[1], turf[2], 1.0],
                bevel: 0.18,
                pattern: Pattern::Turf,
                // As much as the voxels of the world differ.
                grain: 0.36,
                ..Fill::default()
            },
            raised,
            raised_side: Fill {
                color: lit(wood, 0.17, 0.9),
                bevel: 0.0,
                ..raised
            },
            raised_hover: lit(wood, 0.44, 0.95),
            sunk,
            stone: lit(rock, 0.74, 0.8),
            chosen: Fill {
                color: accent,
                bevel: 0.35,
                pattern: Pattern::Voxels,
                grain: 0.12,
                ..shape
            },
            handle: Fill {
                color: lit(rock, 0.80, 0.5),
                bevel: 0.35,
                pattern: Pattern::Voxels,
                grain: 0.10,
                ..shape
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: Color, b: Color) -> f32 {
        let light = |c: Color| {
            let [r, g, b] = [c[0], c[1], c[2]].map(|c| c.powf(2.2));
            0.2126 * r + 0.7152 * g + 0.0722 * b + 0.05
        };
        let (a, b) = (light(a), light(b));
        a.max(b) / a.min(b)
    }

    #[test]
    fn text_can_be_read_on_whatever_the_world_is_made_of() {
        let colors = [
            [0.0; 3],
            [1.0; 3],
            [0.9, 0.1, 0.1],
            [0.1, 0.9, 0.1],
            [0.1, 0.1, 0.9],
            [0.49, 0.36, 0.25],
        ];
        for color in colors {
            let theme = Theme::new(Materials {
                turf: color,
                soil: color,
                rock: color,
                wood: color,
                accent: color,
            });
            let ground = [theme.panel.color, theme.panel.under, theme.sunk.color];
            for ground in ground {
                assert!(contrast(TEXT, ground) > 9.0, "{color:?}");
                assert!(contrast(TEXT_DIM, ground) > 4.5, "{color:?}");
                assert!(contrast(theme.accent, ground) > 4.5, "{color:?}");
            }
            assert!(contrast(TEXT, theme.raised.color) > 4.5, "{color:?}");
            assert!(contrast(theme.ink, theme.accent) > 4.5, "{color:?}");
        }
    }
}
