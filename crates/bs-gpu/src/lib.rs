//! A safe wrapper over the parts of Metal the engine uses.
//!
//! Methods that receive autoreleased objects expect an [`AutoreleasePool`](bs_sys::AutoreleasePool)
//! to be active, normally the one around each frame.

use bs_sys::ffi::{self, Region, Size};
use bs_sys::{Id, Obj, class, msg, sel, string_from};

pub use bs_sys::ffi::ClearColor;

const PIXEL_FORMAT_RGBA8: usize = 70;
const PIXEL_FORMAT_BGRA8_SRGB: usize = 81;
const LOAD_ACTION_CLEAR: usize = 2;
const STORE_ACTION_STORE: usize = 1;
const STORAGE_MODE_SHARED: usize = 0;
const USAGE_RENDER_TARGET: usize = 4;
const STATUS_COMPLETED: usize = 4;
const STATUS_ERROR: usize = 5;

#[derive(Clone)]
pub struct Device(Obj);

impl Device {
    pub fn system_default() -> Option<Self> {
        unsafe { Obj::from_owned(ffi::MTLCreateSystemDefaultDevice()).map(Self) }
    }

    pub fn name(&self) -> String {
        unsafe { string_from(msg![self.0.id(), sel::name(); Id]) }
    }

    pub fn supports_raytracing(&self) -> bool {
        unsafe { msg![self.0.id(), sel::supports_raytracing(); bool] }
    }

    pub fn new_queue(&self) -> Queue {
        unsafe {
            let queue = msg![self.0.id(), sel::new_command_queue(); Id];
            Queue(Obj::from_owned(queue).expect("Metal command queue creation failed"))
        }
    }

    /// Creates an RGBA8 render target the CPU can read.
    pub fn new_readable_target(&self, width: usize, height: usize) -> Texture {
        unsafe {
            let descriptor = msg![class(c"MTLTextureDescriptor"), sel::texture_2d_descriptor(),
                PIXEL_FORMAT_RGBA8 => usize, width => usize, height => usize, false => bool; Id];
            msg![descriptor, sel::set_storage_mode(), STORAGE_MODE_SHARED => usize; ()];
            msg![descriptor, sel::set_usage(), USAGE_RENDER_TARGET => usize; ()];
            let texture = msg![self.0.id(), sel::new_texture(), descriptor => Id; Id];
            Texture {
                obj: Obj::from_owned(texture).expect("Metal texture creation failed"),
                width,
                height,
            }
        }
    }
}

pub struct Texture {
    obj: Obj,
    width: usize,
    height: usize,
}

impl Texture {
    /// Copies the RGBA8 pixels out, row by row. The GPU must be done writing them.
    pub fn read(&self) -> Vec<[u8; 4]> {
        let mut pixels = vec![[0u8; 4]; self.width * self.height];
        let region = Region {
            origin: [0; 3],
            size: [self.width, self.height, 1],
        };
        unsafe {
            msg![self.obj.id(), sel::get_bytes(), pixels.as_mut_ptr().cast() => Id,
                self.width * 4 => usize, region => Region, 0 => usize; ()];
        }
        pixels
    }
}

pub struct Queue(Obj);

impl Queue {
    pub fn new_commands(&self) -> Commands {
        unsafe {
            let buffer = msg![self.0.id(), sel::command_buffer(); Id];
            Commands(Obj::retain(buffer).expect("Metal command buffer creation failed"))
        }
    }
}

/// A command buffer that is still being recorded.
pub struct Commands(Obj);

impl Commands {
    pub fn clear(&mut self, target: &Texture, color: ClearColor) {
        unsafe { self.clear_texture(target.obj.id(), color) }
    }

    pub fn clear_drawable(&mut self, drawable: &Drawable, color: ClearColor) {
        unsafe { self.clear_texture(msg![drawable.0.id(), sel::texture(); Id], color) }
    }

