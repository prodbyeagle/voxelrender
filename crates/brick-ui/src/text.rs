//! Text in a pixel font of our own, drawn in `font.txt`. Every pixel of the font is one in the
//! atlas. The shader makes them as large as they should be, so that one atlas serves all sizes and
//! scales.

use crate::atlas::{Atlas, MARGIN};
use brick_core::png::Image;
use std::collections::HashMap;

const FONT: &str = include_str!("font.txt");
/// Rows of a capital letter, which are also those above the baseline in `font.txt`.
pub(crate) const CAPITAL: usize = 7;
const BELOW: usize = 2;
/// Room above capitals for accents.
const ABOVE: usize = 3;
const ROWS: usize = ABOVE + CAPITAL + BELOW;
/// Between letters, in pixels of the font.
const GAP: usize = 1;
const SPACE: usize = 3;

/// Accents, and the letters that they go on. Those in the second list are the results.
const ACCENTS: [(&[&str], &str, &str); 6] = [
    (&["#.", ".#"], "AEIOUaeiou", "ÀÈÌÒÙàèìòù"),
    (&[".#", "#."], "AEIOUYaeiouy", "ÁÉÍÓÚÝáéíóúý"),
    (&[".#.", "#.#"], "AEIOUaeiou", "ÂÊÎÔÛâêîôû"),
    (&[".#.#", "#.#."], "ANOano", "ÃÑÕãñõ"),
    (&["##", "##"], "Aa", "Åå"),
    // The width of two dots depends on the letter. See `put_on`.
    (&[], "AEIOUaeiouy", "ÄËÏÖÜäëïöüÿ"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Small,
    Body,
    Title,
    Huge,
}

impl Style {
    /// Points for each pixel of the font. On a screen with two pixels per point, all of these are
    /// whole pixels.
    pub fn pixel(self) -> f32 {
        match self {
            Self::Small => 1.0,
            Self::Body => 1.5,
            Self::Title => 2.0,
            Self::Huge => 3.0,
        }
    }
}

/// Where a character is in the atlas, with the margin around it, and how far the next one is away.
/// In pixels of the font.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Glyph {
    pub atlas: [f32; 4],
    pub advance: f32,
}

/// From the top of a character's place in the atlas to the baseline.
pub(crate) const BASELINE: f32 = (MARGIN + ABOVE + CAPITAL) as f32;

pub(crate) struct Font {
    glyphs: HashMap<char, Glyph>,
    drawings: HashMap<char, Drawing>,
}

/// A character as rows of pixels, from [`ABOVE`] rows over a capital to [`BELOW`] the baseline.
type Drawing = Vec<Vec<bool>>;

impl Font {
    pub fn new(atlas: &mut Atlas) -> Self {
        let mut glyphs = HashMap::new();
        let mut drawings = HashMap::new();
        for (character, rows) in draw_all() {
            let pixel = |on: &bool| if *on { [255; 4] } else { [0; 4] };
            let [x, y, width, height] = atlas.add(&Image {
                width: rows[0].len(),
                pixels: rows.iter().flatten().map(pixel).collect(),
            });
            let around = [
                x - MARGIN,
                y - MARGIN,
                width + 2 * MARGIN,
                height + 2 * MARGIN,
            ];
            let glyph = Glyph {
                atlas: around.map(|v| v as f32),
                advance: (width + GAP) as f32,
            };
            glyphs.insert(character, glyph);
            drawings.insert(character, rows);
        }
        let space = Glyph {
            advance: SPACE as f32,
            ..Glyph::default()
        };
        glyphs.insert(' ', space);
        glyphs.insert('\u{A0}', space);
        Self { glyphs, drawings }
    }

    /// Every pixel of a line of capital letters: its column and row, and whether there is none
    /// above it.
    pub fn pixels(&self, text: &str) -> Vec<([usize; 2], bool)> {
        let mut pixels = Vec::new();
        let mut left = 0;
        for character in text.chars() {
            let Some(rows) = self.drawings.get(&character) else {
                left += SPACE + GAP;
                continue;
            };
            for (y, row) in rows.iter().enumerate().skip(ABOVE) {
                for (x, _) in row.iter().enumerate().filter(|(_, on)| **on) {
                    pixels.push(([left + x, y - ABOVE], !rows[y - 1][x]));
                }
            }
            left += rows[0].len() + GAP;
        }
        pixels
    }

