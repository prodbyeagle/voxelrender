//! Colors and sizes. Change the look of everything here.
//!
//! The interface is quiet, as the world is colorful: coal, stone and bone, and [`BRASS`] for the one
//! thing that matters. Surfaces are flat, with thin lines in between. Menus have two [`Look`]s,
//! [`NIGHT`] and [`DAY`], and [`Ui::look`](crate::Ui::look) says which one is shown. What lies over
//! the world while playing is made of [`GLASS`] in both.
//!
//! Things lie on a [`Surface`], which knows the colors that can be read on it. So components never
//! ask where they are.
//!
//! Everything is drawn on one grid: a pixel of a letter and of an outline are both [`PX`] points
//! wide. Sizes are multiples of it.

use crate::painter::{Color, Fill, Pattern};

/// Width of a pixel of the interface, in points. On a screen with two pixels per point, that is
/// three whole ones.
pub const PX: f32 = 1.5;

/// Between things that belong together, and between those that do not.
pub const GAP: f32 = 4.0 * PX;
pub const WIDE_GAP: f32 = 8.0 * PX;
/// Between the edge of a card and what is on it.
pub const PADDING: f32 = 12.0 * PX;
/// Between menus and the edges of the window.
pub const MARGIN: f32 = 12.0 * PX;
/// How far a row lights up beyond what is on it. Less than [`PADDING`].
pub(crate) const BLEED: f32 = 7.0 * PX;
/// Height of a control with its name next to it.
pub const ROW: f32 = 23.0 * PX;

/// Almost black, for what is behind everything.
pub const INK: Color = rgb(0x0B0C0E);
pub const COAL: Color = rgb(0x17181B);
pub const STONE: Color = rgb(0x2A2C31);
pub const BONE: Color = rgb(0xE4E0D6);
/// For what is chosen.
pub const BRASS: Color = rgb(0xC2A368);
/// Colors with a meaning: danger, health, water.
pub const RUST: Color = rgb(0xB0573F);
pub const MOSS: Color = rgb(0x7F8F5C);
pub const SLATE: Color = rgb(0x708A9C);

/// Red, green and blue as they are written in hexadecimal.
pub const fn rgb(hex: u32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0]
}

/// The same color, but this opaque. 1 changes nothing.
pub const fn faded([r, g, b, a]: Color, opacity: f32) -> Color {
    [r, g, b, a * opacity]
}

/// Goes the given share of the way from one color to another.
pub fn mix(from: Color, to: Color, share: f32) -> Color {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * share)
}

/// How bright a color looks, from 0 to 1.
pub fn brightness([r, g, b, _]: Color) -> f32 {
    0.30 * r + 0.59 * g + 0.11 * b
}

/// Something that other things lie on, and the colors for those.
#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub fill: Fill,
    pub text: Color,
    /// For what matters less.
    pub dim: Color,
    /// Marks what is chosen.
    pub accent: Color,
    /// Between rows.
    pub line: Color,
    /// Behind a row that the mouse is over.
    pub hover: Color,
}

const EMPTY: Fill = Fill {
    color: [0.0; 4],
    radius: 0.0,
    border: [0.0; 4],
    border_width: 0.0,
    pattern: Pattern::Plain,
};

/// Dark glass that one can see the world through.
pub const GLASS: Surface = Surface {
    fill: Fill {
        color: faded(INK, 0.76),
        ..EMPTY
    },
    text: BONE,
    dim: rgb(0xB8B5AC),
    accent: BRASS,
    line: faded(BONE, 0.14),
    hover: faded(BONE, 0.08),
};

/// The colors of something that can be pressed.
#[derive(Clone, Copy, Debug)]
pub struct Paint {
    pub face: Color,
    pub hover: Color,
    pub border: Color,
    pub text: Color,
}

/// How menus look.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub card: Surface,
    /// A button that is not special, the one that most people want, and one that takes something
    /// away for good.
    pub button: Paint,
    pub primary: Paint,
    pub danger: Paint,
    /// What values move in, and where text can be typed.
    pub groove: Fill,
    /// How far a value goes, or that something is on.
    pub value: Color,
    /// What one moves, and the option that is chosen.
    pub handle: Color,
    pub option: Color,
    /// A list that lies over everything else, and the entry that the mouse is at.
    pub list: [Color; 2],
}

