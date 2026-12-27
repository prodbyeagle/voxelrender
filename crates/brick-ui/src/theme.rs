//! Colors and sizes. Change the look of everything here.
//!
//! The colors come from the name of the game: clouds, a storm, lightning and bricks. There are three
//! [`Surface`]s to put things on: [`CLOUD`] for menus, [`WELL`] for groups on it, and [`GLASS`] for
//! what lies over the world while playing. A surface knows which colors can be read on it, so
//! components never ask where they are.
//!
//! Everything is drawn on one grid: a pixel of a letter, of an icon and of an outline are all [`PX`]
//! points wide. Sizes are multiples of it.

use crate::painter::{Color, Fill, Pattern};

/// Width of a pixel of the interface, in points. On a screen with two pixels per point, that is
/// three whole ones.
pub const PX: f32 = 1.5;

/// Between things that belong together, and between those that do not.
pub const GAP: f32 = 4.0 * PX;
pub const WIDE_GAP: f32 = 8.0 * PX;
/// Between the edge of a card and what is on it.
pub const PADDING: f32 = 10.0 * PX;
/// Between menus and the edges of the window.
pub const MARGIN: f32 = 12.0 * PX;
/// Height of a control with its name next to it.
pub const ROW: f32 = 24.0 * PX;

pub const INK: Color = rgb(0x171B2E);
pub const WHITE: Color = rgb(0xF9FBFF);
pub const MIST: Color = rgb(0xB9C4DC);
pub const STORM: Color = rgb(0x323C63);
pub const DEEP_STORM: Color = rgb(0x222A48);
pub const GOLD: Color = rgb(0xFFC42E);
pub const BRICK: Color = rgb(0xD9563C);
pub const LEAF: Color = rgb(0x63B83F);
pub const SKY: Color = rgb(0x3D9BE9);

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
    /// For what matters most.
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
    light: [0.0; 4],
    shade: [0.0; 4],
    side: [0.0; 4],
    depth: 0.0,
    pattern: Pattern::Plain,
};

/// The face of a card.
pub const CLOUD: Surface = Surface {
    fill: Fill {
        color: rgb(0xDFE6F2),
        radius: 4.0 * PX,
        border: INK,
        border_width: PX,
        light: WHITE,
        side: rgb(0x8E9CBB),
        depth: 3.0 * PX,
        ..EMPTY
    },
    text: INK,
    dim: rgb(0x4A5474),
    accent: rgb(0xB23A22),
    line: rgb(0xB4C0D8),
    hover: faded(WHITE, 0.55),
};

/// A group on a card, sunk in a little.
pub const WELL: Surface = Surface {
    fill: Fill {
        color: rgb(0xCDD7E8),
        radius: 3.0 * PX,
        border: rgb(0xA3B1CC),
        border_width: PX,
        ..EMPTY
    },
    ..CLOUD
};

/// The upper part of a card.
pub const WALL: Surface = Surface {
    fill: Fill {
        color: STORM,
        radius: 4.0 * PX,
        border: INK,
        border_width: PX,
        light: rgb(0x43507F),
        shade: DEEP_STORM,
        pattern: Pattern::Bricks,
        ..EMPTY
    },
    text: WHITE,
    dim: MIST,
    accent: GOLD,
    line: faded(WHITE, 0.16),
    hover: faded(WHITE, 0.10),
};

/// Dark glass that one can see the world through.
pub const GLASS: Surface = Surface {
    fill: Fill {
        color: faded(rgb(0x12162A), 0.72),
        radius: 3.0 * PX,
        border: faded(rgb(0x0A0D1A), 0.80),
        border_width: PX,
        light: faded(WHITE, 0.16),
        ..EMPTY
    },
    ..WALL
};

/// What lies below something that stands out.
pub(crate) const SHADOW: Fill = Fill {
    color: faded(rgb(0x05070F), 0.35),
    radius: 4.0 * PX,
    ..EMPTY
};

/// What a slider moves in, and the like: a dark groove.
pub(crate) const GROOVE: Fill = Fill {
    color: DEEP_STORM,
    radius: 2.0 * PX,
    border: INK,
    border_width: PX,
    light: rgb(0x151A30),
    ..EMPTY
};

/// The colors of something that can be pressed: a brick that stands out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Paint {
    pub face: Color,
    pub hover: Color,
    pub light: Color,
    pub side: Color,
    pub text: Color,
}

pub(crate) const WHITE_BRICK: Paint = Paint {
    face: rgb(0xF3F6FC),
    hover: rgb(0xFFFFFF),
    light: rgb(0xFFFFFF),
    side: rgb(0x93A1C0),
    text: INK,
};

pub(crate) const GOLD_BRICK: Paint = Paint {
    face: GOLD,
    hover: rgb(0xFFD35C),
    light: rgb(0xFFEBA6),
    side: rgb(0xC47C10),
    text: INK,
};

pub(crate) const RED_BRICK: Paint = Paint {
    face: BRICK,
    hover: rgb(0xEA6A4E),
    light: rgb(0xF7A48C),
    side: rgb(0x8C2A1B),
    text: WHITE,
};

impl Paint {
    /// A brick of this color. `glow` is how much the mouse is over it, and `press` how far it is
    /// pushed down, both from 0 to 1.
    pub fn fill(&self, glow: f32, press: f32, depth: f32) -> Fill {
        Fill {
            color: mix(self.face, self.hover, glow),
            radius: 2.0 * PX,
            border: INK,
            border_width: PX,
            light: self.light,
            side: self.side,
            depth: depth * (1.0 - press),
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
        for surface in [CLOUD, WELL, WALL, GLASS] {
            let ground = over_snow(surface.fill.color);
            assert!(contrast(surface.text, ground) > 6.0, "{surface:?}");
            assert!(contrast(surface.accent, ground) > 4.0, "{surface:?}");
            assert!(contrast(surface.dim, ground) > 4.0, "{surface:?}");
        }
        for paint in [WHITE_BRICK, GOLD_BRICK] {
            assert!(contrast(paint.text, paint.face) > 7.0, "{paint:?}");
        }
        assert!(contrast(RED_BRICK.text, RED_BRICK.face) > 3.5);
    }
}
