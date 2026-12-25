//! Particles: small cubes of what the world is made of, up to millions of them.
//!
//! An [`Effect`] is a file made of building blocks, and has one or more [`Layer`]s. This crate reads
//! them and says how particles move. `brick-render` runs `shaders/particles.metal` and puts them into
//! the image. `docs/particles.md` explains why it works that way.
//!
//! - `layer` has the table of all numbers of a layer. Files, checks and the shader follow from it.
//! - `effect` reads files.
//! - `air` moves what is all around the camera, like snow. Nothing of it is stored: where a particle is
//!   follows from its number and from how far wind and time have carried all of them.
//! - `sources` says what starts where in every frame: bursts, and things that go on, like a torch or a
//!   burning sword. Their particles are stored, fly on their own and hit the world.
//! - `pool` knows which part of that storage is in use.

mod air;
mod effect;
mod layer;
mod pool;
mod sources;

pub use air::{AIR_BOXES, AIR_COUNT, Air, Drift};
pub use effect::{Effect, LayerView, Paint, tables};
pub use layer::{Color, Curve, Layer, NUMBERS, Numbers, WORDS, numbers_struct};
pub use pool::POOL_ROOM;
pub use sources::{MOST_ORDERS, OrderView, Place, SourceId, Sources};

/// The shader, which needs the others of `brick-render` and [`numbers_struct`] before it.
pub const SHADER: &str = include_str!("../shaders/particles.metal");
/// Where its file is.
pub const SHADER_FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/shaders");
