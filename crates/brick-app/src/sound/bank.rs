//! All sounds of the game, by name.

use brick_audio::Clip;
use brick_audio::tools::{close_loop, finish};
use brick_core::error;
use brick_world::{Voxel, main_material, materials::*};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::{ffi::OsStr, fs, thread};

/// How a sound is played.
pub struct Recipe {
    /// Name of its files, and in `biomes.cfg`.
    pub name: &'static str,
    /// Name in the debug menu.
    pub label: &'static str,
    /// How loud its loudest moment is.
    level: f32,
    pub looped: bool,
}

macro_rules! sounds {
    ($($id:ident $name:literal $label:literal $level:literal $looped:ident;)*) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Sound { $($id),* }

        impl Sound {
            pub const ALL: &[Self] = &[$(Self::$id),*];
        }

        const RECIPES: &[Recipe] = &[$(Recipe {
            name: $name,
            label: $label,
            level: $level,
            looped: $looped,
        }),*];
    };
}

/// How long the end of a loop fades into its beginning, in seconds.
const SEAM: f32 = 1.5;

const LOOP: bool = true;
const ONCE: bool = false;

// Loudness is relative: steps are the measure for everything else.
sounds! {
    StepGrass "step-grass" "Gras" 0.10 ONCE;
    StepDirt "step-dirt" "Erde" 0.11 ONCE;
    StepStone "step-stone" "Stein" 0.10 ONCE;
    StepSand "step-sand" "Sand" 0.09 ONCE;
    StepSnow "step-snow" "Schnee" 0.11 ONCE;
    StepIce "step-ice" "Eis" 0.09 ONCE;
    StepWood "step-wood" "Holz" 0.11 ONCE;
    StepLeaves "step-leaves" "Laub" 0.09 ONCE;
    StepMushroom "step-mushroom" "Pilz" 0.11 ONCE;
    StepCrystal "step-crystal" "Kristall" 0.08 ONCE;
    Wade "wade" "Waten" 0.08 ONCE;
    Rustle "rustle" "Rascheln" 0.05 ONCE;
    Jump "jump" "Absprung" 0.05 ONCE;
    Thud "thud" "Aufprall" 0.1 ONCE;
    Splash "splash" "Platschen" 0.13 ONCE;
    Stroke "stroke" "Schwimmzug" 0.07 ONCE;
    Emerge "emerge" "Auftauchen" 0.09 ONCE;
    Bubbles "bubbles" "Blasen" 0.06 ONCE;
    Drip "drip" "Tropfen" 0.07 ONCE;
    Wave "wave" "Welle" 0.09 ONCE;
    Bird "bird" "Vogel" 0.1 ONCE;
    Cuckoo "cuckoo" "Kuckuck" 0.1 ONCE;
    Gull "gull" "Möwe" 0.1 ONCE;
    Cicada "cicada" "Zikade" 0.05 ONCE;
    Owl "owl" "Eule" 0.11 ONCE;
    Cricket "cricket" "Grille" 0.05 ONCE;
    Frog "frog" "Frosch" 0.08 ONCE;
    Creak "creak" "Knarren" 0.09 ONCE;
    Sparkle "sparkle" "Glitzern" 0.06 ONCE;
    Blub "blub" "Blubbern" 0.1 ONCE;
    Surf "surf" "Brandung" 0.08 LOOP;
    Stream "stream" "Bach" 0.055 LOOP;
    Lapping "lapping" "Seeufer" 0.04 LOOP;
    Wind "wind" "Wind" 0.08 LOOP;
    Howl "howl" "Heulen" 0.09 LOOP;
    Leaves "leaves" "Blätter" 0.08 LOOP;
    Needles "needles" "Nadeln" 0.08 LOOP;
    Sand "sand" "Flugsand" 0.07 LOOP;
    Rush "rush" "Fahrtwind" 0.11 LOOP;
    Lava "lava" "Lava" 0.08 LOOP;
    UnderWater "under-water" "Unter Wasser" 0.06 LOOP;
    Press "press" "Klick" 0.08 ONCE;
    SwitchOn "switch-on" "Schalter an" 0.07 ONCE;
    SwitchOff "switch-off" "Schalter aus" 0.07 ONCE;
    Tick "tick" "Regler" 0.04 ONCE;
}

