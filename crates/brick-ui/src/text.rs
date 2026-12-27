//! Text in pixel fonts of our own, drawn in `font.txt` and `small.txt`. Every size has as many
//! pixels as it needs, instead of larger ones, so that all of them go together.

use crate::atlas::{Atlas, MARGIN};
use crate::pixels::double;
use brick_core::png::Image;
use std::collections::HashMap;

const FONT: &str = include_str!("font.txt");
const SMALL: &str = include_str!("small.txt");
/// Rows above the baseline in `font.txt` and `small.txt`, which are those of a capital letter.
const CAPITAL: usize = 7;
const SMALL_CAPITAL: usize = 5;
/// Room above capitals for accents.
const ABOVE: usize = 3;
/// Between letters, and for a space, in pixels of the drawings.
const GAP: usize = 1;
const SPACE: usize = 3;

/// Accents, and the letters that they go on. Those in the second list are the results.
const ACCENTS: [(&[&str], &str, &str); 6] = [
    (&["#.", ".#"], "AEIOUaeiou", "ÀÈÌÒÙàèìòù"),
    (&[".#", "#."], "AEIOUYaeiouy", "ÁÉÍÓÚÝáéíóúý"),
    (&[".#.", "#.#"], "AEIOUaeiou", "ÂÊÎÔÛâêîôû"),
    (&[".#.#", "#.#."], "ANOano", "ÃÑÕãñõ"),
    (&["##", "##"], "Aa", "Åå"),
    // How far two dots are apart depends on the letter. See `draw_all`.
    (&[], "AEIOUaeiouy", "ÄËÏÖÜäëïöüÿ"),
];

/// How large text is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Size {
    /// Capital letters only, for notes at the side and where there is little room.
    Small,
    #[default]
    Body,
    /// As large as [`Size::Body`], with thicker strokes.
    Bold,
    /// For titles.
    Large,
    /// For a word or number that fills the screen.
    Huge,
}

impl Size {
    const ALL: [Self; 5] = [Self::Small, Self::Body, Self::Bold, Self::Large, Self::Huge];

    /// How many times larger than its drawing.
    fn times(self) -> usize {
        match self {
            Self::Small | Self::Body | Self::Bold => 1,
            Self::Large => 2,
            Self::Huge => 4,
        }
    }

    /// Height of a capital letter, in pixels.
    pub(crate) fn capital(self) -> usize {
        match self {
            Self::Small => SMALL_CAPITAL,
            _ => CAPITAL * self.times(),
        }
    }

    /// From the top of a letter's place in the atlas to the top of a capital letter.
    pub(crate) fn above(self) -> usize {
        MARGIN + ABOVE * self.times()
    }

    /// Between the middles of two lines of text, in points.
    pub fn line(self) -> f32 {
        (self.capital() as f32 * 1.25 + 2.0).round() * crate::theme::PX
    }
}

/// Where a character is in the atlas, with the margin around it, and how far the next one is away.
/// In pixels.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Glyph {
    pub atlas: [f32; 4],
    pub advance: f32,
}

pub(crate) struct Fonts {
    glyphs: HashMap<(Size, char), Glyph>,
    /// The body font, for words that are built from blocks.
    drawings: HashMap<char, Drawing>,
}

/// A character as rows of pixels, from [`ABOVE`] rows over a capital to the last below the baseline.
#[derive(Clone)]
struct Drawing {
    width: usize,
    pixels: Vec<bool>,
}

impl Drawing {
    fn row(&self, y: usize) -> &[bool] {
        &self.pixels[y * self.width..(y + 1) * self.width]
    }

    fn double(&self) -> Self {
        Self {
            width: self.width * 2,
            pixels: double(&self.pixels, self.width, false),
        }
    }

    /// Every stroke gets one pixel wider.
    fn bold(&self) -> Self {
        let width = self.width + 1;
        let is_on = |row: &[bool], x: usize| row.get(x).is_some_and(|on| *on);
        let rows = self.pixels.chunks(self.width);
        let wider = |row: &[bool]| -> Vec<bool> {
            let before = |x: usize| x > 0 && is_on(row, x - 1);
            (0..width).map(|x| is_on(row, x) || before(x)).collect()
        };
        Self {
            width,
            pixels: rows.flat_map(wider).collect(),
        }
    }

    fn image(&self) -> Image {
        let pixel = |on: &bool| if *on { [255; 4] } else { [0; 4] };
        Image {
            width: self.width,
            pixels: self.pixels.iter().map(pixel).collect(),
        }
    }
}

