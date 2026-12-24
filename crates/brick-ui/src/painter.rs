//! Draws rectangles, text and pictures. Everything drawn in a frame goes to the GPU in one call.

use crate::atlas::{Atlas, MARGIN};
use crate::text::{BASELINE, CAPITAL, Font, Style};
use crate::{Picture, theme};
use brick_core::{Pod, png::Image};
use brick_gpu::{Commands, Device, DrawPipeline, Format, Math, Texture};
use std::borrow::Cow;

/// Red, green, blue and alpha, as on screen (sRGB).
pub type Color = [f32; 4];

/// A position or size in points.
pub type Vec2 = [f32; 2];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(&self, [x, y]: Vec2) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }

    /// Moves every edge inwards, or outwards if negative.
    pub fn inset(&self, by: f32) -> Self {
        Self::new(
            self.x + by,
            self.y + by,
            self.width - 2.0 * by,
            self.height - 2.0 * by,
        )
    }
}

/// How a rectangle is filled. Corners are round, but made of blocks of [`theme::BLOCK`] points.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fill {
    pub color: Color,
    pub radius: f32,
    /// The outline lies inside of the rectangle, over the filling.
    pub border: Color,
    pub border_width: f32,
    /// Makes it a block that is lit from above: how much brighter its upper edge is, and how much
    /// darker the lower one, from 0 to 1. Below 0 it looks sunk in instead.
    pub bevel: f32,
}