impl Sound {
    pub fn recipe(self) -> &'static Recipe {
        &RECIPES[self as usize]
    }

    /// All versions as samples, from its files.
    fn prepare(self, files: &[PathBuf]) -> Vec<Vec<f32>> {
        let recipe = self.recipe();
        let own = files.iter().filter(|path| belongs(path, recipe.name));
        let read = |path: &PathBuf| {
            let sound = brick_audio::read(path);
            let sound = sound.map_err(|e| error!("{}: {e}", path.display()));
            let sound = sound.ok().filter(|sound| !sound.is_empty())?;
            let sound = if recipe.looped {
                close_loop(sound, SEAM)
            } else {
                sound
            };
            Some(finish(sound, recipe.level, recipe.looped))
        };
        let versions: Vec<_> = own.filter_map(read).collect();
        if versions.is_empty() {
            error!("there is no file for the sound `{}`", recipe.name);
        }
        versions
    }
}

/// Whether a file is called `name` or `name-2`, `name-3` and so on, with any extension.
fn belongs(path: &Path, name: &str) -> bool {
    let stem = path.file_stem().and_then(OsStr::to_str).unwrap_or("");
    stem.strip_prefix(name).is_some_and(|rest| {
        let number = rest.strip_prefix('-').map(str::parse::<u32>);
        rest.is_empty() || matches!(number, Some(Ok(_)))
    })
}

/// Where the sounds are: in the app, if the game runs from one, and else in the repository.
fn folder() -> PathBuf {
    let exe = std::env::current_exe().ok();
    let bundled = exe.and_then(|exe| Some(exe.parent()?.parent()?.join("Resources/sounds")));
    bundled
        .filter(|folder| folder.is_dir())
        .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets/sounds"))
}

/// Everything in `assets/sounds`, in order.
pub fn files() -> Vec<PathBuf> {
    let directory = folder();
    let entries = match fs::read_dir(&directory) {
        Ok(entries) => entries,
        Err(e) => {
            error!("{}: {e}", directory.display());
            return Vec::new();
        }
    };
    let paths = entries.flatten().map(|entry| entry.path());
    let is_sound = |path: &PathBuf| path.extension().is_some_and(|e| e != "md");
    let mut files: Vec<_> = paths.filter(is_sound).collect();
    files.sort();
    files
}

/// Every sound, ready to play.
pub struct Bank(Vec<Vec<Clip>>);

impl Bank {
    /// Reads all sounds, on a few threads. They stay in memory until the program ends, so this must
    /// only happen once.
    pub fn new(files: &[PathBuf]) -> Self {
        let sounds = prepare_all(files);
        let clip = |looped| {
            move |samples: Vec<f32>| Clip {
                samples: samples.leak(),
                looped,
            }
        };
        let clips = sounds.into_iter().zip(RECIPES);
        let clips =
            clips.map(|(versions, recipe)| versions.into_iter().map(clip(recipe.looped)).collect());
        Self(clips.collect())
    }

    pub fn versions(&self, sound: Sound) -> &[Clip] {
        &self.0[sound as usize]
    }
}

fn prepare_all(files: &[PathBuf]) -> Vec<Vec<Vec<f32>>> {
    // The world is being built at the same time, so leave most of the machine to that.
    const THREADS: usize = 3;
    let next = AtomicUsize::new(0);
    let work = || {
        let sounds = std::iter::from_fn(|| {
            let sound = *Sound::ALL.get(next.fetch_add(1, Ordering::Relaxed))?;
            Some((sound as usize, sound.prepare(files)))
        });
        sounds.collect::<Vec<_>>()
    };
    let mut all: Vec<_> = thread::scope(|scope| {
        let workers: Vec<_> = (0..THREADS).map(|_| scope.spawn(work)).collect();
        let finished = workers
            .into_iter()
            .map(|w| w.join().expect("a sound failed"));
        finished.flatten().collect()
    });
    all.sort_by_key(|(index, _)| *index);
    all.into_iter().map(|(_, versions)| versions).collect()
}

