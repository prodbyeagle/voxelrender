//! Makes small drawings larger, and gives them an outline, so that everything on screen can have
//! pixels of one size.

use brick_core::png::Image;

/// Twice as many pixels from side to side. Slanted lines stay slanted instead of turning into
/// stairs: a corner takes the color of both of its neighbors if those are the same. Known as
/// Scale2x. Outside of the drawing, everything is `empty`.
pub(crate) fn double<T: Copy + PartialEq>(pixels: &[T], width: usize, empty: T) -> Vec<T> {
    let height = pixels.len() / width;
    let at = |x: usize, y: usize, dx: isize, dy: isize| {
        let (x, y) = (x.checked_add_signed(dx), y.checked_add_signed(dy));
        match (x, y) {
            (Some(x), Some(y)) if x < width && y < height => pixels[y * width + x],
            _ => empty,
        }
    };
    let mut large = vec![empty; pixels.len() * 4];
    for y in 0..height {
        for x in 0..width {
            let own = at(x, y, 0, 0);
            let (up, down) = (at(x, y, 0, -1), at(x, y, 0, 1));
            let (left, right) = (at(x, y, -1, 0), at(x, y, 1, 0));
            let is_flat = up == down || left == right;
            for (i, (a, b)) in [(up, left), (up, right), (down, left), (down, right)]
                .into_iter()
                .enumerate()
            {
                let color = if a == b && !is_flat { b } else { own };
                large[(2 * y + i / 2) * 2 * width + 2 * x + i % 2] = color;
            }
        }
    }
    large
}

pub(crate) fn double_image(image: &Image) -> Image {
    Image {
        width: image.width * 2,
        pixels: double(&image.pixels, image.width, [0; 4]),
    }
}

/// Puts a line of one pixel around everything that can be seen. The image gets larger by that.
/// With it, a drawing can be told from any background.
pub(crate) fn outline(image: &Image, color: [u8; 4]) -> Image {
    let (width, height) = (image.width + 2, image.height() + 2);
    let mut pixels = vec![[0; 4]; width * height];
    let seen = image.pixels.iter().enumerate().filter(|(_, p)| p[3] > 0);
    for (i, _) in seen.clone() {
        let at = (i / image.width + 1) * width + i % image.width + 1;
        for next in [at - 1, at + 1, at - width, at + width] {
            pixels[next] = color;
        }
    }
    for (i, pixel) in seen {
        pixels[(i / image.width + 1) * width + i % image.width + 1] = *pixel;
    }
    Image { width, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawing(rows: &[&str]) -> Vec<bool> {
        rows.iter()
            .flat_map(|r| r.bytes().map(|b| b == b'#'))
            .collect()
    }

    #[test]
    fn slanted_lines_stay_slanted_and_straight_ones_straight() {
        let slanted = double(&drawing(&["#..", ".#.", "..#"]), 3, false);
        let expected = ["##....", "###...", ".###..", "..###.", "...###", "....##"];
        assert_eq!(slanted, drawing(&expected));
        let straight = double(&drawing(&[".#.", ".#."]), 3, false);
        assert_eq!(straight, drawing(&["..##.."; 4]));
    }

    #[test]
    fn outlines_go_around_and_never_over_the_drawing() {
        let (red, ink) = ([255, 0, 0, 255], [0, 0, 0, 255]);
        let image = Image {
            width: 2,
            pixels: vec![red, [0; 4], red, red],
        };
        let around = outline(&image, ink);
        assert_eq!((around.width, around.height()), (4, 4));
        let count = |color| around.pixels.iter().filter(|p| **p == color).count();
        assert_eq!((count(red), count(ink)), (3, 7));
        assert_eq!(around.pixels[0], [0; 4], "corners stay open");
    }
}
