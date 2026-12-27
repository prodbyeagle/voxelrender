//! Words that are built from bricks, for the name of the game.

use crate::layout::Wide;
use crate::painter::{Color, Rect};
use crate::theme::{self, PX};
use crate::ui::Ui;

/// A word of capital letters, with a brick for every pixel of the font.
///
/// ```ignore
/// Bricks::new("STORM").side(6.0).show(ui);
/// ```
#[must_use = "it is only there after `show`"]
pub struct Bricks<'a> {
    word: &'a str,
    color: Color,
    side: f32,
}

impl<'a> Bricks<'a> {
    pub fn new(word: &'a str) -> Self {
        Self {
            word,
            color: theme::BONE,
            side: 6.0 * PX,
        }
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Of each brick, in points.
    pub fn side(mut self, side: f32) -> Self {
        self.side = (side / PX).round().max(1.0) * PX;
        self
    }

    /// Width and height of the whole word, in points.
    pub fn area(&self, ui: &Ui) -> [f32; 2] {
        let bricks = ui.painter.pixels_of(self.word);
        [0, 1].map(|axis| {
            let count = bricks.iter().map(|at| at[axis] + 1).max();
            count.unwrap_or(0) as f32 * self.side
        })
    }

    pub fn show(self, ui: &mut Ui) {
        let [width, height] = self.area(ui);
        let area = ui.place(Wide::Fixed(width), height);
        for at in ui.painter.pixels_of(self.word) {
            let [x, y] = at.map(|v| v as f32 * self.side);
            let brick = Rect::new(area.x + x, area.y + y, self.side, self.side);
            ui.fill(brick, self.color);
        }
    }
}
