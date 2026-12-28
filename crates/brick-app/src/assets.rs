//! Files that can be changed while the game runs: the colors of materials, the biomes, the trees,
//! particles, and presets.

use crate::effects;
use crate::icons;
use crate::presets::{self, Preset};
use brick_core::{error, files, info};
use brick_gen::{Biome, DEFAULT_BIOMES, parse_biomes};
use brick_particles::Effect;
use brick_trees::{DEFAULT_TREES, Kind, parse_trees};
use brick_world::{DEFAULT_MATERIALS, Material, parse_materials};
use std::fs;
use std::io::{self, ErrorKind};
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
    /// The state of the file in which reading it failed, so that this is said only once.
    failed: Option<Result<SystemTime, ErrorKind>>,
}

impl File {
    fn new(name: &str, included: &'static str) -> Self {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets");
        Self {
            path: assets.join(name),
            included,
            seen: None,
            failed: None,
        }
    }

    /// Reads the file if it changed.
    fn poll<T>(&mut self, parse: impl Fn(&str) -> Result<T, String>) -> Option<T> {
        let modified = fs::metadata(&self.path).and_then(|m| m.modified());
        let state = modified.as_ref().copied().map_err(io::Error::kind);
        if state.is_ok() && self.seen == state.ok() {
            return None;
        }
        let name = self.path.file_name().unwrap_or_default().to_string_lossy();
        // Editors may replace a file in two steps. Try again at the next poll.
        let text = match modified.and_then(|_| fs::read_to_string(&self.path)) {
            Ok(text) => text,
            Err(e) => {
                if e.kind() != ErrorKind::NotFound && self.failed != Some(state) {
                    error!("{name} was not read: {e}");
                    self.failed = Some(state);
                }
                return None;
            }
        };
        self.seen = state.ok();
        self.failed = None;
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

/// All effects that came with the game, and those that were made since then.
fn load_effects() -> Vec<(File, Effect)> {
    let mut effects: Vec<_> = effects::FILES
        .iter()
        .map(|(name, text)| {
            let mut file = File::new(&effect_path(name), text);
            let effect = file.load(|text| Effect::parse(name, text));
            (file, effect)
        })
        .collect();
    let folder = File::new(&effect_path("any"), "");
    let folder = folder
        .path
        .parent()
        .and_then(|path| fs::read_dir(path).ok());
    let mut names: Vec<_> = folder
        .into_iter()
        .flatten()
        .filter_map(|entry| {
            let path = entry.ok()?.path();
            let is_effect = path.extension().is_some_and(|end| end == "cfg");
            is_effect.then(|| Some(path.file_stem()?.to_str()?.to_string()))?
        })
        .filter(|name| !effects::FILES.iter().any(|(known, _)| known == name))
        .collect();
    names.sort();
    for name in names {
        let mut file = File::new(&effect_path(&name), "");
        if let Some(effect) = file.poll(|text| Effect::parse(&name, text)) {
            effects.push((file, effect));
        }
    }
    effects
}

fn effect_path(name: &str) -> String {
    format!("particles/{name}.cfg")
}

fn write_effect(path: &Path, effect: &Effect) -> Result<(), String> {
    // If it cannot be read, whatever is in there must not be lost.
    let old = files::read_text(path)?.unwrap_or_default();
    files::write(path, format!("{}{}", head(&old), effect.write()))
}

/// The comments at the start of a file, before anything else.
fn head(text: &str) -> &str {
    let end = text
        .lines()
        .take_while(|line| line.starts_with('#') || line.trim().is_empty())
        .map(|line| line.len() + 1)
        .sum::<usize>();
    text.get(..end).unwrap_or(text)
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

/// The trees to read `biomes.cfg` against from now on, and what grows at the start. Those differ
/// if `biomes.cfg` has a mistake, as the included biomes only know the included trees.
fn load_nature(trees: &mut File, biomes: &mut File) -> (Vec<Kind>, Nature) {
    let kinds = trees.load(parse_trees);
    let nature = match biomes.poll(|text| read_biomes(text, &kinds)) {
        Some(biomes) => (biomes, kinds.clone()),
        None => brick_gen::included(),
    };
    (kinds, nature)
}

impl Assets {
    /// Reads all files. Those that are missing or have mistakes are replaced by the included ones.
    pub fn load() -> (Self, Vec<Material>, Nature) {
        let mut assets = Self {
            materials: File::new("materials.cfg", DEFAULT_MATERIALS),
            biomes: File::new("biomes.cfg", DEFAULT_BIOMES),
            trees: File::new("trees.cfg", DEFAULT_TREES),
            kinds: Vec::new(),
            presets: File::new("presets.cfg", presets::INCLUDED),
            effects: load_effects(),
            next_poll: Instant::now(),
        };
        let materials = assets.materials.load(parse_materials);
        let (kinds, nature) = load_nature(&mut assets.trees, &mut assets.biomes);
        assets.kinds = kinds;
        (assets, materials, nature)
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

    /// Writes an effect into its file. Comments at the start of it stay.
    pub fn save_effect(&mut self, effect: &Effect) -> Result<(), String> {
        let known = self.effects.iter().position(|(_, e)| e.name == effect.name);
        let place = known.unwrap_or_else(|| {
            let file = File::new(&effect_path(&effect.name), "");
            self.effects.push((file, effect.clone()));
            self.effects.len() - 1
        });
        let (file, kept) = &mut self.effects[place];
        write_effect(&file.path, effect)?;
        // There is nothing new in it.
        file.seen = fs::metadata(&file.path).and_then(|m| m.modified()).ok();
        *kept = effect.clone();
        info!("saved {}", file.path.display());
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_effects_can_be_read_and_keep_their_comments() {
        let path = std::env::temp_dir().join(format!("brick-effect-{}.cfg", std::process::id()));
        for (name, text) in effects::FILES {
            let mut effect = Effect::parse(name, text).unwrap();
            fs::write(&path, text).unwrap();
            effect.layers[0].numbers.glow = 7.5;
            write_effect(&path, &effect).unwrap();
            let written = fs::read_to_string(&path).unwrap();
            // Numbers are rounded, so that only the second time nothing changes.
            let read = Effect::parse(name, &written).unwrap();
            assert_eq!(read.layers.len(), effect.layers.len());
            assert_eq!(format!("{}{}", head(text), read.write()), written, "{name}");
            assert!(written.starts_with(head(text)), "{name}");
        }
        fs::remove_file(&path).unwrap();
        // One that is new, and one that cannot be written.
        let effect = Effect::parse("a", "[a]\ncolor = snow").unwrap();
        write_effect(&path, &effect).unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "[a]\ncolor = snow\n");
        fs::remove_file(&path).unwrap();
        assert!(write_effect(&path.join("nowhere"), &effect).is_err());
    }

    #[test]
    fn a_file_that_cannot_be_read_is_reported_and_tried_again() {
        let path = std::env::temp_dir().join(format!("brick-latin-{}.cfg", std::process::id()));
        let mut file = File::new("any.cfg", "");
        file.path = path.clone();
        let read = |text: &str| Ok(text.to_string());
        // A missing one is no mistake.
        assert_eq!((file.poll(read), file.failed), (None, None));
        fs::write(&path, b"# f\xFCr\n").unwrap();
        assert_eq!(file.poll(read), None);
        let failed = file.failed;
        assert!(failed.is_some_and(|state| state.is_ok()));
        assert_eq!(
            (file.poll(read), file.failed, file.seen),
            (None, failed, None)
        );
        fs::write(&path, "# für\n").unwrap();
        assert_eq!(file.poll(read), Some("# für\n".into()));
        assert_eq!((file.poll(read), file.failed), (None, None));
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn a_mistake_in_the_biomes_keeps_the_own_trees() {
        let temp = |name: &str, text: &str| {
            let path = std::env::temp_dir().join(format!("brick-{name}-{}", std::process::id()));
            fs::write(&path, text).unwrap();
            let mut file = File::new(name, "");
            file.path = path;
            file
        };
        // The included trees and one more.
        let own = format!("{DEFAULT_TREES}\n[eigener]\nlike = oak\n");
        let own_count = parse_trees(&own).unwrap().len();
        let mut trees = temp("trees.cfg", &own);
        let mut biomes = temp("biomes.cfg", "nonsense");
        trees.included = DEFAULT_TREES;
        biomes.included = DEFAULT_BIOMES;
        let (kinds, (_, grown)) = load_nature(&mut trees, &mut biomes);
        assert_eq!(kinds.len(), own_count);
        assert_eq!(grown.len(), own_count - 1);
        fs::remove_file(&trees.path).unwrap();
        fs::remove_file(&biomes.path).unwrap();
    }

    #[test]
    fn comments_at_the_start_of_a_file_are_found() {
        assert_eq!(head("# a\n# b\n\n[c]\n# d\n"), "# a\n# b\n\n");
        assert_eq!(head("[c]\n"), "");
        assert_eq!(head("# only"), "# only");
        assert_eq!(head(""), "");
    }
}
