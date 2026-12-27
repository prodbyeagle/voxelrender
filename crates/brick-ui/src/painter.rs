//! Draws rectangles, text and pictures. Everything drawn in a frame goes to the GPU in one call.

use crate::atlas::Atlas;
use crate::pixels::{double_image, outline};
use crate::text::{Fonts, Size};
use crate::theme::{INK, PX, brightness};
use brick_core::{Pod, png::Image};
use brick_gpu::{Commands, Device, DrawPipeline, Format, Math, Texture};
use std::borrow::Cow;
use std::ops::Range;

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

    pub const fn around([x, y]: Vec2, [width, height]: Vec2) -> Self {
        Self::new(x - width * 0.5, y - height * 0.5, width, height)
    }

    pub const fn right(&self) -> f32 {
        self.x + self.width
    }

    pub const fn bottom(&self) -> f32 {
        self.y + self.height
    }

    pub const fn middle(&self) -> Vec2 {
        [self.x + self.width * 0.5, self.y + self.height * 0.5]
    }

    pub fn contains(&self, [x, y]: Vec2) -> bool {
        (self.x..self.right()).contains(&x) && (self.y..self.bottom()).contains(&y)
    }

    /// Moves every edge inwards, or outwards if negative.
    pub const fn inset(&self, by: f32) -> Self {
        Self::new(
            self.x + by,
            self.y + by,
            self.width - 2.0 * by,
            self.height - 2.0 * by,
        )
    }

    /// The part that lies in both.
    pub(crate) fn overlap(&self, other: &Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        Self::new(x, y, (right - x).max(0.0), (bottom - y).max(0.0))
    }
}

/// What a rectangle is made of. The numbers are those in `shaders/ui.metal`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
#[repr(u32)]
pub enum Pattern {
    #[default]
    Plain,
    /// A wall of bricks, with `shade` in between and `light` on top of each.
    Bricks,
}

/// How a rectangle is filled. Corners are round, but made of pixels of [`PX`] points.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fill {
    pub color: Color,
    pub radius: f32,
    /// The outline lies inside of the rectangle, over the filling.
    pub border: Color,
    pub border_width: f32,
    /// Lines of one pixel along the upper and the lower edge.
    pub light: Color,
    pub shade: Color,
    /// How far it stands out, which shows at the bottom in a color of its own.
    pub side: Color,
    pub depth: f32,
    pub pattern: Pattern,
}

impl Fill {
    /// Only a color.
    pub fn plain(color: Color) -> Self {
        Self {
            color,
            ..Self::default()
        }
    }

    /// A color with round corners.
    pub fn round(color: Color, radius: f32) -> Self {
        Self {
            color,
            radius,
            ..Self::default()
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}

impl Align {
    /// How much of the free room is in front of something.
    pub(crate) fn share(self) -> f32 {
        match self {
            Self::Left => 0.0,
            Self::Center => 0.5,
            Self::Right => 1.0,
        }
    }
}

/// `Quad` in `shaders/ui.metal`. In pixels of the screen.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Quad {
    rect: [f32; 4],
    clip: [f32; 4],
    color: Color,
    border: Color,
    light: Color,
    shade: Color,
    side: Color,
    atlas: [f32; 4],
    radius: f32,
    border_width: f32,
    depth: f32,
    /// How many pixels of the screen one of the interface is wide.
    pixel: f32,
    pattern: u32,
    unused: [u32; 3],
}

unsafe impl Pod for Quad {}

impl Quad {
    fn fade(&mut self, opacity: f32) {
        for color in [
            &mut self.color,
            &mut self.border,
            &mut self.light,
            &mut self.shade,
            &mut self.side,
        ] {
            color[3] *= opacity;
        }
    }
}

const NO_CLIP: [f32; 4] = [-1e6, -1e6, 1e6, 1e6];

/// One of the images that were given to [`Ui::new`](crate::Ui::new), by its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picture(pub u16);

/// Where a picture is in the atlas: as it is, and with twice as many pixels. Both with an outline.
struct Places([[f32; 4]; 2]);

pub struct Painter {
    device: Device,
    /// For the window, and for images that can be saved.
    pipelines: [(Format, DrawPipeline); 2],
    fonts: Fonts,
    pictures: Vec<Places>,
    atlas: Texture,
    scale: f32,
    clip: [f32; 4],
    opacity: f32,
    quads: Vec<Quad>,
    /// What lies over everything else.
    raised: Vec<Quad>,
    is_raised: bool,
}

impl Painter {
    pub fn new(device: &Device, pictures: &[Image]) -> Result<Self, String> {
        let mut atlas = Atlas::new();
        let fonts = Fonts::new(&mut atlas);
        let ink = INK.map(|c| (c * 255.0) as u8);
        let mut place = |image: &Image| atlas.add(&outline(image, ink)).map(|v| v as f32);
        let pictures = pictures
            .iter()
            .map(|image| Places([place(image), place(&double_image(image))]))
            .collect();
        let atlas = atlas.finish();
        let library = device.compile(include_str!("../shaders/ui.metal"), Math::Fast)?;
        let pipeline = |format| {
            let pipeline = library.draw_pipeline("quad_vertex", "quad_fragment", format)?;
            Ok::<_, String>((format, pipeline))
        };
        Ok(Self {
            pipelines: [pipeline(Format::Bgra8)?, pipeline(Format::Rgba8)?],
            fonts,
            pictures,
            atlas: device.new_image(atlas.width, &atlas.pixels),
            scale: 1.0,
            clip: NO_CLIP,
            opacity: 1.0,
            quads: Vec::new(),
            raised: Vec::new(),
            is_raised: false,
            device: device.clone(),
        })
    }

