//! Draws rectangles and text. Everything drawn in a frame goes to the GPU in one call.

use crate::text::{Fonts, Style};
use brick_core::Pod;
use brick_gpu::{Commands, Device, DrawPipeline, Format, Math, Texture};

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

/// How a rectangle is filled.
#[derive(Clone, Copy, Debug, Default)]
pub struct Fill {
    pub color: Color,
    pub radius: f32,
    pub border: Color,
    pub border_width: f32,
    /// Blurs the edge over this distance in both directions.
    pub softness: f32,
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
    glyph: [f32; 4],
    radius: f32,
    border_width: f32,
    softness: f32,
    padding: f32,
}

unsafe impl Pod for Quad {}

const NO_CLIP: [f32; 4] = [-1e6, -1e6, 1e6, 1e6];

pub struct Painter {
    device: Device,
    /// For the window, and for images that can be saved.
    pipelines: [(Format, DrawPipeline); 2],
    fonts: Fonts,
    scale: f32,
    clip: [f32; 4],
    quads: Vec<Quad>,
}

impl Painter {
    pub fn new(device: &Device) -> Result<Self, String> {
        let library = device.compile(include_str!("../shaders/ui.metal"), Math::Fast)?;
        let pipeline = |format| {
            let pipeline = library.draw_pipeline("quad_vertex", "quad_fragment", format)?;
            Ok::<_, String>((format, pipeline))
        };
        Ok(Self {
            pipelines: [pipeline(Format::Bgra8)?, pipeline(Format::Rgba8)?],
            fonts: Fonts::new(device, 1.0),
            scale: 1.0,
            clip: NO_CLIP,
            quads: Vec::new(),
            device: device.clone(),
        })
    }

    /// Starts over with an empty image. `scale` is the number of pixels per point.
    pub fn begin(&mut self, scale: f32) {
        if scale != self.scale {
            self.fonts = Fonts::new(&self.device, scale);
            self.scale = scale;
        }
        self.quads.clear();
        self.clip = NO_CLIP;
    }

    /// Cuts off everything drawn from here on outside of an area. `None` shows everything.
    pub fn set_clip(&mut self, area: Option<Rect>) {
        self.clip = area.map_or(NO_CLIP, |r| {
            [r.x, r.y, r.x + r.width, r.y + r.height].map(|v| v * self.scale)
        });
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
            glyph: [0.0; 4],
            radius: fill.radius * self.scale,
            border_width: fill.border_width * self.scale,
            softness: fill.softness * self.scale,
            padding: 0.0,
        });
    }

    /// Width of a line of text in points.
    pub fn measure(&self, text: &str, style: Style) -> f32 {
        self.fonts.face(style).layout(text, |_, _| {}) / self.scale
    }

    /// Draws a line of text, centered on the height `y`. `x` is its left end, middle or right end.
    pub fn text(&mut self, text: &str, [x, y]: Vec2, style: Style, align: Align, color: Color) {
        let width = self.measure(text, style);
        let x = match align {
            Align::Left => x,
            Align::Center => x - width * 0.5,
            Align::Right => x - width,
        };
        let face = self.fonts.face(style);
        let baseline = (y * self.scale + (face.ascent - face.descent) * 0.5).round();
        let start = x * self.scale;
        let (quads, clip) = (&mut self.quads, self.clip);
        face.layout(text, |glyph, pen| {
            if glyph.atlas[2] == 0.0 {
                return;
            }
            let left = (start + pen).round() + glyph.left;
            quads.push(Quad {
                rect: [left, baseline + glyph.top, glyph.atlas[2], glyph.atlas[3]],
                clip,
                color,
                border: [0.0; 4],
                glyph: glyph.atlas,
                radius: 0.0,
                border_width: 0.0,
                softness: 0.0,
                padding: 0.0,
            });
        });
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
            &self.fonts.atlas,
            &[size.0 as f32, size.1 as f32],
            &self.device,
        );
    }
}