pub const NIGHT: Look = Look {
    card: Surface {
        fill: Fill {
            color: COAL,
            border: faded(BONE, 0.09),
            border_width: PX,
            ..EMPTY
        },
        text: BONE,
        dim: rgb(0x98958D),
        accent: BRASS,
        line: faded(BONE, 0.08),
        hover: faded(BONE, 0.05),
    },
    button: Paint {
        face: STONE,
        hover: rgb(0x3A3C42),
        border: faded(BONE, 0.07),
        text: BONE,
    },
    primary: Paint {
        face: rgb(0xCFCABD),
        hover: BONE,
        border: [0.0; 4],
        text: COAL,
    },
    danger: Paint {
        face: rgb(0x4A2A24),
        hover: rgb(0x6B372C),
        border: faded(BONE, 0.07),
        text: rgb(0xEBCFC6),
    },
    groove: Fill {
        color: rgb(0x0E0F11),
        border: faded(BONE, 0.09),
        border_width: PX,
        ..EMPTY
    },
    value: rgb(0x9D9A91),
    handle: BONE,
    option: rgb(0x34363C),
    list: [rgb(0x202125), rgb(0x34363C)],
};

pub const DAY: Look = Look {
    card: Surface {
        fill: Fill {
            color: rgb(0xCCC8BE),
            border: faded(COAL, 0.35),
            border_width: PX,
            ..EMPTY
        },
        text: COAL,
        dim: rgb(0x55534D),
        accent: rgb(0x6E5018),
        line: faded(COAL, 0.13),
        hover: faded(BONE, 0.45),
    },
    button: Paint {
        face: rgb(0xDEDAD1),
        hover: rgb(0xECE9E1),
        border: faded(COAL, 0.22),
        text: COAL,
    },
    primary: Paint {
        face: STONE,
        hover: rgb(0x43464D),
        border: [0.0; 4],
        text: BONE,
    },
    danger: Paint {
        face: rgb(0xC9A79B),
        hover: rgb(0xD6B4A8),
        border: faded(COAL, 0.22),
        text: rgb(0x4A1A10),
    },
    groove: Fill {
        color: rgb(0xB5B1A6),
        border: faded(COAL, 0.22),
        border_width: PX,
        ..EMPTY
    },
    value: rgb(0x5F5D57),
    handle: COAL,
    option: rgb(0xE4E1D9),
    list: [rgb(0xDEDAD1), rgb(0xCCC8BE)],
};

impl Paint {
    /// `glow` is how much the mouse is over it, and `press` how far it is pushed down, both from 0
    /// to 1.
    pub fn fill(&self, glow: f32, press: f32) -> Fill {
        Fill {
            color: mix(self.face, self.hover, glow * (1.0 - press)),
            border: self.border,
            border_width: PX,
            ..EMPTY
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
    fn text_can_be_read_on_every_surface() {
        // Glass is hardest to read on when there is snow behind it.
        let over_snow = |c: Color| mix(rgb(0xFFFFFF), [c[0], c[1], c[2], 1.0], c[3]);
        for surface in [DAY.card, NIGHT.card, GLASS] {
            let ground = over_snow(surface.fill.color);
            assert!(contrast(surface.text, ground) > 6.0, "{surface:?}");
            assert!(contrast(surface.accent, ground) > 4.0, "{surface:?}");
            assert!(contrast(surface.dim, ground) > 4.0, "{surface:?}");
        }
        for look in [DAY, NIGHT] {
            for paint in [look.button, look.primary, look.danger] {
                for face in [paint.face, paint.hover] {
                    assert!(contrast(paint.text, face) > 5.0, "{paint:?}");
                }
            }
            for color in [look.option, look.list[0], look.list[1], look.groove.color] {
                assert!(contrast(look.card.text, color) > 6.0, "{color:?}");
            }
        }
    }
}
