//! Platform-independent foundations: math, logging, configuration, timing and PNG files.

pub mod config;
pub mod files;
mod inflate;
pub mod log;
pub mod math;
pub mod mood;
pub mod png;
pub mod stats;
pub mod trace;

pub use config::Config;
pub use math::Vec3;
pub use mood::Mood;
pub use stats::FrameStats;

/// Types that can be copied to and from the GPU as raw bytes.
///
/// # Safety
/// The type must have a fixed `repr(C)` or `repr(transparent)` layout without padding, and every
/// bit pattern must be valid.
pub unsafe trait Pod: Copy + 'static {}

unsafe impl Pod for u8 {}
unsafe impl Pod for u16 {}
unsafe impl Pod for u32 {}
unsafe impl Pod for f32 {}
unsafe impl<T: Pod, const N: usize> Pod for [T; N] {}

pub fn bytes_of<T: Pod>(values: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), size_of_val(values)) }
}