impl Fill {
    /// The same, but this opaque. 1 changes nothing.
    pub fn faded(mut self, opacity: f32) -> Self {
        self.color[3] *= opacity;
        self.border[3] *= opacity;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

/// `Quad` in `shaders/ui.metal`. In pixels.
#[repr(C)]
#[derive(Clone, Copy)]
struct Quad {
    rect: [f32; 4],
    clip: [f32; 4],
    color: Color,
    border: Color,
    atlas: [f32; 4],
    radius: f32,
    border_width: f32,
    block: f32,
    bevel: f32,
}

unsafe impl Pod for Quad {}

impl Quad {
    /// Something from the atlas. Its colors are multiplied by `color`.
    fn cut_out(atlas: [f32; 4], rect: [f32; 4], clip: [f32; 4], color: Color) -> Self {
        Self {
            rect,
            clip,
            color,
            border: [0.0; 4],
            atlas,
            radius: 0.0,
            border_width: 0.0,
            block: 0.0,
            bevel: 0.0,
        }
    }
}

const NO_CLIP: [f32; 4] = [-1e6, -1e6, 1e6, 1e6];

pub struct Painter {
    device: Device,
    /// For the window, and for images that can be saved.
    pipelines: [(Format, DrawPipeline); 2],
    font: Font,
    /// Where each picture is in the atlas.
    pictures: Vec<[f32; 4]>,
    atlas: Texture,
    scale: f32,
    clip: [f32; 4],
    quads: Vec<Quad>,
}

impl Painter {
    pub fn new(device: &Device, pictures: &[Image]) -> Result<Self, String> {
        let library = device.compile(include_str!("../shaders/ui.metal"), Math::Fast)?;
        let pipeline = |format| {
            let pipeline = library.draw_pipeline("quad_vertex", "quad_fragment", format)?;
            Ok::<_, String>((format, pipeline))
        };
        let mut atlas = Atlas::new();
        let font = Font::new(&mut atlas);
        let place = |image| atlas.add(image).map(|v| v as f32);
        let pictures = pictures.iter().map(place).collect();
        let atlas = atlas.finish();
        Ok(Self {
            pipelines: [pipeline(Format::Bgra8)?, pipeline(Format::Rgba8)?],
            font,
            pictures,
            atlas: device.new_image(atlas.width, &atlas.pixels),
            scale: 1.0,
            clip: NO_CLIP,
            quads: Vec::new(),
            device: device.clone(),
        })
    }

    /// Starts over with an empty image. `scale` is the number of pixels per point.
    pub fn begin(&mut self, scale: f32) {
        self.scale = scale;
        self.quads.clear();
        self.clip = NO_CLIP;
    }

    /// Cuts off everything drawn from here on outside of an area. `None` shows everything.
    pub fn set_clip(&mut self, area: Option<Rect>) {
        self.clip = area.map_or(NO_CLIP, |r| {
            [r.x, r.y, r.x + r.width, r.y + r.height].map(|v| v * self.scale)
        });
    }

    /// Pixels on screen per point.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    pub fn rect(&mut self, rect: Rect, fill: Fill) {
        // Edges on whole pixels are sharp.
        let snap = |v: f32| (v * self.scale).round();
        let (x, y) = (snap(rect.x), snap(rect.y));
        let (right, bottom) = (snap(rect.x + rect.width), snap(rect.y + rect.height));
        if right <= x || bottom <= y {
            return;
        }
        self.quads.push(Quad {
            rect: [x, y, right - x, bottom - y],
            clip: self.clip,
            color: fill.color,
            border: fill.border,
            atlas: [0.0; 4],
            radius: fill.radius * self.scale,
            border_width: snap(fill.border_width),
            block: snap(theme::BLOCK).max(1.0),
            bevel: fill.bevel,
        });
    }

    /// Width of a line of text in points.
    pub fn measure(&self, text: &str, style: Style) -> f32 {
        self.font.layout(text, |_, _| {}) * style.pixel()
    }

    /// The text, or as much of its beginning as fits into a width, with dots at the end.
    pub fn shorten<'a>(&self, text: &'a str, style: Style, width: f32) -> Cow<'a, str> {
        if self.measure(text, style) <= width {
            return text.into();
        }
        let mut short: String = text.into();
        while short.pop().is_some() {
            let dotted = format!("{}…", short.trim_end());
            if self.measure(&dotted, style) <= width {
                return dotted.into();
            }
        }
        "".into()
    }

    /// Draws a line of text whose capital letters are centered on the height `y`. `x` is its left
    /// end, middle or right end.
    pub fn text(&mut self, text: &str, [x, y]: Vec2, style: Style, align: Align, color: Color) {
        let width = self.measure(text, style);
        let x = match align {
            Align::Left => x,
            Align::Center => x - width * 0.5,
            Align::Right => x - width,
        };
        // Pixels on screen for each pixel of the font.
        let size = style.pixel() * self.scale;
        let start = (x * self.scale).round();
        let top = (y * self.scale - CAPITAL as f32 * size * 0.5).round();
        let top = top - (BASELINE - CAPITAL as f32) * size;
        let (quads, clip) = (&mut self.quads, self.clip);
        self.font.layout(text, |glyph, pen| {
            if glyph.atlas[2] == 0.0 {
                return;
            }
            let [_, _, width, height] = glyph.atlas;
            let rect = [
                start + (pen - MARGIN as f32) * size,
                top,
                width * size,
                height * size,
            ];
            quads.push(Quad::cut_out(glyph.atlas, rect, clip, color));
        });
    }

    /// Draws a picture into the middle of a square. All of its pixels are equally large on screen,
    /// so it may be a little smaller or larger than the square.
    pub fn picture(&mut self, picture: Picture, area: Rect, opacity: f32) {
        let atlas = self.pictures[usize::from(picture.0)];
        let [_, _, columns, rows] = atlas;
        let fitting = area.width * self.scale / columns.max(rows);
        // Rather a bit too large than half as large, when there are only few pixels on screen.
        // Pictures that are much too large for the square cannot have whole ones.
        let size = if fitting < 0.8 {
            fitting
        } else {
            (fitting + 0.401).floor()
        };
        // It starts on a whole pixel, so that all of its own are sharp.
        let start = |from: f32, length: f32, count: f32| {
            ((from + length * 0.5) * self.scale - size * count * 0.5).round()
        };
        let rect = [
            start(area.x, area.width, columns),
            start(area.y, area.height, rows),
            columns * size,
            rows * size,
        ];
        let color = [1.0, 1.0, 1.0, opacity];
        self.quads
            .push(Quad::cut_out(atlas, rect, self.clip, color));
    }

    /// Records drawing everything over `target`, which must be BGRA8 or RGBA8.
    pub fn render(&self, commands: &mut Commands, target: &Texture) {
        let format = target.format();
        let (_, pipeline) = self
            .pipelines
            .iter()
            .find(|(f, _)| *f as usize == format)
            .expect("cannot draw on this kind of texture");
        let size = target.size();
        commands.draw(
            pipeline,
            target,
            &self.quads,
            &self.atlas,
            &[size.0 as f32, size.1 as f32],
            &self.device,
        );
    }
}
