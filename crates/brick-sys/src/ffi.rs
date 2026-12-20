//! C functions, constants and by-value structs from the system frameworks.

use crate::Id;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Size {
    pub width: f64,
    pub height: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub origin: Point,
    pub size: Size,
}

/// `MTLRegion`: an `MTLOrigin` followed by an `MTLSize`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Region {
    pub origin: [usize; 3],
    pub size: [usize; 3],
}

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    pub static NSDefaultRunLoopMode: Id;
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {}

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {}

#[link(name = "MetalFX", kind = "framework")]
unsafe extern "C" {}

#[link(name = "Metal", kind = "framework")]
unsafe extern "C" {
    pub fn MTLCreateSystemDefaultDevice() -> Id;
}

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    pub fn CTFontCreateUIFontForLanguage(kind: u32, size: f64, language: Id) -> Id;
    pub fn CTFontGetAscent(font: Id) -> f64;
    pub fn CTFontGetDescent(font: Id) -> f64;
    pub fn CTFontGetGlyphsForCharacters(
        font: Id,
        characters: *const u16,
        glyphs: *mut u16,
        count: isize,
    ) -> bool;
    pub fn CTFontGetAdvancesForGlyphs(
        font: Id,
        orientation: u32,
        glyphs: *const u16,
        advances: *mut Size,
        count: isize,
    ) -> f64;
    pub fn CTFontGetBoundingRectsForGlyphs(
        font: Id,
        orientation: u32,
        glyphs: *const u16,
        bounds: *mut Rect,
        count: isize,
    ) -> Rect;
    pub fn CTFontDrawGlyphs(
        font: Id,
        glyphs: *const u16,
        positions: *const Point,
        count: usize,
        context: Id,
    );
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    pub fn CGBitmapContextCreate(
        data: *mut u8,
        width: usize,
        height: usize,
        bits_per_component: usize,
        bytes_per_row: usize,
        color_space: Id,
        info: u32,
    ) -> Id;
    pub fn CGAssociateMouseAndMouseCursorPosition(connected: u32) -> i32;
    pub fn CGDisplayHideCursor(display: u32) -> i32;
    pub fn CGDisplayShowCursor(display: u32) -> i32;
    pub fn CGMainDisplayID() -> u32;
}
