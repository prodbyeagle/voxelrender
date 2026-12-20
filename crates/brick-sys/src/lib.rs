//! Raw FFI to libobjc and the macOS system frameworks. No crates involved.

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
compile_error!("Brickstorm supports macOS on Apple silicon only");

pub mod audio;
pub mod ffi;
pub mod objc;
pub mod sel;

pub use objc::{AutoreleasePool, Id, Obj, Sel, class, nsstring, string_from};
