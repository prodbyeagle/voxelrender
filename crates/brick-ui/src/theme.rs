//! Colors and sizes. Change the look of everything here.
//!
//! The colors come from the name of the game: clouds, a storm, lightning and bricks. Menus have two
//! [`Look`]s, [`NIGHT`] and [`DAY`], and [`Ui::look`](crate::Ui::look) says which one is shown. What
//! lies over the world while playing is made of [`GLASS`] in both.
//!
//! Things lie on a [`Surface`], which knows the colors that can be read on it. So components never
//! ask where they are.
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
/// Around dark cards, where [`INK`] would be lost.
const BLACK: Color = rgb(0x0B0E1C);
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

/// A light card.
const CLOUD: Surface = Surface {
    fill: Fill {
        color: rgb(0xDFE6F2),
        radius: 4.0 * PX,
        border: INK,
        border_width: PX,
        light: WHITE,
        side: rgb(0x8E9CBB),
        depth: CARD_DEPTH,
        ..EMPTY
    },
    text: INK,
    dim: rgb(0x4A5474),
    accent: rgb(0xB23A22),
    line: rgb(0xB4C0D8),
    hover: faded(WHITE, 0.55),
};

/// A dark one.
const DUSK: Surface = Surface {
    fill: Fill {
        color: rgb(0x232B48),
        radius: 4.0 * PX,
        border: BLACK,
        border_width: PX,
        light: rgb(0x3A4570),
        side: rgb(0x141930),
        depth: CARD_DEPTH,
        ..EMPTY
    },
    text: rgb(0xEEF2FB),
    dim: rgb(0xA3AFCE),
    accent: rgb(0xFF9075),
    line: rgb(0x3D4870),
    hover: faded(WHITE, 0.08),
};

/// How far cards stand out.
pub(crate) const CARD_DEPTH: f32 = 3.0 * PX;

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

/// The colors of something that can be pressed: a brick that stands out.
#[derive(Clone, Copy, Debug)]
pub struct Paint {
    pub face: Color,
    pub hover: Color,
    pub light: Color,
    pub side: Color,
    pub text: Color,
}

/// How menus look.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub card: Surface,
    /// A group on a card.
    pub group: Surface,
    /// A button that is not special.
    pub brick: Paint,
    /// Where text can be typed: its face, and its upper edge, which lies in the shade.
    pub field: [Color; 2],
    /// A list that lies over everything else, and the entry that the mouse is at.
    pub list: [Color; 2],
    /// Tabs that are not chosen, and their upper edge.
    pub tab: [Color; 2],
    /// The upper edge of the one that is.
    pub chosen_tab: Color,
    /// What sliders and the like move in, and its upper edge.
    pub groove: [Color; 2],
    /// The groove of a switch that is off.
    pub off: [Color; 2],
}

pub const DAY: Look = Look {
    card: CLOUD,
    group: Surface {
        fill: Fill {
            color: rgb(0xCDD7E8),
            border: rgb(0xA3B1CC),
            ..GROUP
        },
        ..CLOUD
    },
    brick: WHITE_BRICK,
    field: [rgb(0xEEF2FA), rgb(0xB9C5DB)],
    list: [rgb(0xEEF2FA), rgb(0xC9D5EA)],
    tab: [DEEP_STORM, rgb(0x35406A)],
    chosen_tab: WHITE,
    groove: [DEEP_STORM, rgb(0x151A30)],
    off: [rgb(0x56618A), rgb(0x3A4468)],
};

pub const NIGHT: Look = Look {
    card: DUSK,
    group: Surface {
        fill: Fill {
            color: rgb(0x2C3557),
            border: rgb(0x3F4A73),
            ..GROUP
        },
        line: rgb(0x414C76),
        ..DUSK
    },
    brick: Paint {
        face: rgb(0x4B5888),
        hover: rgb(0x5D6CA2),
        light: rgb(0x7886BB),
        side: rgb(0x2A3358),
        text: WHITE,
    },
    field: [rgb(0x161B32), rgb(0x0C1020)],
    list: [rgb(0x333D64), rgb(0x4B5888)],
    tab: [rgb(0x171C34), rgb(0x2B3459)],
    chosen_tab: GOLD,
    groove: [rgb(0x12162B), rgb(0x090C1A)],
    off: [rgb(0x465280), rgb(0x343E66)],
};

const GROUP: Fill = Fill {
    radius: 3.0 * PX,
    border_width: PX,
    ..EMPTY
};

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

impl Look {
    /// A dark groove for something that moves in it.
    pub(crate) fn groove(&self) -> Fill {
        let [color, light] = self.groove;
        Fill {
            color,
            radius: 2.0 * PX,
            border: INK,
            border_width: PX,
            light,
            ..EMPTY
        }
    }
}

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
        for surface in [DAY.card, DAY.group, NIGHT.card, NIGHT.group, WALL, GLASS] {
            let ground = over_snow(surface.fill.color);
            assert!(contrast(surface.text, ground) > 6.0, "{surface:?}");
            assert!(contrast(surface.accent, ground) > 4.0, "{surface:?}");
            assert!(contrast(surface.dim, ground) > 4.0, "{surface:?}");
        }
        for paint in [DAY.brick, GOLD_BRICK] {
            assert!(contrast(paint.text, paint.face) > 7.0, "{paint:?}");
        }
        assert!(contrast(RED_BRICK.text, RED_BRICK.face) > 3.5);
        assert!(contrast(NIGHT.brick.text, NIGHT.brick.face) > 4.5);
    }
}