/// What a step on a material sounds like. `None` for what nobody can stand on.
pub fn step_on(voxel: Voxel) -> Option<Sound> {
    Some(match main_material(voxel) {
        GRASS | FOREST_GRASS | DRY_GRASS | COLD_GRASS | AUTUMN_GRASS | MAGIC_GRASS | TEAL_GRASS
        | RED_GRASS => Sound::StepGrass,
        MYCELIUM | DIRT => Sound::StepDirt,
        STONE | RED_STONE | LAVA | BASALT | MOLTEN => Sound::StepStone,
        SNOW => Sound::StepSnow,
        ICE | GLACIER => Sound::StepIce,
        SAND | RED_SAND | ASH | RUST | SALT | SULFUR | CORAL_SAND | MOON_DUST => Sound::StepSand,
        CRYSTAL | ROSE_CRYSTAL | GREEN_CRYSTAL => Sound::StepCrystal,
        WOOD | BIRCH_WOOD | DARK_WOOD | MAGIC_WOOD | DEAD_WOOD | PINE_WOOD | CHERRY_WOOD
        | PALM_WOOD | CHARRED_WOOD | PALE_WOOD | CORAL_RED | CORAL_YELLOW | CORAL_VIOLET
        | CACTUS | CACTUS_LIGHT => Sound::StepWood,
        MUSHROOM_STEM | MUSHROOM_GILLS | MUSHROOM_RED | MUSHROOM_PURPLE | MUSHROOM_GLOW
        | BROWN_MUSHROOM => Sound::StepMushroom,
        LEAVES | LEAVES_LIGHT | BIRCH_LEAVES | BIRCH_LIGHT | PINE_LEAVES | PINE_LIGHT
        | WILLOW_LEAVES | WILLOW_LIGHT | JUNGLE_LEAVES | JUNGLE_LIGHT | PALM_LEAVES
        | AUTUMN_RED | AUTUMN_ORANGE | AUTUMN_YELLOW | BLOSSOM | BLOSSOM_LIGHT | SAVANNA_LEAVES
        | SAVANNA_LIGHT | MAGIC_LEAVES | MAGIC_LIGHT | MAGIC_GLOW | LILY_PAD | WHITE_LEAVES
        | WHITE_LIGHT | FLAME_LEAVES | FLAME_LIGHT | NIGHT_LEAVES | NIGHT_GLOW | FERN_LEAVES
        | FERN_LIGHT => Sound::StepLeaves,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use brick_audio::tools::loudest;

    #[test]
    fn every_sound_is_audible_and_clean() {
        let start = std::time::Instant::now();
        let sounds = prepare_all(&files());
        let rate = brick_audio::SAMPLE_RATE as usize;
        let seconds: usize = sounds.iter().flatten().map(|s| s.len() / rate).sum();
        println!("{seconds} s of sound read in {:?}", start.elapsed());
        for (recipe, versions) in RECIPES.iter().zip(&sounds) {
            assert!(!versions.is_empty(), "{} has no file", recipe.name);
            for sound in versions {
                assert!(sound.iter().all(|x| x.abs() <= 1.0), "{}", recipe.name);
                let level = loudest(sound);
                // Clicks may be too sharp to get as loud as asked for.
                assert!(level > recipe.level * 0.5, "{}: {level}", recipe.name);
                assert!(level < recipe.level * 1.1, "{}: {level}", recipe.name);
                let usual = sound.windows(2).map(|w| (w[1] - w[0]).abs());
                let usual = usual.fold(0.0, f32::max);
                let seam = (sound[0] - sound[sound.len() - 1]).abs();
                assert!(seam <= usual, "{} has a seam", recipe.name);
            }
            if let [a, b, ..] = &versions[..] {
                assert!(a != b, "{} twice", recipe.name);
            }
        }
    }

    #[test]
    fn names_are_unique() {
        let mut names: Vec<&str> = RECIPES.iter().map(|recipe| recipe.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), Sound::ALL.len());
    }

    #[test]
    fn everything_one_can_stand_on_has_a_step() {
        // Parts of plants, which nobody can stand on.
        let soft = [
            "AIR",
            "WATER",
            "FLOWER",
            "FLOWER_RED",
            "FLOWER_BLUE",
            "FLOWER_GLOW",
            "PETAL_WHITE",
            "PETAL_PINK",
            "PETAL_PURPLE",
            "STEM",
            "SEEDS",
            "REED",
        ];
        for (voxel, name) in NAMES.iter().enumerate() {
            let has_step = step_on(voxel as Voxel).is_some();
            assert_eq!(has_step, !soft.contains(name), "{name}");
        }
    }
}