    /// Starts over with an empty image. `scale` is the number of pixels per point.
    pub(crate) fn begin(&mut self, scale: f32) {
        self.scale = scale;
        self.quads.clear();
        self.raised.clear();
        self.is_raised = false;
        self.clip = NO_CLIP;
        self.opacity = 1.0;
    }

    /// Cuts off everything drawn from here on outside of an area. `None` shows everything.
    pub fn set_clip(&mut self, area: Option<Rect>) {
        let edges = |r: Rect| [r.x, r.y, r.right(), r.bottom()].map(|v| (v * self.scale).round());
        self.clip = area.map_or(NO_CLIP, edges);
    }

    /// Everything drawn from here on is this opaque, from 0 to 1. Returns how it was before.
    pub(crate) fn set_opacity(&mut self, opacity: f32) -> f32 {
        std::mem::replace(&mut self.opacity, opacity)
    }

    /// Whether everything drawn from here on lies over all else.
    pub(crate) fn raise(&mut self, is_raised: bool) {
        self.is_raised = is_raised;
    }

    /// Everything drawn from now on has at least this number. See [`Painter::shift`].
    pub(crate) fn count(&self) -> usize {
        self.quads.len()
    }

    /// Keeps room for something that is drawn later, but lies below what comes next.
    pub(crate) fn reserve(&mut self, count: usize) -> usize {
        let first = self.quads.len();
        self.quads.resize(first + count, Quad::default());
        first
    }

    /// Fills the room that was kept with [`Painter::reserve`].
    pub(crate) fn rect_at(&mut self, number: usize, rect: Rect, fill: Fill) {
        if let Some(quad) = self.quad(rect, fill) {
            self.quads[number] = quad;
        }
    }

    /// Moves what is already drawn.
    pub(crate) fn shift(&mut self, which: Range<usize>, [x, y]: Vec2) {
        let by = [x, y].map(|v| (v * self.scale).round());
        for quad in &mut self.quads[which] {
            for (i, by) in by.into_iter().enumerate() {
                quad.rect[i] += by;
                if quad.clip != NO_CLIP {
                    quad.clip[i] += by;
                    quad.clip[i + 2] += by;
                }
            }
        }
    }

    /// Hides what is already drawn, from a number on.
    pub(crate) fn hide(&mut self, from: usize) {
        self.quads[from..]
            .iter_mut()
            .for_each(|quad| quad.fade(0.0));
    }

    fn push(&mut self, quad: Quad) {
        if self.is_raised {
            self.raised.push(quad);
        } else {
            self.quads.push(quad);
        }
    }

    fn quad(&self, rect: Rect, fill: Fill) -> Option<Quad> {
        // Edges on whole pixels are sharp.
        let snap = |v: f32| (v * self.scale).round();
        let (x, y) = (snap(rect.x), snap(rect.y));
        let (right, bottom) = (snap(rect.right()), snap(rect.bottom()));
        if right <= x || bottom <= y {
            return None;
        }
        let mut quad = Quad {
            rect: [x, y, right - x, bottom - y],
            clip: self.clip,
            color: fill.color,
            border: fill.border,
            light: fill.light,
            shade: fill.shade,
            side: fill.side,
            atlas: [0.0; 4],
            radius: fill.radius * self.scale,
            border_width: snap(fill.border_width),
            depth: snap(fill.depth),
            pixel: snap(PX).max(1.0),
            pattern: fill.pattern as u32,
            unused: [0; 3],
        };
        quad.fade(self.opacity);
        Some(quad)
    }

    pub fn rect(&mut self, rect: Rect, fill: Fill) {
        if let Some(quad) = self.quad(rect, fill) {
            self.push(quad);
        }
    }

    /// Something from the atlas, with its upper left corner at a pixel of the screen. Its colors
    /// are multiplied by `color`.
    fn cut_out(&mut self, atlas: [f32; 4], [x, y]: Vec2, color: Color) {
        let pixel = PX * self.scale;
        let mut quad = Quad {
            rect: [x, y, atlas[2] * pixel, atlas[3] * pixel],
            clip: self.clip,
            color,
            atlas,
            ..Quad::default()
        };
        quad.fade(self.opacity);
        self.push(quad);
    }

