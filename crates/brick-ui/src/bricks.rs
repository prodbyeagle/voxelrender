//! Words that are built from bricks, for the name of the game.

use crate::layout::Wide;
use crate::painter::{Color, Fill, Rect};
use crate::theme::{self, INK, PX, mix};
use crate::ui::Ui;
use std::f32::consts::TAU;

/// A word of capital letters, with a brick for every pixel of the font.
///
/// ```ignore
/// Bricks::new("STORM").color(theme::GOLD).storm(1.0).show(ui);
/// ```
#[must_use = "it is only there after `show`"]
pub struct Bricks<'a> {
    word: &'a str,
    color: Color,
    /// Width and height of a brick.
    brick: [f32; 2],
    width: f32,
    storm: f32,
}

/// How far bricks stand out, and how thick the line around them is.
const DEPTH: f32 = 5.0 * PX;
const AROUND: f32 = 2.0 * PX;
/// Bricks that are in the air at once, and how many seconds each of them flies.
const FLYING: u32 = 7;
const FLIGHT: f32 = 2.6;

/// A random number from 0 to 1.
fn random(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    ((h ^ h >> 15) & 0xFFFF) as f32 / 65535.0
}

/// The same color in the shade. It stays warm, as gold would turn green with less light alone.
fn shaded([r, g, b, a]: Color, share: f32) -> Color {
    mix([r, g, b, a], [r * 0.45, g * 0.22, b * 0.22, a], share)
}

fn snap(v: f32) -> f32 {
    (v / PX).round() * PX
}

impl<'a> Bricks<'a> {
    pub fn new(word: &'a str) -> Self {
        Self {
            word,
            color: theme::BRICK,
            brick: [9.0 * PX, 7.0 * PX],
            width: 0.0,
            storm: 0.0,
        }
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// Width and height of each brick, in points.
    pub fn brick(mut self, width: f32, height: f32) -> Self {
        self.brick = [snap(width), snap(height)];
        self
    }

    /// Moves the letters apart until the word is this wide, in points, so that words below each
    /// other end at the same place.
    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    /// How hard the wind pulls at it, from 0 to 1. Now and then, it takes a brick along.
    pub fn storm(mut self, storm: f32) -> Self {
        self.storm = storm;
        self
    }

    pub fn show(self, ui: &mut Ui) {
        let [wide, high] = self.brick;
        let bricks = ui.painter.pixels_of(self.word);
        let count = |axis: usize| bricks.iter().map(|(at, _)| at[axis] + 1).max().unwrap_or(0);
        let (columns, rows) = (count(0) as f32, count(1) as f32);
        let width = self.width.max(columns * wide);
        let gaps = self.word.chars().count().max(2) - 1;
        let apart = (width - columns * wide) / gaps as f32;
        let area = ui.place(Wide::Fixed(width), rows * high + DEPTH);
        let clock = ui.clock;
        // A gust runs through the word from left to right, again and again.
        let gust = |x: usize, y: usize| {
            let phase = clock * 1.3 - x as f32 * 0.17 - (rows - y as f32) * 0.05;
            let strength = phase.sin().max(0.0).powi(10) * self.storm;
            let loose = random(x as u32, y as u32 + 50);
            [
                snap(strength * 5.0 * PX * loose),
                -snap(strength * 2.0 * PX * loose),
            ]
        };
        let place = |([x, y], letter): ([usize; 2], usize)| {
            let [aside, up] = gust(x, y);
            Rect::new(
                area.x + x as f32 * wide + snap(letter as f32 * apart) + aside,
                area.y + y as f32 * high + up,
                wide,
                high,
            )
        };
        // Each layer lies over all of the last one: the outline, the side, and the front.
        for brick in &bricks {
            let mut outline = place(*brick).inset(-AROUND);
            outline.height += DEPTH;
            ui.fill(outline, INK);
        }
        let side = shaded(self.color, 0.62);
        for brick in &bricks {
            let mut lower = place(*brick);
            lower.y += DEPTH;
            ui.fill(lower, side);
        }
        for brick in &bricks {
            let [x, y] = brick.0.map(|v| v as u32);
            // Lit from above, and no two bricks are the same.
            let height = 0.16 * (y as f32 / rows) + 0.12 * random(x, y);
            let face = Fill {
                color: shaded(self.color, height),
                light: mix(self.color, theme::WHITE, 0.45),
                shade: shaded(self.color, 0.42),
                ..Fill::default()
            };
            let front = place(*brick);
            ui.painter.rect(front, face);
            let mortar = Rect::new(front.right() - PX, front.y, PX, front.height);
            ui.fill(mortar, shaded(self.color, 0.42));
        }
        if self.storm > 0.0 {
            self.fly(ui, area);
        }
    }

    /// Small bricks that the wind takes along, to the right.
    fn fly(&self, ui: &mut Ui, area: Rect) {
        for i in 0..FLYING {
            let time = ui.clock / FLIGHT + i as f32 / FLYING as f32;
            let (turn, t) = (time.floor() as u32, time.fract());
            let start = random(i, turn);
            let height = random(i + 100, turn);
            let x = area.x + area.width * (0.45 + 0.5 * start) + t * t * 260.0 * PX + t * 40.0;
            let swing = (t * 1.3 + start).fract() * TAU;
            let y = area.y + area.height * height - t * 30.0 * PX + swing.sin() * 8.0 * PX;
            let side = if start > 0.5 { 6.0 } else { 4.0 } * PX;
            let opacity = self.storm * (t * 6.0).min(1.0) * (1.0 - t).min(0.35) / 0.35;
            let place = Rect::new(snap(x), snap(y), side + 2.0 * PX, side);
            ui.faded(opacity, |ui| {
                let fill = Fill {
                    color: self.color,
                    border: INK,
                    border_width: PX,
                    light: mix(self.color, theme::WHITE, 0.45),
                    side: shaded(self.color, 0.62),
                    depth: PX,
                    ..Fill::default()
                };
                ui.painter.rect(place, fill);
            });
        }
    }
}
