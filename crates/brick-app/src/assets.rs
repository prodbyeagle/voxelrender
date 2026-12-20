//! Files that can be changed while the game runs: the colors of materials, the biomes,
//! and presets.

use crate::presets::{self, Preset};
use brick_core::{error, info};
use brick_gen::{Biome, DEFAULT_BIOMES, parse_biomes};
use brick_world::{DEFAULT_MATERIALS, Material, parse_materials};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const POLL_INTERVAL: Duration = Duration::from_millis(300);

pub struct Assets {
    materials: File,
    biomes: File,
    presets: File,
    next_poll: Instant,
}

/// What was changed and read without mistakes since the last look.
#[derive(Default)]
pub struct Changes {
    pub materials: Option<Vec<Material>>,
    pub biomes: Option<Vec<Biome>>,
    pub presets: Option<Vec<Preset>>,
}

struct File {
    path: PathBuf,
    /// Used where the file does not exist, as on another computer.
    included: &'static str,
    seen: Option<SystemTime>,
}

impl File {
    fn new(name: &str, included: &'static str) -> Self {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        Self {
            path: assets.join(name),
            included,
            seen: None,
        }
    }

    /// Reads the file if it changed.
    fn poll<T>(&mut self, parse: fn(&str) -> Result<T, String>) -> Option<T> {
        let modified = fs::metadata(&self.path).and_then(|m| m.modified()).ok()?;
        if self.seen == Some(modified) {
            return None;
        }
        // Editors may replace a file in two steps. Try again at the next poll.
        let text = fs::read_to_string(&self.path).ok()?;
        self.seen = Some(modified);
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        match parse(&text) {
            Ok(value) => Some(value),
            Err(e) => {
                error!("{name} was not applied: {e}");
                None
            }
        }
    }

    fn load<T>(&mut self, parse: fn(&str) -> Result<T, String>) -> T {
        self.poll(parse)
            .unwrap_or_else(|| parse(self.included).expect("included files are valid"))
    }
}

impl Assets {
    /// Reads all files. Those that are missing or have mistakes are replaced by the included ones.
    pub fn load() -> (Self, Vec<Material>, Vec<Biome>) {
        let mut assets = Self {
            materials: File::new("materials.cfg", DEFAULT_MATERIALS),
            biomes: File::new("biomes.cfg", DEFAULT_BIOMES),
            presets: File::new("presets.cfg", presets::INCLUDED),
            next_poll: Instant::now(),
        };
        let materials = assets.materials.load(parse_materials);
        let biomes = assets.biomes.load(parse_biomes);
        (assets, materials, biomes)
    }

    pub fn presets(&mut self) -> Vec<Preset> {
        self.presets.load(presets::parse)
    }

    /// Looks for changes, but not more often than needed.
    pub fn poll(&mut self) -> Changes {
        let now = Instant::now();
        if now < self.next_poll {
            return Changes::default();
        }
        self.next_poll = now + POLL_INTERVAL;
        let changes = Changes {
            materials: self.materials.poll(parse_materials),
            biomes: self.biomes.poll(parse_biomes),
            presets: self.presets.poll(presets::parse),
        };
        if changes.materials.is_some() {
            info!("materials reloaded");
        }
        if changes.biomes.is_some() {
            info!("biomes reloaded");
        }
        changes
    }
}
