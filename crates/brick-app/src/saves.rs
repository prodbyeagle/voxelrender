//! Everything that is kept between games: the settings, and a folder for each world.
//!
//! The land grows from its seed, so a world only keeps what it is made from, and what the player did
//! there. See "Saving worlds" in `PLAN.md`.

use crate::args::Args;
use crate::waypoints;
use brick_core::config::SETTINGS;
use brick_core::{Config, error, files, warn};
use brick_gen::WorldSettings;
use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Of the game. Another one may make other land from the same seed.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The settings that make the land. They belong to a world, and not to the player.
const LAND: &[&str] = &[
    "seed",
    "voxel_size",
    "trees",
    "plants",
    "landmarks",
    "biome_size",
    "land_size",
    "continent_size",
    "ocean",
    "land_height",
    "warp",
    "mountain_height",
    "mountain_share",
    "mountain_size",
    "ridges",
    "erosion",
    "peaks",
    "terraces",
    "hill_height",
    "hill_size",
    "plains",
    "cliffs",
    "mesas",
    "valleys",
    "bumps",
    "rivers",
    "river_width",
    "river_depth",
    "meanders",
    "lakes",
    "beaches",
    "sea_depth",
    "rock_slope",
    "snow_line",
    "dunes",
    "rock_towers",
    "gorges",
    "round_hills",
    "rock_columns",
    "weirdness",
    "caves",
    "cave_size",
    "crystals",
    "water_world",
];

/// Whether a setting is the player's, and the same in every world. The testing ground is neither
/// theirs nor a world, so nobody keeps it.
fn is_personal(key: &str) -> bool {
    !LAND.contains(&key) && !["time", "stage"].contains(&key)
}

/// Gives `to` the land of `from`.
pub fn copy_land(from: &Config, to: &mut Config) {
    for setting in SETTINGS.iter().filter(|s| LAND.contains(&s.key)) {
        *(setting.get_mut)(to) = setting.get(from);
    }
}

pub fn home() -> Result<PathBuf, String> {
    let home = std::env::var_os("HOME").filter(|home| !home.is_empty());
    Ok(home.ok_or("HOME is not set")?.into())
}

/// The folder with everything in it.
pub struct Saves {
    root: PathBuf,
}

impl Saves {
    /// The player's own folder, but only if the game is started without options. Options are for
    /// measuring and trying things out, which must not touch any world that somebody plays in.
    pub fn for_args(args: &Args) -> Result<Option<Self>, String> {
        if let Some(folder) = &args.saves {
            return Self::open(folder.clone()).map(Some);
        }
        if args.has_options {
            return Ok(None);
        }
        let root = home()?.join("Library/Application Support/Brickstorm");
        import(Path::new("."), &root).map_err(|e| {
            format!("the files of the last version were not taken over, and are unchanged: {e}")
        })?;
        Self::open(root).map(Some)
    }

    fn open(root: PathBuf) -> Result<Self, String> {
        let worlds = root.join("worlds");
        fs::create_dir_all(&worlds).map_err(|e| format!("{}: {e}", worlds.display()))?;
        Ok(Self { root })
    }

    fn settings_path(&self) -> PathBuf {
        self.root.join("settings.cfg")
    }

    pub fn presets_path(&self) -> PathBuf {
        self.root.join("presets.cfg")
    }

    pub fn settings(&self) -> Result<Config, String> {
        Config::load(&self.settings_path())
    }

    pub fn save_settings(&self, config: &Config) -> Result<(), String> {
        let text = config.to_text(is_personal);
        let text = format!("# Written by the in-game menu. Every key is optional.\n{text}");
        files::write(&self.settings_path(), text)
    }

    /// All worlds, the one that was played last first. Those that cannot be read are left alone.
    pub fn worlds(&self) -> Result<Vec<World>, String> {
        let folder = self.root.join("worlds");
        let fail = |e| format!("{}: {e}", folder.display());
        let mut worlds = Vec::new();
        for entry in fs::read_dir(&folder).map_err(fail)? {
            let path = entry.map_err(fail)?.path();
            if !path.is_dir() {
                continue;
            }
            match World::read(path) {
                Ok(world) => worlds.push(world),
                Err(e) => error!("a world was left out: {e}"),
            }
        }
        worlds.sort_by_cached_key(|world| (Reverse(world.last_played()), world.folder.clone()));
        Ok(worlds)
    }

    /// The world that was played last, or a new one.
    pub fn last_world(&self) -> Result<World, String> {
        match self.worlds()?.into_iter().next() {
            Some(world) => Ok(world),
            None => self.create(&Config::default()),
        }
    }

    /// Makes a world from the land of `config`.
    pub fn create(&self, config: &Config) -> Result<World, String> {
        let mut land = Config::default();
        copy_land(config, &mut land);
        let name = format!("Welt {}", land.seed);
        let world = World {
            folder: self.new_folder(&name)?,
            name,
            version: VERSION.into(),
            land,
            keeps_player: true,
        };
        files::write(&world.folder.join("world.cfg"), world.to_text())?;
        Ok(world)
    }