impl Fonts {
    pub fn new(atlas: &mut Atlas) -> Self {
        let body = draw_all(FONT, CAPITAL);
        let small = draw_all(SMALL, SMALL_CAPITAL);
        let mut glyphs = HashMap::new();
        for size in Size::ALL {
            let drawings = if size == Size::Small { &small } else { &body };
            for (name, drawing) in drawings {
                let NameOf {
                    letter,
                    is_for_bold,
                } = *name;
                let has_bold = |n: &NameOf| n.letter == letter && n.is_for_bold;
                let is_wanted = if size == Size::Bold {
                    is_for_bold || !drawings.iter().any(|(n, _)| has_bold(n))
                } else {
                    !is_for_bold
                };
                if !is_wanted {
                    continue;
                }
                let drawing = match size {
                    Size::Small | Size::Body => drawing.clone(),
                    Size::Bold => drawing.bold(),
                    Size::Large => drawing.double(),
                    Size::Huge => drawing.double().double(),
                };
                let [x, y, width, height] = atlas.add(&drawing.image());
                let around = [
                    x - MARGIN,
                    y - MARGIN,
                    width + 2 * MARGIN,
                    height + 2 * MARGIN,
                ];
                let glyph = Glyph {
                    atlas: around.map(|v| v as f32),
                    advance: (width + GAP * size.times()) as f32,
                };
                glyphs.insert((size, letter), glyph);
            }
            let space = Glyph {
                advance: (SPACE * size.times()) as f32,
                ..Glyph::default()
            };
            glyphs.insert((size, ' '), space);
            glyphs.insert((size, '\u{A0}'), space);
        }
        let drawings = body
            .into_iter()
            .filter(|(name, _)| !name.is_for_bold)
            .map(|(name, drawing)| (name.letter, drawing))
            .collect();
        Self { glyphs, drawings }
    }

    /// Every pixel of a line of capital letters in the body font: its column and row, and which
    /// letter it belongs to.
    pub fn pixels(&self, text: &str) -> Vec<([usize; 2], usize)> {
        let mut pixels = Vec::new();
        let mut left = 0;
        for (i, letter) in text.chars().enumerate() {
            let Some(drawing) = self.drawings.get(&letter) else {
                left += SPACE + GAP;
                continue;
            };
            for y in 0..CAPITAL {
                let row = drawing.row(ABOVE + y).iter().enumerate();
                pixels.extend(row.filter(|(_, on)| **on).map(|(x, _)| ([left + x, y], i)));
            }
            left += drawing.width + GAP;
        }
        pixels
    }

    fn glyph(&self, size: Size, letter: char) -> &Glyph {
        let find = |letter| self.glyphs.get(&(size, letter));
        let capital = || letter.to_uppercase().next().and_then(find);
        find(letter)
            .or_else(capital)
            .unwrap_or_else(|| &self.glyphs[&(size, '?')])
    }