    /// Calls `place` with every character and where it starts. Returns the width without the gap
    /// after the last one, so that centered text is really in the middle.
    pub fn layout(&self, text: &str, mut place: impl FnMut(&Glyph, f32)) -> f32 {
        let mut pen = 0.0;
        for character in text.chars() {
            let glyph = self.glyphs.get(&character);
            let Some(glyph) = glyph.or_else(|| self.glyphs.get(&'?')) else {
                continue;
            };
            place(glyph, pen);
            pen += glyph.advance;
        }
        (pen - GAP as f32).max(0.0)
    }
}

/// Every character of the font, always in the same order.
fn draw_all() -> Vec<(char, Drawing)> {
    let mut all = Vec::new();
    for block in FONT.split("\n: ").skip(1) {
        let mut lines = block.lines();
        let names = lines.next().unwrap_or_default().split_whitespace();
        let rows: Vec<Vec<&str>> = lines
            .filter(|line| !line.trim().is_empty())
            .map(|line| line.split_whitespace().collect())
            .collect();
        for (i, name) in names.enumerate() {
            let width = rows[0][i].len();
            let mut drawing = vec![vec![false; width]; ABOVE];
            drawing.extend(rows.iter().map(|row| parse(row[i])));
            all.extend(name.chars().next().map(|character| (character, drawing)));
        }
    }
    let mut accented = Vec::new();
    for (accent, letters, results) in ACCENTS {
        for (letter, result) in letters.chars().zip(results.chars()) {
            if let Some((_, base)) = all.iter().find(|(c, _)| *c == letter) {
                accented.push((result, put_on(base, letter, accent)));
            }
        }
    }
    for (letter, result) in [('C', 'Ç'), ('c', 'ç')] {
        if let Some((_, base)) = all.iter().find(|(c, _)| *c == letter) {
            let mut drawing = base.clone();
            let middle = drawing[0].len() / 2;
            drawing[ROWS - 2][middle] = true;
            drawing[ROWS - 1][middle - 1] = true;
            accented.push((result, drawing));
        }
    }
    all.extend(accented);
    all
}

fn parse(row: &str) -> Vec<bool> {
    row.bytes().map(|b| b == b'#').collect()
}

/// A letter with an accent over it, with one empty row in between. No accent means two dots.
fn put_on(base: &Drawing, letter: char, accent: &[&str]) -> Drawing {
    let width = base[0].len();
    let dots = if width.is_multiple_of(2) {
        "#..#"
    } else {
        "#.#"
    };
    let accent = if accent.is_empty() { &[dots] } else { accent };
    let wide = width.max(accent[0].len());
    let aside = (wide - width) / 2;
    let mut drawing = vec![vec![false; wide]; ROWS];
    // Small letters are two rows lower. The dot of an i makes way.
    let top = ABOVE + if letter.is_lowercase() { 2 } else { 0 };
    for row in top..ROWS {
        drawing[row][aside..aside + width].copy_from_slice(&base[row]);
    }
    let first = top - 1 - accent.len();
    let left = (wide - accent[0].len()) / 2;
    for (row, line) in accent.iter().enumerate() {
        for (column, on) in parse(line).into_iter().enumerate() {
            drawing[first + row][left + column] = on;
        }
    }
    drawing
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_font_is_drawn_on_a_grid_and_has_all_letters() {
        let all = draw_all();
        for (character, rows) in &all {
            assert_eq!(rows.len(), ROWS, "{character}");
            assert!(rows.iter().all(|r| r.len() == rows[0].len()), "{character}");
            let copies = all.iter().filter(|(c, _)| c == character).count();
            assert_eq!(copies, 1, "{character}");
        }
        let needed = ('!'..='~').chain("ÄÖÜäöüßéèçñå–—…•„“”’←→↑↓∞·×°²³µ±".chars());
        for character in needed {
            assert!(all.iter().any(|(c, _)| *c == character), "{character}");
        }
    }

    #[test]
    fn digits_are_equally_wide() {
        let all = draw_all();
        let digits = all.iter().filter(|(c, _)| c.is_ascii_digit());
        assert!(digits.clone().count() == 10);
        assert!(
            digits
                .map(|(_, rows)| rows[0].len())
                .all(|width| width == 4)
        );
    }
}
