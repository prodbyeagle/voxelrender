//! A sound engine: clips read from files, played from places in the world, and
//! mixed for two ears. It knows nothing about the game.
//!
//! The game talks to an [`Engine`], which sends messages to the [`Mixer`] on the thread of the sound
//! device. That thread neither waits nor allocates. Tests let a mixer play into memory instead.
//!
//! Positions are in meters, and directions are unit vectors.

mod engine;
mod filter;
mod mixer;
mod reverb;
mod space;
pub mod tools;

pub use brick_sys::audio::read;
pub use engine::{Engine, Key, Levels};
pub use mixer::{Clip, Mixer, Params, Scene};
pub use space::{Listener, Place, loudness};

pub const SAMPLE_RATE: u32 = brick_sys::audio::SAMPLE_RATE;
pub(crate) const RATE: f32 = SAMPLE_RATE as f32;

/// Groups of sounds with a volume of their own. What they are for is up to the game.
pub const BUSES: usize = 8;
