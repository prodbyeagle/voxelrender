//! One texture for everything that is made of pixels: letters and pictures.

use brick_core::png::Image;

const WIDTH: usize = 256;
/// Empty pixels around everything. Edges can lie within a pixel on screen, which then needs
/// something of what is next to them.
pub(crate) const MARGIN: usize = 1;

/// Red, green, blue and alpha, not multiplied by it. Things lie side by side in rows.
pub(crate) struct Atlas {
    pixels: Vec<[u8; 4]>,
    /// Where the next one goes, and where the row after it starts.
    x: usize,
    y: usize,
    below: usize,
}

impl Atlas {
    pub fn new() -> Self {
        Self {
            pixels: Vec::new(),
            x: 0,
            y: 0,
            below: 0,
        }
    }

    /// Returns where it is: x, y, width and height, without the margin.
    pub fn add(&mut self, image: &Image) -> [usize; 4] {
        let size = [image.width, image.height()];
        let [width, height] = size.map(|side| side + 2 * MARGIN);
        assert!(width <= WIDTH, "a picture is {} pixels wide", image.width);
        if self.x + width > WIDTH {
            (self.x, self.y) = (0, self.below);
        }
        self.below = self.below.max(self.y + height);
        self.pixels.resize(self.below * WIDTH, [0; 4]);
        let [x, y] = [self.x, self.y].map(|start| start + MARGIN);
        for (row, line) in image.pixels.chunks(image.width).enumerate() {
            let start = (y + row) * WIDTH + x;
            self.pixels[start..start + image.width].copy_from_slice(line);
        }
        self.x += width;
        [x, y, size[0], size[1]]
    }

    pub fn finish(self) -> Image {
        Image {
            width: WIDTH,
            pixels: self.pixels,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_touches_anything_else() {
        let mut atlas = Atlas::new();
        let sizes = (0..200).map(|i| (1 + i * 7 % 40, 1 + i * 5 % 23));
        let places: Vec<_> = sizes
            .map(|(width, height)| {
                atlas.add(&Image {
                    width,
                    pixels: vec![[255; 4]; width * height],
                })
            })
            .collect();
        let sheet = atlas.finish();
        let lit = sheet.pixels.iter().filter(|p| p[3] > 0).count();
        assert_eq!(lit, places.iter().map(|p| p[2] * p[3]).sum::<usize>());
        for (i, [x, y, width, height]) in places.iter().enumerate() {
            assert!(*x > 0 && *y > 0 && x + width < sheet.width && y + height < sheet.height());
            let apart = |[a, b, w, h]: &[usize; 4]| {
                a + w < *x || x + width < *a || b + h < *y || y + height < *b
            };
            assert!(places[..i].iter().all(apart), "{i}");
        }
    }
}