    /// Calls `place` with every character and where it starts. Returns the width without the gap
    /// after the last one, so that centered text is really in the middle.
    pub fn layout(&self, text: &str, size: Size, mut place: impl FnMut(&Glyph, f32)) -> f32 {
        let mut pen = 0.0;
        for letter in text.chars() {
            let glyph = self.glyph(size, letter);
            place(glyph, pen);
            pen += glyph.advance;
        }
        (pen - (GAP * size.times()) as f32).max(0.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct NameOf {
    letter: char,
    /// Whether only the bold font has it. Marked with a `!` in the file.
    is_for_bold: bool,
}

/// Every character of a font, always in the same order.
fn draw_all(font: &str, capital: usize) -> Vec<(NameOf, Drawing)> {
    let mut all = Vec::new();
    for block in font.split("\n: ").skip(1) {
        let mut lines = block.lines();
        let names = lines.next().unwrap_or_default().split_whitespace();
        let rows: Vec<Vec<&str>> = lines
            .take_while(|line| !line.trim().is_empty())
            .map(|line| line.split_whitespace().collect())
            .collect();
        for (i, name) in names.enumerate() {
            let width = rows[0][i].len();
            let mut pixels = vec![false; width * ABOVE];
            pixels.extend(rows.iter().flat_map(|row| parse(row[i])));
            let mut letters = name.chars();
            if let Some(letter) = letters.next() {
                let is_for_bold = letters.next().is_some();
                all.push((
                    NameOf {
                        letter,
                        is_for_bold,
                    },
                    Drawing { width, pixels },
                ));
            }
        }
    }
    let base = |letter: char| {
        let name = NameOf {
            letter,
            is_for_bold: false,
        };
        all.iter()
            .find(|(n, _)| *n == name)
            .map(|(_, drawing)| drawing)
    };
    let mut accented = Vec::new();
    let mut add = |letter, is_for_bold, drawing| {
        let name = NameOf {
            letter,
            is_for_bold,
        };
        accented.push((name, drawing));
    };
    for (accent, letters, results) in ACCENTS {
        for (letter, result) in letters.chars().zip(results.chars()) {
            let Some(base) = base(letter) else { continue };
            if !accent.is_empty() {
                add(result, false, put_on(base, letter, accent));
                continue;
            }
            // Two dots. They are further apart if they get wider, or they would touch.
            let dots = match base.width {
                width if width.is_multiple_of(2) => ["#..#"; 2],
                5.. => ["#.#", "#...#"],
                _ => ["#.#", "#..#"],
            };
            for (dots, is_for_bold) in dots.into_iter().zip([false, true]) {
                add(result, is_for_bold, put_on(base, letter, &[dots]));
            }
        }
    }
    for (letter, result) in [('C', 'Ç'), ('c', 'ç')] {
        if let Some(base) = base(letter) {
            let mut drawing = base.clone();
            let (width, middle) = (drawing.width, drawing.width / 2);
            let below = (ABOVE + capital) * width;
            drawing.pixels[below + middle] = true;
            if let Some(end) = drawing.pixels.get_mut(below + width + middle - 1) {
                *end = true;
            }
            add(result, false, drawing);
        }
    }
    all.extend(accented);
    all
}

fn parse(row: &str) -> impl Iterator<Item = bool> {
    row.bytes().map(|b| b == b'#')
}

/// A letter with an accent over it, with one empty row in between.
fn put_on(base: &Drawing, letter: char, accent: &[&str]) -> Drawing {
    let width = base.width.max(accent[0].len());
    let aside = (width - base.width) / 2;
    let rows = base.pixels.len() / base.width;
    let mut pixels = vec![false; width * rows];
    // Small letters are two rows lower. The dot of an i makes way.
    let top = ABOVE + if letter.is_lowercase() { 2 } else { 0 };
    for row in top..rows {
        let start = row * width + aside;
        pixels[start..start + base.width].copy_from_slice(base.row(row));
    }
    let first = top - 1 - accent.len();
    let left = (width - accent[0].len()) / 2;
    for (row, line) in accent.iter().enumerate() {
        for (column, on) in parse(line).enumerate() {
            pixels[(first + row) * width + left + column] = on;
        }
    }
    Drawing { width, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fonts_are_drawn_on_a_grid_and_have_all_letters() {
        for (font, capital, below) in [(FONT, CAPITAL, 2), (SMALL, SMALL_CAPITAL, 1)] {
            let all = draw_all(font, capital);
            for (name, drawing) in &all {
                let rows = drawing.pixels.len() as f32 / drawing.width as f32;
                assert_eq!(rows, (ABOVE + capital + below) as f32, "{name:?}");
                assert_eq!(all.iter().filter(|(n, _)| n == name).count(), 1, "{name:?}");
            }
            let is_small = capital == SMALL_CAPITAL;
            let needed = ('!'..='~').chain("ÄÖÜäöüßéèçñå–—…•„“”’←→↑↓∞·×°²³µ±".chars());
            for letter in needed {
                let letter = if is_small && letter != 'ß' {
                    letter.to_uppercase().next().unwrap()
                } else {
                    letter
                };
                // The sign for micro is a Greek letter when it is a capital.
                let has = |letter| all.iter().any(|(n, _)| n.letter == letter);
                assert!(has(letter) || letter == 'Μ' && has('µ'), "{letter}");
            }
        }
    }

    #[test]
    fn digits_are_equally_wide() {
        for (font, capital, width) in [(FONT, CAPITAL, 4), (SMALL, SMALL_CAPITAL, 3)] {
            let all = draw_all(font, capital);
            let digits: Vec<_> = all
                .iter()
                .filter(|(name, _)| name.letter.is_ascii_digit())
                .collect();
            assert_eq!(digits.len(), 10);
            assert!(digits.iter().all(|(_, drawing)| drawing.width == width));
        }
    }

    #[test]
    fn letters_with_three_strokes_stay_open_when_bold() {
        let mut atlas = Atlas::new();
        let fonts = Fonts::new(&mut atlas);
        for letter in ['m', 'w', 'M', 'W'] {
            let [bold, body] =
                [Size::Bold, Size::Body].map(|size| fonts.glyph(size, letter).advance);
            assert!(bold > body + 1.0, "{letter}");
        }
    }
}
