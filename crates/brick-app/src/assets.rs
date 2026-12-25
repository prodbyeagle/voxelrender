//! Files that can be changed while the game runs: the colors of materials, the biomes, the trees,
//! particles, and presets.

use crate::effects;
use crate::icons;
use crate::presets::{self, Preset};
use brick_core::{error, info};
use brick_gen::{Biome, DEFAULT_BIOMES, parse_biomes};
use brick_particles::Effect;
use brick_trees::{DEFAULT_TREES, Kind, parse_trees};
use brick_world::{DEFAULT_MATERIALS, Material, parse_materials};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

const POLL_INTERVAL: Duration = Duration::from_millis(300);

pub struct Assets {
    materials: File,
    biomes: File,
    trees: File,
    /// What `biomes.cfg` can choose from.
    kinds: Vec<Kind>,
    presets: File,
    /// In the order of [`effects::FILES`].
    effects: Vec<(File, Effect)>,
    next_poll: Instant,
}

/// The biomes, and the trees that grow in them.
pub type Nature = (Vec<Biome>, Vec<Kind>);

/// What was changed and read without mistakes since the last look.
#[derive(Default)]
pub struct Changes {
    pub materials: Option<Vec<Material>>,
    pub nature: Option<Nature>,
    pub presets: Option<Vec<Preset>>,
    pub effects: Option<Vec<Effect>>,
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
    fn poll<T>(&mut self, parse: impl Fn(&str) -> Result<T, String>) -> Option<T> {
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

    fn load<T>(&mut self, parse: impl Fn(&str) -> Result<T, String>) -> T {
        self.poll(&parse)
            .unwrap_or_else(|| parse(self.included).expect("included files are valid"))
    }
}

/// Also reports icons that do not exist, of which `brick-gen` knows nothing.
fn read_biomes(text: &str, trees: &[Kind]) -> Result<Vec<Biome>, String> {
    let biomes = parse_biomes(text, trees)?;
    for biome in &biomes {
        if let Some(icon) = &biome.icon
            && icons::by_name(icon).is_none()
        {
            error!("{}: there is no icon `{icon}` in this build", biome.name);
        }
    }
    Ok(biomes)
}

impl Assets {
    /// Reads all files. Those that are missing or have mistakes are replaced by the included ones.
    pub fn load() -> (Self, Vec<Material>, Nature) {
        let load_effect = |&(name, text): &(&str, &'static str)| {
            let mut file = File::new(&format!("particles/{name}.cfg"), text);
            let effect = file.load(|text| Effect::parse(name, text));
            (file, effect)
        };
        let mut assets = Self {
            materials: File::new("materials.cfg", DEFAULT_MATERIALS),
            biomes: File::new("biomes.cfg", DEFAULT_BIOMES),
            trees: File::new("trees.cfg", DEFAULT_TREES),
            kinds: Vec::new(),
            presets: File::new("presets.cfg", presets::INCLUDED),
            effects: effects::FILES.iter().map(load_effect).collect(),
            next_poll: Instant::now(),
        };
        let materials = assets.materials.load(parse_materials);
        let mut kinds = assets.trees.load(parse_trees);
        let biomes = assets.biomes.poll(|text| read_biomes(text, &kinds));
        // The included biomes only know the included trees.
        let biomes = biomes.unwrap_or_else(|| {
            let (biomes, trees) = brick_gen::included();
            kinds = trees;
            biomes
        });
        assets.kinds = kinds.clone();
        (assets, materials, (biomes, kinds))
    }

    pub fn presets(&mut self) -> Vec<Preset> {
        self.presets.load(presets::parse)
    }

    pub fn effects(&self) -> Vec<Effect> {
        self.effects
            .iter()
            .map(|(_, effect)| effect.clone())
            .collect()
    }

    /// Looks for changes, but not more often than needed.
    pub fn poll(&mut self) -> Changes {
        let now = Instant::now();
        if now < self.next_poll {
            return Changes::default();
        }
        self.next_poll = now + POLL_INTERVAL;
        if let Some(kinds) = self.trees.poll(parse_trees) {
            self.kinds = kinds;
            // Biomes know trees by their place in the list, so they have to be read again.
            self.biomes.seen = None;
        }
        let biomes = self.biomes.poll(|text| read_biomes(text, &self.kinds));
        let mut effects_changed = false;
        for (file, effect) in &mut self.effects {
            if let Some(changed) = file.poll(|text| Effect::parse(&effect.name, text)) {
                *effect = changed;
                effects_changed = true;
            }
        }
        let changes = Changes {
            materials: self.materials.poll(parse_materials),
            nature: biomes.map(|biomes| (biomes, self.kinds.clone())),
            presets: self.presets.poll(presets::parse),
            effects: effects_changed.then(|| self.effects()),
        };
        if changes.materials.is_some() {
            info!("materials reloaded");
        }
        if changes.nature.is_some() {
            info!("biomes and trees reloaded");
        }
        if changes.effects.is_some() {
            info!("particles reloaded");
        }
        changes
    }
}
