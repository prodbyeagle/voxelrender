//! Text with the system font. CoreText draws every glyph once into a texture, the atlas. Showing
//! text is then only a matter of copying rectangles from it.

use brick_gpu::{Device, Texture};
use brick_sys::ffi::{self, Point, Rect, Size};
use brick_sys::{Id, Obj};
use std::collections::HashMap;
use std::ptr::null_mut;

/// Kinds from `CTFontUIFontType`.
const SYSTEM_FONT: u32 = 2;
const SYSTEM_FONT_BOLD: u32 = 3;
/// `kCGImageAlphaOnly`: one byte of coverage per pixel.
const ALPHA_ONLY: u32 = 7;
const ATLAS_WIDTH: usize = 1024;
/// Printable ASCII, and Latin-1 for umlauts and the like.
const RANGES: [std::ops::RangeInclusive<u16>; 2] = [0x20..=0x7E, 0xA0..=0xFF];
const EXTRA: &str = "–—…•„“”’←→↑↓∞";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Style {
    Small,
    Body,
    Strong,
    Title,
    Huge,
    Logo,
}

impl Style {
    const ALL: [Self; 6] = [
        Self::Small,
        Self::Body,
        Self::Strong,
        Self::Title,
        Self::Huge,
        Self::Logo,
    ];

    /// Size in points.
    fn size(self) -> f64 {
        match self {
            Self::Small => 11.0,
            Self::Body | Self::Strong => 13.0,
            Self::Title => 17.0,
            Self::Huge => 28.0,
            Self::Logo => 68.0,
        }
    }

    fn kind(self) -> u32 {
        match self {
            Self::Small | Self::Body => SYSTEM_FONT,
            Self::Strong | Self::Title | Self::Huge | Self::Logo => SYSTEM_FONT_BOLD,
        }
    }
}

/// Where a glyph is in the atlas, and where it goes relative to the pen. In pixels.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Glyph {
    pub atlas: [f32; 4],
    pub left: f32,
    /// From the baseline to the top edge. Negative is up.
    pub top: f32,
    pub advance: f32,
}

pub(crate) struct Face {
    glyphs: HashMap<char, Glyph>,
    pub ascent: f32,
    pub descent: f32,
    /// Width that every digit takes up, so that changing numbers do not jitter.
    digit: f32,
}

/// All styles at one scale.
pub(crate) struct Fonts {
    pub atlas: Texture,
    faces: HashMap<Style, Face>,
}

impl Fonts {
    /// `scale` is the number of pixels per point.
    pub fn new(device: &Device, scale: f32) -> Self {
        let characters: Vec<u16> = RANGES
            .into_iter()
            .flatten()
            .chain(EXTRA.encode_utf16())
            .collect();
        let mut packer = Packer::default();
        let mut faces = HashMap::new();
        let mut drawings = Vec::new();
        for style in Style::ALL {
            let size = style.size() * f64::from(scale);
            let font = unsafe {
                let font = ffi::CTFontCreateUIFontForLanguage(style.kind(), size, null_mut());
                Obj::from_owned(font).expect("no system font")
            };
            let (face, glyphs) = load_face(&font, &characters, &mut packer);
            faces.insert(style, face);
            drawings.push((font, glyphs));
        }

        let height = packer.height();
        let mut pixels = vec![0u8; ATLAS_WIDTH * height];
        unsafe {
            let context = ffi::CGBitmapContextCreate(
                pixels.as_mut_ptr(),
                ATLAS_WIDTH,
                height,
                8,
                ATLAS_WIDTH,
                null_mut(),
                ALPHA_ONLY,
            );
            let context = Obj::from_owned(context).expect("no bitmap context");
            for (font, glyphs) in &drawings {
                draw_glyphs(font.id(), context.id(), height, glyphs);
            }
        }
        Self {
            atlas: device.new_mask(ATLAS_WIDTH, &pixels),
            faces,
        }
    }

    pub fn face(&self, style: Style) -> &Face {
        &self.faces[&style]
    }
}

