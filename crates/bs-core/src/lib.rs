//! Platform-independent foundations: logging, configuration and frame timing.

pub mod config;
pub mod log;
pub mod stats;

pub use config::Config;
pub use stats::FrameStats;
