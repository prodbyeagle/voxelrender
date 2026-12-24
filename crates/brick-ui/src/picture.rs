//! Small pictures made of colored pixels.

use crate::{Color, Fill, Painter, Rect};

/// Row by row from the top, with a letter for each pixel. Dots are empty. See [`color`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture(pub [&'static str; Picture::SIZE]);

/// What the letters stand for, as on screen (sRGB). Capitals are darker.
fn color(letter: u8) -> Option<[f32; 3]> {
    Some(match letter {
        b'w' => [0.97, 0.96, 0.93],
        b's' => [0.60, 0.62, 0.68],
        b'S' => [0.44, 0.45, 0.52],
        b'k' => [0.14, 0.14, 0.18],
        b'r' => [0.90, 0.25, 0.24],
        b'o' => [0.98, 0.50, 0.16],
        b'O' => [0.76, 0.33, 0.12],
        b'y' => [1.00, 0.80, 0.26],
        b'm' => [1.00, 0.94, 0.70],
        b'g' => [0.42, 0.76, 0.32],
        b'G' => [0.26, 0.58, 0.24],
        b'c' => [0.38, 0.84, 0.97],
        b'b' => [0.22, 0.50, 0.88],
        b'v' => [0.68, 0.46, 0.94],
        b'V' => [0.47, 0.29, 0.72],
        b'p' => [0.98, 0.48, 0.70],
        b'P' => [0.78, 0.32, 0.54],
        b'n' => [0.52, 0.36, 0.24],
        b't' => [0.93, 0.72, 0.56],
        _ => return None,
    })
}

impl Picture {
    /// Pixels along each side.
    pub const SIZE: usize = 9;

    /// Column, row and color of all pixels that are not empty.
    pub fn pixels(&self) -> impl Iterator<Item = ([usize; 2], [f32; 3])> {
        self.0.iter().enumerate().flat_map(|(row, line)| {
            let pixels = line.bytes().enumerate();
            pixels.filter_map(move |(column, letter)| Some(([column, row], color(letter)?)))
        })
    }

    /// Whether every row is as long as it should be, and every letter is a color. For tests.
    pub fn is_valid(&self) -> bool {
        let is_known = |letter| letter == b'.' || color(letter).is_some();
        self.0
            .iter()
            .all(|row| row.len() == Self::SIZE && row.bytes().all(is_known))
    }

    /// Draws it into the middle of a square. All of its pixels are equally large on screen, so it
    /// may be a little smaller or larger than the square.
    pub fn draw(&self, painter: &mut Painter, area: Rect, opacity: f32) {
        let scale = painter.scale();
        let count = Self::SIZE as f32;
        // Rather a bit too large than half as large, when there are only few pixels on screen.
        let size = (area.width * scale / count + 0.401).floor().max(1.0);
        // It starts on a whole pixel, or rounding would open gaps between its own.
        let start =
            |from: f32, length: f32| ((from + length * 0.5) * scale - size * count * 0.5).round();
        let (left, top) = (start(area.x, area.width), start(area.y, area.height));
        for ([column, row], [r, g, b]) in self.pixels() {
            let pixel = Rect::new(
                (left + column as f32 * size) / scale,
                (top + row as f32 * size) / scale,
                size / scale,
                size / scale,
            );
            let color: Color = [r, g, b, opacity];
            let fill = Fill {
                color,
                ..Fill::default()
            };
            painter.rect(pixel, fill);
        }
    }
}

/// What a control is called, maybe with a picture next to it.
pub trait Label {
    fn name(&self) -> &str;
    fn picture(&self) -> Option<&Picture> {
        None
    }
}

impl Label for &str {
    fn name(&self) -> &str {
        self
    }
}

impl Label for (&str, &Picture) {
    fn name(&self) -> &str {
        self.0
    }
    fn picture(&self) -> Option<&Picture> {
        Some(self.1)
    }
}

impl Label for (&str, Option<&Picture>) {
    fn name(&self) -> &str {
        self.0
    }
    fn picture(&self) -> Option<&Picture> {
        self.1
    }
}