    /// Width of a line of text in points.
    pub fn measure(&self, text: &str, size: Size) -> f32 {
        self.fonts.layout(text, size, |_, _| {}) * PX
    }

    /// The text, or as much of its beginning as fits into a width, with dots at the end.
    pub fn shorten<'a>(&self, text: &'a str, size: Size, width: f32) -> Cow<'a, str> {
        // Widths that were added up are never quite the same.
        let fits = |text: &str| self.measure(text, size) <= width + 0.01;
        if fits(text) {
            return text.into();
        }
        let mut short: String = text.into();
        while short.pop().is_some() {
            let dotted = format!("{}…", short.trim_end());
            if fits(&dotted) {
                return dotted.into();
            }
        }
        "".into()
    }

    /// Breaks text into lines that fit into a width, between words. A line break stays one.
    pub fn wrap(&self, text: &str, size: Size, width: f32) -> Vec<String> {
        let mut lines = Vec::new();
        for part in text.lines() {
            let mut line = String::new();
            for word in part.split_whitespace() {
                let longer = if line.is_empty() {
                    word.to_string()
                } else {
                    format!("{line} {word}")
                };
                if line.is_empty() || self.measure(&longer, size) <= width + 0.01 {
                    line = longer;
                } else {
                    lines.push(std::mem::replace(&mut line, word.to_string()));
                }
            }
            lines.push(line);
        }
        lines
    }

    /// Draws a line of text whose capital letters are centered on the height `y`. `x` is its left
    /// end, middle or right end. Light text has a shadow, so that it can be read on anything.
    pub fn text(&mut self, text: &str, [x, y]: Vec2, size: Size, align: Align, color: Color) {
        if brightness(color) > 0.6 {
            let below = match size {
                Size::Huge => 4.0,
                Size::Large => 2.0,
                _ => 1.0,
            };
            let shadow = [INK[0], INK[1], INK[2], 0.55 * color[3]];
            self.letters(text, [x, y + below * PX], size, align, shadow);
        }
        self.letters(text, [x, y], size, align, color);
    }

    fn letters(&mut self, text: &str, [x, y]: Vec2, size: Size, align: Align, color: Color) {
        let pixel = PX * self.scale;
        let left = x - self.measure(text, size) * align.share();
        let start = (left * self.scale).round() - crate::atlas::MARGIN as f32 * pixel;
        let top = (y * self.scale - size.capital() as f32 * pixel * 0.5).round();
        let top = top - size.above() as f32 * pixel;
        let mut glyphs = Vec::with_capacity(text.len());
        self.fonts.layout(text, size, |glyph, pen| {
            if glyph.atlas[2] > 0.0 {
                glyphs.push((glyph.atlas, start + pen * pixel));
            }
        });
        for (atlas, x) in glyphs {
            self.cut_out(atlas, [x, top], color);
        }
    }

    /// How wide a picture is, in points: the small and the large version.
    pub(crate) fn picture_side(&self, picture: Picture, is_large: bool) -> f32 {
        self.pictures[usize::from(picture.0)].0[usize::from(is_large)][2] * PX
    }

    /// Draws a picture around a point, with an outline.
    pub fn picture(&mut self, picture: Picture, [x, y]: Vec2, is_large: bool, opacity: f32) {
        let atlas = self.pictures[usize::from(picture.0)].0[usize::from(is_large)];
        // It starts on a whole pixel, so that all of its own are sharp.
        let start = |middle: f32, count: f32| ((middle - count * PX * 0.5) * self.scale).round();
        let corner = [start(x, atlas[2]), start(y, atlas[3])];
        self.cut_out(atlas, corner, [1.0, 1.0, 1.0, opacity]);
    }

    /// The pixels of a line of capital letters: column and row, and which letter it belongs to.
    pub(crate) fn pixels_of(&self, text: &str) -> Vec<([usize; 2], usize)> {
        self.fonts.pixels(text)
    }

    /// Records drawing everything over `target`, which must be BGRA8 or RGBA8.
    pub(crate) fn render(&self, commands: &mut Commands, target: &Texture) {
        let format = target.format();
        let (_, pipeline) = self
            .pipelines
            .iter()
            .find(|(f, _)| *f as usize == format)
            .expect("cannot draw on this kind of texture");
        let all: Cow<[Quad]> = if self.raised.is_empty() {
            (&self.quads).into()
        } else {
            [&self.quads[..], &self.raised].concat().into()
        };
        let size = target.size();
        commands.draw(
            pipeline,
            target,
            &all,
            &self.atlas,
            &[size.0 as f32, size.1 as f32],
            &self.device,
        );
    }
}