    /// Makes a folder that is called about the same as the world, but like no other.
    fn new_folder(&self, name: &str) -> Result<PathBuf, String> {
        let plain = folder_name(name);
        let mut number = 1;
        loop {
            let path = self.root.join("worlds").join(match number {
                1 => plain.clone(),
                _ => format!("{plain}-{number}"),
            });
            match fs::create_dir(&path) {
                Ok(()) => return Ok(path),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => number += 1,
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
        }
    }
}

/// Lowercase letters, digits and hyphens, which every disk and shell can handle.
fn folder_name(name: &str) -> String {
    let letters = name.split(|c: char| !c.is_ascii_alphanumeric());
    let words: Vec<_> = letters.filter(|word| !word.is_empty()).collect();
    if words.is_empty() {
        return "world".into();
    }
    words.join("-").to_lowercase()
}

/// A world that is kept in a folder of its own.
#[derive(Debug)]
pub struct World {
    pub name: String,
    /// Of the game that made it.
    pub version: String,
    /// Only its [`LAND`] counts.
    land: Config,
    folder: PathBuf,
    /// Whether the place of the player may be written. Not over a file that could not be read.
    keeps_player: bool,
}

/// Where the player was, and when.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stay {
    /// `None` in a world that is new.
    pub place: Option<Place>,
    /// In hours.
    pub time: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Of the eyes, in meters.
    pub at: [f64; 3],
    /// In radians.
    pub yaw: f32,
    pub pitch: f32,
}

impl Default for Stay {
    fn default() -> Self {
        Self {
            place: None,
            time: Config::default().time,
        }
    }
}

impl World {
    fn read(folder: PathBuf) -> Result<Self, String> {
        let path = folder.join("world.cfg");
        let fail = |e: &str| format!("{}: {e}", path.display());
        let text = files::read_text(&path)?.ok_or_else(|| fail("there is no such file"))?;
        let (mut name, mut version, mut has_seed) = (None, None, false);
        let mut land = String::new();
        for line in text.lines() {
            let (key, value) = line.split_once('=').unwrap_or((line, ""));
            match key.trim() {
                "name" => name = Some(value.trim().to_string()),
                "version" => version = Some(value.trim().to_string()),
                key => {
                    has_seed |= key == "seed";
                    land.push_str(line);
                }
            }
            // Lines keep their number for messages.
            land.push('\n');
        }
        // Without one, this would silently be another world.
        if !has_seed {
            return Err(fail("there is no `seed`"));
        }
        Ok(Self {
            name: name.ok_or_else(|| fail("there is no `name`"))?,
            version: version.ok_or_else(|| fail("there is no `version`"))?,
            land: Config::parse(&land).map_err(|e| fail(&e))?,
            folder,
            keeps_player: true,
        })
    }

    fn to_text(&self) -> String {
        format!(
            "# A world of Brickstorm. The name can be changed. Everything below the version makes \
             the land.\nname = {}\nversion = {}\n{}",
            self.name,
            self.version,
            self.land.to_text(|key| LAND.contains(&key))
        )
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// Gives the settings the land of this world.
    pub fn apply(&self, config: &mut Config) {
        copy_land(&self.land, config);
        config.stage = 0.0;
    }

    /// Whether this is the land of this world.
    pub fn has_land(&self, settings: &WorldSettings) -> bool {
        WorldSettings::from(&self.land) == *settings
    }

    fn player_path(&self) -> PathBuf {
        self.folder.join("player.cfg")
    }

    fn last_played(&self) -> Option<SystemTime> {
        let changed = |path: PathBuf| fs::metadata(path).and_then(|m| m.modified()).ok();
        changed(self.player_path()).max(changed(self.folder.join("world.cfg")))
    }

    /// Where the player was the last time.
    pub fn load_stay(&mut self) -> Stay {
        let path = self.player_path();
        let stay = files::read_text(&path).and_then(|text| match text {
            Some(text) => parse_stay(&text).map_err(|e| format!("{}: {e}", path.display())),
            None => Ok(Stay::default()),
        });
        self.keeps_player = stay.is_ok();
        stay.unwrap_or_else(|e| {
            error!("the player starts anew, and their place will not be saved: {e}");
            Stay::default()
        })
    }

    pub fn save_stay(&self, stay: &Stay) {
        if !self.keeps_player {
            return;
        }
        if let Err(e) = files::write(&self.player_path(), stay_text(stay)) {
            error!("the place of the player was not saved: {e}");
        }
    }

    pub fn delete(self) -> Result<(), String> {
        let folder = &self.folder;
        fs::remove_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))
    }
}

