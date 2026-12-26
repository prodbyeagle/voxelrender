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

use brick_world::{Voxel, materials};

mod air;
mod effect;
mod layer;
mod pool;
mod sources;

pub use air::{AIR_BOXES, AIR_COUNT, Air, Drift, wrapped};
pub use effect::{Effect, LayerView, Paint, tables};
pub use layer::{Color, Curve, Layer, NUMBERS, Numbers, WORDS, numbers_struct};
pub use pool::POOL_ROOM;
pub use sources::{MOST_ORDERS, OrderView, Place, SourceId, Sources};

/// Materials of trees and giant mushrooms: what is under them is not ground, and leaves fall from the
/// first list.
pub const LEAVES: &[Voxel] = &[
    materials::LEAVES,
    materials::LEAVES_LIGHT,
    materials::BIRCH_LEAVES,
    materials::BIRCH_LIGHT,
    materials::AUTUMN_RED,
    materials::AUTUMN_ORANGE,
    materials::AUTUMN_YELLOW,
    materials::BLOSSOM,
    materials::BLOSSOM_LIGHT,
    materials::SAVANNA_LEAVES,
    materials::SAVANNA_LIGHT,
    materials::MAGIC_LEAVES,
    materials::MAGIC_LIGHT,
    materials::WILLOW_LEAVES,
    materials::WILLOW_LIGHT,
    materials::JUNGLE_LEAVES,
    materials::JUNGLE_LIGHT,
];
pub const TREES: &[Voxel] = &[
    materials::PINE_LEAVES,
    materials::PINE_LIGHT,
    materials::PALM_LEAVES,
    materials::MAGIC_GLOW,
    materials::WOOD,
    materials::BIRCH_WOOD,
    materials::DARK_WOOD,
    materials::MAGIC_WOOD,
    materials::PINE_WOOD,
    materials::CHERRY_WOOD,
    materials::PALM_WOOD,
    materials::DEAD_WOOD,
    materials::MUSHROOM_STEM,
    materials::MUSHROOM_GILLS,
    materials::MUSHROOM_RED,
    materials::MUSHROOM_PURPLE,
    materials::MUSHROOM_GLOW,
    materials::BROWN_MUSHROOM,
];

/// The shader, which needs the others of `brick-render` and [`numbers_struct`] before it.
pub const SHADER: &str = include_str!("../shaders/particles.metal");
/// Where its file is.
pub const SHADER_FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/shaders");
