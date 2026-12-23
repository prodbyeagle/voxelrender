//! C functions, constants and by-value structs from the system frameworks.

use crate::Id;
use std::ffi::c_void;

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

/// `NSRange`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub location: usize,
    pub length: usize,
}

/// `MTLClearColor`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct ClearColor(pub [f64; 4]);

#[link(name = "Foundation", kind = "framework")]
unsafe extern "C" {
    pub static NSDefaultRunLoopMode: Id;
}

#[link(name = "AppKit", kind = "framework")]
unsafe extern "C" {
    /// The run loop mode while the mouse drags something, such as the edge of a window.
    pub static NSEventTrackingRunLoopMode: Id;
}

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

/// `AudioComponentDescription`.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct AudioComponentDescription {
    pub kind: u32,
    pub subtype: u32,
    pub manufacturer: u32,
    pub flags: u32,
    pub flags_mask: u32,
}

/// `AudioStreamBasicDescription`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct AudioFormat {
    pub sample_rate: f64,
    pub format: u32,
    pub flags: u32,
    pub bytes_per_packet: u32,
    pub frames_per_packet: u32,
    pub bytes_per_frame: u32,
    pub channels: u32,
    pub bits_per_channel: u32,
    pub reserved: u32,
}

/// `AudioBufferList` with a single buffer, which is what interleaved sound uses.
#[repr(C)]
pub(crate) struct AudioBuffers {
    pub count: u32,
    /// C aligns the buffer that follows to its pointer.
    pub padding: u32,
    pub channels: u32,
    pub bytes: u32,
    pub data: *mut c_void,
}

/// `AURenderCallback`.
pub(crate) type RenderCallback = unsafe extern "C" fn(
    context: *mut c_void,
    flags: *mut u32,
    time: *const c_void,
    bus: u32,
    frames: u32,
    buffers: *mut AudioBuffers,
) -> i32;

/// `AURenderCallbackStruct`.
#[repr(C)]
pub(crate) struct RenderCallbackEntry {
    pub callback: RenderCallback,
    pub context: *mut c_void,
}

#[link(name = "AudioToolbox", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn AudioComponentFindNext(
        after: *mut c_void,
        description: *const AudioComponentDescription,
    ) -> *mut c_void;
    pub(crate) fn AudioComponentInstanceNew(component: *mut c_void, unit: *mut *mut c_void) -> i32;
    pub(crate) fn AudioComponentInstanceDispose(unit: *mut c_void) -> i32;
    pub(crate) fn AudioUnitSetProperty(
        unit: *mut c_void,
        property: u32,
        scope: u32,
        element: u32,
        data: *const c_void,
        size: u32,
    ) -> i32;
    pub(crate) fn AudioUnitInitialize(unit: *mut c_void) -> i32;
    pub(crate) fn AudioUnitUninitialize(unit: *mut c_void) -> i32;
    pub(crate) fn AudioOutputUnitStart(unit: *mut c_void) -> i32;
    pub(crate) fn AudioOutputUnitStop(unit: *mut c_void) -> i32;
    pub(crate) fn ExtAudioFileOpenURL(url: *const c_void, file: *mut *mut c_void) -> i32;
    pub(crate) fn ExtAudioFileDispose(file: *mut c_void) -> i32;
    pub(crate) fn ExtAudioFileGetProperty(
        file: *mut c_void,
        property: u32,
        size: *mut u32,
        data: *mut c_void,
    ) -> i32;
    pub(crate) fn ExtAudioFileSetProperty(
        file: *mut c_void,
        property: u32,
        size: u32,
        data: *const c_void,
    ) -> i32;
    pub(crate) fn ExtAudioFileRead(
        file: *mut c_void,
        frames: *mut u32,
        buffers: *mut AudioBuffers,
    ) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    pub(crate) fn CFURLCreateFromFileSystemRepresentation(
        allocator: *const c_void,
        path: *const u8,
        length: isize,
        is_directory: u8,
    ) -> *const c_void;
    pub(crate) fn CFRelease(object: *const c_void);
}