    unsafe fn clear_texture(&mut self, texture: Id, color: ClearColor) {
        unsafe {
            let pass = msg![class(c"MTLRenderPassDescriptor"), sel::render_pass_descriptor(); Id];
            let attachments = msg![pass, sel::color_attachments(); Id];
            let target = msg![attachments, sel::object_at_indexed_subscript(), 0 => usize; Id];
            msg![target, sel::set_texture(), texture => Id; ()];
            msg![target, sel::set_load_action(), LOAD_ACTION_CLEAR => usize; ()];
            msg![target, sel::set_store_action(), STORE_ACTION_STORE => usize; ()];
            msg![target, sel::set_clear_color(), color => ClearColor; ()];
            let encoder = msg![self.0.id(), sel::render_command_encoder(), pass => Id; Id];
            msg![encoder, sel::end_encoding(); ()];
        }
    }

    /// Shows the drawable once these commands have finished.
    pub fn present(&mut self, drawable: Drawable) {
        unsafe { msg![self.0.id(), sel::present_drawable(), drawable.0.id() => Id; ()] }
    }

    pub fn commit(self) -> Submission {
        unsafe { msg![self.0.id(), sel::commit(); ()] };
        Submission(self.0)
    }
}

/// Commands the GPU has been given.
pub struct Submission(Obj);

impl Submission {
    /// `None` while running, then the GPU time in milliseconds or Metal's error message.
    pub fn poll(&self) -> Option<Result<f64, String>> {
        let id = self.0.id();
        unsafe {
            match msg![id, sel::status(); usize] {
                STATUS_COMPLETED => {
                    let start = msg![id, sel::gpu_start_time(); f64];
                    let end = msg![id, sel::gpu_end_time(); f64];
                    Some(Ok((end - start) * 1000.0))
                }
                STATUS_ERROR => {
                    let error = msg![id, sel::error(); Id];
                    Some(Err(if error.is_null() {
                        "unknown GPU error".into()
                    } else {
                        string_from(msg![error, sel::localized_description(); Id])
                    }))
                }
                _ => None,
            }
        }
    }

    /// Blocks until the GPU is done.
    pub fn wait(&self) -> Result<f64, String> {
        unsafe { msg![self.0.id(), sel::wait_until_completed(); ()] };
        self.poll()
            .expect("command buffer still running after waiting for it")
    }
}

/// A `CAMetalLayer`: the swapchain behind a window.
pub struct Surface {
    layer: Obj,
    size: (u32, u32),
    scale: f64,
}

impl Surface {
    pub fn new(device: &Device, vsync: bool) -> Self {
        unsafe {
            let layer = Obj::from_owned(msg![class(c"CAMetalLayer"), sel::new(); Id])
                .expect("CAMetalLayer creation failed");
            msg![layer.id(), sel::set_device(), device.0.id() => Id; ()];
            msg![layer.id(), sel::set_pixel_format(), PIXEL_FORMAT_BGRA8_SRGB => usize; ()];
            msg![layer.id(), sel::set_display_sync_enabled(), vsync => bool; ()];
            Self {
                layer,
                size: (0, 0),
                scale: 0.0,
            }
        }
    }

    /// The layer, for attaching to a view.
    pub fn layer(&self) -> &Obj {
        &self.layer
    }

    /// Sets the size in pixels. Returns whether anything changed.
    pub fn resize(&mut self, width: u32, height: u32, scale: f64) -> bool {
        if (width, height) == self.size && scale == self.scale || width == 0 || height == 0 {
            return false;
        }
        (self.size, self.scale) = ((width, height), scale);
        let size = Size {
            width: width.into(),
            height: height.into(),
        };
        unsafe {
            msg![self.layer.id(), sel::set_contents_scale(), scale => f64; ()];
            msg![self.layer.id(), sel::set_drawable_size(), size => Size; ()];
        }
        true
    }

    /// Waits for a free drawable. `None` means Metal timed out and the frame should be skipped.
    pub fn next_drawable(&self) -> Option<Drawable> {
        unsafe { Obj::retain(msg![self.layer.id(), sel::next_drawable(); Id]).map(Drawable) }
    }
}

pub struct Drawable(Obj);