fn stay_text(stay: &Stay) -> String {
    let mut text = String::from("# Meters, degrees and hours.\n");
    if let Some(Place { at, yaw, pitch }) = stay.place {
        let [x, y, z] = at;
        let [yaw, pitch] = [yaw, pitch].map(f32::to_degrees);
        let _ = write!(
            text,
            "x = {x}\ny = {y}\nz = {z}\nyaw = {yaw}\npitch = {pitch}\n"
        );
    }
    let _ = writeln!(text, "time = {}", stay.time);
    text
}

/// Reads what [`stay_text`] writes.
fn parse_stay(text: &str) -> Result<Stay, String> {
    const KEYS: [&str; 6] = ["x", "y", "z", "yaw", "pitch", "time"];
    let mut found = [None; KEYS.len()];
    for (index, line) in text.lines().enumerate() {
        let fail = |message: &str| format!("line {}: {message}", index + 1);
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| fail("expected `key = value`"))?;
        let Some(i) = KEYS.iter().position(|known| *known == key.trim()) else {
            warn!("player.cfg, line {}: skipped unknown key", index + 1);
            continue;
        };
        let number = value.trim().parse().ok().filter(|n: &f64| n.is_finite());
        found[i] = Some(number.ok_or_else(|| fail("expected a number"))?);
    }
    let place = match found {
        [Some(x), Some(y), Some(z), Some(yaw), Some(pitch), _] => Some(Place {
            at: [x, y, z],
            yaw: yaw.to_radians() as f32,
            pitch: pitch.to_radians() as f32,
        }),
        [None, None, None, None, None, _] => None,
        _ => return Err("a part of the place is missing".into()),
    };
    let time = found[5].map_or(Stay::default().time, |time| time.rem_euclid(24.0) as f32);
    Ok(Stay { place, time })
}

/// Copies the files that the game kept in the folder it was started from, until 2026-12-27. Only if
/// `root` is not there yet. Either all of them arrive, or none, and the old ones always stay.
fn import(old: &Path, root: &Path) -> Result<(), String> {
    let fail = |path: &Path, e| format!("{}: {e}", path.display());
    if root.try_exists().map_err(|e| fail(root, e))? {
        return Ok(());
    }
    let new = files::with_ending(root, ".new");
    // Left over if the game was stopped in the middle of this.
    match fs::remove_dir_all(&new) {
        Err(e) if e.kind() != ErrorKind::NotFound => return Err(fail(&new, e)),
        _ => {}
    }
    copy_old(old, &Saves::open(new.clone())?)?;
    fs::rename(&new, root).map_err(|e| fail(root, e))
}

fn copy_old(old: &Path, saves: &Saves) -> Result<(), String> {
    let settings = old.join("brickstorm.cfg");
    let mut config = Config::load(&settings)?;
    if let Some(presets) = files::read(&old.join("presets.cfg"))? {
        files::write(&saves.presets_path(), presets)?;
    }
    // By seed, as the files were: what is known of the waypoints and of the map.
    let mut worlds: BTreeMap<u32, (Option<String>, Option<PathBuf>)> = BTreeMap::new();
    let path = old.join("waypoints.cfg");
    if let Some(text) = files::read_text(&path)? {
        let found = waypoints::split_worlds(&text);
        for (seed, points) in found.map_err(|e| format!("{}: {e}", path.display()))? {
            worlds.entry(seed).or_default().0 = Some(points);
        }
    }
    let fail = |e| format!("{}: {e}", old.display());
    for entry in fs::read_dir(old).map_err(fail)? {
        let entry = entry.map_err(fail)?;
        let name = entry.file_name();
        let seed = name
            .to_str()
            .and_then(|name| name.strip_prefix("explored-")?.strip_suffix(".map"))
            .and_then(|seed| seed.parse().ok());
        if let Some(seed) = seed {
            worlds.entry(seed).or_default().1 = Some(entry.path());
        }
    }
    let last = config.seed as u32;
    if settings.exists() {
        saves.save_settings(&config)?;
        worlds.entry(last).or_default();
    }
    // The one that was played last comes last, so that the game goes on there.
    let mut worlds: Vec<_> = worlds.into_iter().collect();
    worlds.sort_by_key(|(seed, _)| *seed == last);
    let highest = SETTINGS.iter().find(|s| s.key == "seed").map(|s| s.max);
    for (seed, (points, explored)) in worlds {
        if highest.is_some_and(|highest| seed as f32 > highest) {
            warn!("world {seed} was not taken over: seeds are no longer that high");
            continue;
        }
        config.seed = seed as f32;
        let world = saves.create(&config)?;
        if let Some(points) = points {
            files::write(&waypoints::path_in(&world.folder), points)?;
        }
        if let Some(path) = explored {
            let result = fs::copy(&path, world.folder.join("explored.map"));
            result.map_err(|e| format!("{}: {e}", path.display()))?;
        }
        world.save_stay(&Stay {
            place: None,
            time: config.time,
        });
    }
    Ok(())
}

#[cfg(test)]
#[path = "saves.tests.rs"]
mod tests;