impl Face {
    /// Calls `place` with every glyph and the position of the pen. Returns the width.
    pub fn layout(&self, text: &str, mut place: impl FnMut(&Glyph, f32)) -> f32 {
        let mut pen = 0.0;
        for character in text.chars() {
            let Some(glyph) = self
                .glyphs
                .get(&character)
                .or_else(|| self.glyphs.get(&'?'))
            else {
                continue;
            };
            if character.is_ascii_digit() {
                place(glyph, pen + (self.digit - glyph.advance) * 0.5);
                pen += self.digit;
            } else {
                place(glyph, pen);
                pen += glyph.advance;
            }
        }
        pen
    }
}

/// A glyph that still has to be drawn: its number, and where the pen goes in the atlas.
type Drawing = (u16, Point);

fn load_face(font: &Obj, characters: &[u16], packer: &mut Packer) -> (Face, Vec<Drawing>) {
    let count = characters.len();
    let mut ids = vec![0u16; count];
    let mut advances = vec![Size::default(); count];
    let mut bounds = vec![Rect::default(); count];
    let length = count as isize;
    let (ascent, descent) = unsafe {
        let font = font.id();
        // Returns false if a glyph is missing. Those get the number 0 and are left out below.
        ffi::CTFontGetGlyphsForCharacters(font, characters.as_ptr(), ids.as_mut_ptr(), length);
        ffi::CTFontGetAdvancesForGlyphs(font, 0, ids.as_ptr(), advances.as_mut_ptr(), length);
        ffi::CTFontGetBoundingRectsForGlyphs(font, 0, ids.as_ptr(), bounds.as_mut_ptr(), length);
        (ffi::CTFontGetAscent(font), ffi::CTFontGetDescent(font))
    };

    let mut glyphs = HashMap::new();
    let mut drawings = Vec::new();
    for i in 0..count {
        let Some(character) = char::from_u32(characters[i].into()).filter(|_| ids[i] != 0) else {
            continue;
        };
        let Rect { origin, size } = bounds[i];
        let advance = advances[i].width as f32;
        if size.width <= 0.0 || size.height <= 0.0 {
            let space = Glyph {
                advance,
                ..Glyph::default()
            };
            glyphs.insert(character, space);
            continue;
        }
        // Whole pixels, with one to spare for smooth edges. CoreText counts y upwards.
        let left = origin.x.floor() - 1.0;
        let bottom = origin.y.floor() - 1.0;
        let width = (origin.x + size.width).ceil() + 1.0 - left;
        let height = (origin.y + size.height).ceil() + 1.0 - bottom;
        let (x, y) = packer.place(width as usize, height as usize);
        let glyph = Glyph {
            atlas: [x as f32, y as f32, width as f32, height as f32],
            left: left as f32,
            top: -(bottom + height) as f32,
            advance,
        };
        glyphs.insert(character, glyph);
        let pen = Point {
            x: x as f64 - left,
            y: y as f64 + height + bottom,
        };
        drawings.push((ids[i], pen));
    }
    let digit = ('0'..='9')
        .filter_map(|c| glyphs.get(&c))
        .fold(0.0, |widest: f32, glyph| widest.max(glyph.advance));
    let face = Face {
        glyphs,
        ascent: ascent as f32,
        descent: descent as f32,
        digit,
    };
    (face, drawings)
}

unsafe fn draw_glyphs(font: Id, context: Id, height: usize, drawings: &[Drawing]) {
    let ids: Vec<u16> = drawings.iter().map(|(id, _)| *id).collect();
    let pens: Vec<Point> = drawings
        .iter()
        .map(|(_, pen)| Point {
            x: pen.x,
            y: height as f64 - pen.y,
        })
        .collect();
    unsafe { ffi::CTFontDrawGlyphs(font, ids.as_ptr(), pens.as_ptr(), ids.len(), context) }
}

/// Places rectangles in rows from top to bottom.
#[derive(Default)]
struct Packer {
    x: usize,
    y: usize,
    row_height: usize,
}

impl Packer {
    fn place(&mut self, width: usize, height: usize) -> (usize, usize) {
        assert!(width <= ATLAS_WIDTH, "glyph is too wide");
        if self.x + width > ATLAS_WIDTH {
            self.y += self.row_height;
            (self.x, self.row_height) = (0, 0);
        }
        let place = (self.x, self.y);
        self.x += width;
        self.row_height = self.row_height.max(height);
        place
    }

    fn height(&self) -> usize {
        (self.y + self.row_height).max(1)
    }
}
