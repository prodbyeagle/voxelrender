//! Trees: models that are grown once and then stand all over the world.
//!
//! `assets/trees.cfg` describes the kinds. Each has some models, from small to large, which are made
//! when they are first needed and can be turned and mirrored. This crate knows nothing about the land.
//! The generator decides which tree stands where, and copies its voxels into the world.

mod grow;
mod kind;
mod model;
#[cfg(test)]
mod preview;
mod random;

pub use kind::{DEFAULT_TREES, Form, Kind, Rustle, find, parse_trees};
pub use model::{AIR, Model, PARTS, Part};

use brick_world::{Scale, Voxel, materials};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

/// Models of each kind, from the smallest to the largest.
pub const SIZES: usize = 8;
/// Ways to place each of them: turned by quarters, and mirrored.
pub const TURNS: u8 = 8;

/// The models of all kinds, for one size of voxels.
pub struct Library {
    kinds: Vec<Kind>,
    scale: Scale,
    levels: usize,
    models: Vec<OnceLock<Model>>,
}

impl Library {
    /// `levels` is the number of levels of detail that have trees.
    pub fn new(kinds: Vec<Kind>, scale: Scale, levels: usize) -> Self {
        Self {
            models: (0..kinds.len() * SIZES).map(|_| OnceLock::new()).collect(),
            kinds,
            scale,
            levels,
        }
    }

    /// Like [`Library::new`], but takes the last one again if it was the same. Worlds are often built
    /// anew with the same trees.
    pub fn shared(kinds: &[Kind], scale: Scale, levels: usize) -> Arc<Self> {
        static LAST: Mutex<Option<Arc<Library>>> = Mutex::new(None);
        let mut last = LAST.lock().unwrap_or_else(|e| e.into_inner());
        match &*last {
            Some(last) if last.scale == scale && last.levels == levels && last.kinds == kinds => {
                Arc::clone(last)
            }
            _ => {
                let library = Arc::new(Self::new(kinds.to_vec(), scale, levels));
                *last = Some(Arc::clone(&library));
                library
            }
        }
    }

    pub fn kinds(&self) -> &[Kind] {
        &self.kinds
    }

    /// Makes all models of some kinds that are not there yet, on several threads. Left to
    /// [`Library::model`], threads that need the same one would wait for each other.
    pub fn grow(&self, kinds: &[usize], threads: usize) {
        // The largest take longest. Started last, the others would have to wait for them.
        let models = (0..SIZES)
            .rev()
            .flat_map(|size| kinds.iter().map(move |kind| (*kind, size)));
        let missing: Vec<(usize, usize)> = models
            .filter(|(kind, size)| self.models[kind * SIZES + size].get().is_none())
            .collect();
        let next = AtomicUsize::new(0);
        thread::scope(|scope| {
            for _ in 0..threads.min(missing.len()) {
                scope.spawn(|| {
                    while let Some((kind, size)) = missing.get(next.fetch_add(1, Ordering::Relaxed))
                    {
                        self.model(*kind, *size);
                    }
                });
            }
        });
    }

    /// The model of a kind with a size from 0 to [`SIZES`] - 1.
    pub fn model(&self, kind: usize, size: usize) -> &Model {
        self.models[kind * SIZES + size].get_or_init(|| {
            let description = &self.kinds[kind];
            let seed = (kind * SIZES + size) as u32 + 1;
            let plan = grow::grow(description, size as f32 / (SIZES - 1) as f32, seed);
            Model::new(description, &plan, seed, self.scale.meters(), self.levels)
        })
    }
}

/// The material of every [`Part`] of a tree. `pick` is a number from 0 to 1 that chooses one of the
/// colors of leaves.
pub fn colors(kind: &Kind, pick: f32) -> [Voxel; PARTS] {
    let chosen = (pick * kind.leaves.len() as f32) as usize;
    let leaves = kind.leaves.get(chosen.min(kind.leaves.len().max(1) - 1));
    let [main, light] = leaves.copied().unwrap_or([kind.bark; 2]);
    [
        materials::AIR,
        kind.bark,
        kind.marks,
        main,
        light,
        kind.accent.0,
        kind.cover.0,
    ]
}
