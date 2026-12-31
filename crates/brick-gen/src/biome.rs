//! Biomes, as described in `assets/biomes.cfg`.

use crate::landmarks::LandmarkKind;
use brick_core::config::{Entry, entries};
use brick_core::{Mood, mood::parse_color};
use brick_trees::Kind;
use brick_world::{Voxel, find_material, materials};

/// The biomes that come with the game.
pub const DEFAULT_BIOMES: &str = include_str!("../../../assets/biomes.cfg");

/// How far trees may reach from their foot, in meters: ordinary ones, shrubs and giants. The generator
/// looks no further for them.
pub const MOST_REACH: f32 = 4.7;
pub const MOST_SHRUB_REACH: f32 = 1.9;
pub const MOST_GIANT_REACH: f32 = 8.0;

/// Of deep water far from land, as at home. Linear.
const SEA_COLOR: [f32; 3] = [0.008, 0.075, 0.165];

/// How much moisture counts against temperature when choosing a biome. Temperature comes first:
/// it cuts the land into zones, and moisture only splits each zone. With equal weights, the
/// moisture patches cut the zones into many small pieces.
pub const MOISTURE_WEIGHT: f32 = 0.3;

/// Temperature, moisture and magic of a place. The first two go from -1 to 1, magic from 0 to 1.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Climate {
    pub temperature: f32,
    pub moisture: f32,
    pub magic: f32,
    /// How weird the land is, from -1 to 1. Usual biomes are found up to 0.25, wherever that is, and weird
    /// ones above it, see [`Climate::weird_step`].
    pub weirdness: f32,
}

/// Weird biomes come in so many steps: around 0.5, 0.75 and 1.
pub const WEIRD_STEPS: usize = 3;

impl Climate {
    /// How badly a place suits a biome that wants this climate.
    pub fn distance(&self, place: &Self) -> f32 {
        let temperature = self.temperature - place.temperature;
        let moisture = (self.moisture - place.moisture) * MOISTURE_WEIGHT;
        // Magic is only for the usual lands.
        let there = if self.weird_step() == 0 {
            place.magic
        } else {
            0.0
        };
        let magic = (self.magic - there) * 1.6;
        let weirdness = (self.weirdness.max(0.0) - place.weirdness.max(0.0)) * 4.8;
        temperature * temperature + moisture * moisture + magic * magic + weirdness * weirdness
    }

    /// 0 for usual land, and up to [`WEIRD_STEPS`] for the weirdest.
    pub fn weird_step(&self) -> usize {
        ((self.weirdness * 4.0 - 1.0).round().max(0.0) as usize).min(WEIRD_STEPS)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Biome {
    pub name: String,
    /// What stands for it in menus, by name. The game knows the names.
    pub icon: Option<String>,
    pub climate: Climate,
    pub ground: Voxel,
    pub soil: Voxel,
    pub rock: Voxel,
    /// Rock lies in layers of these. All the same where biomes have none.
    pub layers: [Voxel; 4],
    pub shore: Voxel,
    pub hills: f32,
    pub dunes: f32,
    /// Share of the steps that mountains are cut into, from 0 to 1.
    pub terraces: f32,
    /// How high cliffs are, 1 for normal, and how common mesas are, from 0 to 1.
    pub cliffs: f32,
    pub mesas: f32,
    /// Land that only weird biomes have, 1 for normal: pillars of rock, gorges, round hills, and
    /// ground made of columns.
    pub towers: f32,
    pub canyons: f32,
    pub domes: f32,
    pub columns: f32,
    /// Each with the share of possible places that have it.
    pub landmarks: Vec<(LandmarkKind, f32)>,
    /// Share of possible places that have a tree.
    pub trees: f32,
    /// Which trees these are, by their number in the list of kinds, each with its share.
    pub kinds: Vec<(usize, f32)>,
    /// Bushes and young trees, each with the share of the smaller places between trees that have it.
    pub shrubs: Vec<(usize, f32)>,
    /// What giant trees are, and fallen ones.
    pub giant: usize,
    /// Plants by their number in `brick-plants`, each with the share of places that have it.
    pub flora: Vec<(usize, f32)>,
    /// Color of deep water, and how far one can see in it, in meters.
    pub water: [f32; 3],
    /// The same far out at sea.
    pub sea: [f32; 3],
    pub clarity: f32,
    /// How brightly foam on it glows, from 0 to 1. Up to 2, all of it glows, as lava does.
    pub water_glow: f32,
    /// What can be heard now and then, by name, and how many times per minute. The game knows the
    /// names.
    pub sounds: Vec<(String, f32)>,
    /// What is in the air, by name, and how much of it. The game knows the names.
    pub particles: Vec<(String, f32)>,
    pub mood: Mood,
}

impl Biome {
    fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            icon: None,
            climate: Climate::default(),
            ground: materials::GRASS,
            soil: materials::DIRT,
            rock: materials::STONE,
            layers: [materials::STONE; 4],
            shore: materials::SAND,
            hills: 1.0,
            dunes: 0.0,
            terraces: 0.0,
            cliffs: 1.0,
            mesas: 0.0,
            towers: 0.0,
            canyons: 0.0,
            domes: 0.0,
            columns: 0.0,
            landmarks: Vec::new(),
            trees: 0.3,
            kinds: vec![(0, 1.0)],
            shrubs: Vec::new(),
            giant: 0,
            flora: Vec::new(),
            water: [0.03, 0.14, 0.22],
            sea: SEA_COLOR,
            clarity: 1.5,
            water_glow: 0.0,
            sounds: Vec::new(),
            particles: Vec::new(),
            mood: Mood::default(),
        }
    }

    fn set(&mut self, key: &str, value: &str, trees: &[Kind]) -> Result<(), String> {
        let number = |min: f32, max: f32| {
            let number = value.parse().ok().filter(|n| (min..=max).contains(n));
            number.ok_or_else(|| format!("`{key}` must be a number from {min} to {max}"))
        };
        let color = || {
            let (color, strength) = value.split_once(' ').unwrap_or((value, "1"));
            let [r, g, b] = parse_color(color)?;
            let strength = strength.trim().parse().ok();
            let strength = strength.filter(|s| (0.0..=1.0).contains(s));
            let strength = strength.ok_or_else(|| format!("`{key}` needs a strength up to 1"))?;
            Ok::<_, String>([r, g, b, strength])
        };
        let list = || value.split(',').map(str::trim);
        match key {
            "icon" => self.icon = Some(value.into()),
            "temperature" => self.climate.temperature = number(-1.0, 1.0)?,
            "moisture" => self.climate.moisture = number(-1.0, 1.0)?,
            "magic" => self.climate.magic = number(0.0, 1.0)?,
            "weirdness" => self.climate.weirdness = number(-1.0, 1.0)?,
            "ground" => self.ground = find_material(value)?,
            "soil" => self.soil = find_material(value)?,
            "rock" => {
                // One material, or several in layers.
                let rocks = list().map(find_material).collect::<Result<Vec<_>, _>>()?;
                if rocks.len() > self.layers.len() {
                    return Err(format!("`rock` has at most {} layers", self.layers.len()));
                }
                self.rock = rocks[0];
                self.layers = std::array::from_fn(|i| rocks[i % rocks.len()]);
            }
            "shore" => self.shore = find_material(value)?,
            "hills" => self.hills = number(0.0, 5.0)?,
            "dunes" => self.dunes = number(0.0, 5.0)?,
            "terraces" => self.terraces = number(0.0, 1.0)?,
            "cliffs" => self.cliffs = number(0.0, 5.0)?,
            "mesas" => self.mesas = number(0.0, 5.0)?,
            "towers" => self.towers = number(0.0, 2.0)?,
            "canyons" => self.canyons = number(0.0, 2.0)?,
            "domes" => self.domes = number(0.0, 2.0)?,
            "columns" => self.columns = number(0.0, 2.0)?,
            "landmarks" => {
                self.landmarks = list().map(parse_landmark).collect::<Result<_, _>>()?;
            }
            "trees" => self.trees = number(0.0, 1.0)?,
            "kinds" => {
                let tree = |text| parse_tree(text, trees, MOST_REACH);
                self.kinds = list().map(tree).collect::<Result<_, _>>()?;
                if self.kinds.iter().all(|(_, share)| *share == 0.0) {
                    return Err("`kinds` needs a tree with a share".into());
                }
            }
            "shrubs" => {
                let shrub = |text| parse_tree(text, trees, MOST_SHRUB_REACH);
                self.shrubs = list().map(shrub).collect::<Result<_, _>>()?;
            }
            "giant" => self.giant = parse_tree(value, trees, MOST_GIANT_REACH)?.0,
            "flora" => self.flora = list().map(parse_plant).collect::<Result<_, _>>()?,
            "water" => self.water = parse_color(value)?,
            "clarity" => self.clarity = number(0.1, 8.0)?,
            "water_glow" => self.water_glow = number(0.0, 2.0)?,
            "sounds" => self.sounds = list().map(parse_sound).collect::<Result<_, _>>()?,
            "particles" => {
                self.particles = list().map(parse_particles).collect::<Result<_, _>>()?;
            }
            "sky" => self.mood.sky = color()?,
            "horizon" => self.mood.horizon = color()?,
            "light" => self.mood.light = color()?,
            "fog" => self.mood.fog = number(0.0, 10.0)?,
            "haze" => self.mood.haze = number(0.0, 100.0)?,
            "tint" => self.mood.tint = parse_color(value)?,
            "dark" => self.mood.dark = number(0.0, 1.0)?,
            "glow" => self.mood.glow = number(0.0, 8.0)?,
            "vignette" => self.mood.vignette = number(0.0, 1.0)?,
            "saturation" => self.mood.saturation = number(0.0, 5.0)?,
            _ => return Err(format!("unknown key `{key}`")),
        }
        Ok(())
    }
}

/// Reads how common something is.
fn parse_share(name: &str, text: &str) -> Result<f32, String> {
    let share = text.trim().parse().ok();
    let share = share.filter(|share| (0.0..=1.0).contains(share));
    share.ok_or_else(|| format!("`{name}` needs a share from 0 to 1"))
}

/// Reads the name of a plant and how common it is, like `daisy 0.05`.
fn parse_plant(text: &str) -> Result<(usize, f32), String> {
    let (name, share) = text.split_once(' ').unwrap_or((text, ""));
    let plant = brick_plants::find(name).ok_or_else(|| format!("unknown plant `{name}`"))?;
    Ok((plant, parse_share(name, share)?))
}

/// Reads the name of a landmark and how common it is, like `arch 0.05`.
fn parse_landmark(text: &str) -> Result<(LandmarkKind, f32), String> {
    let (name, share) = text.split_once(' ').unwrap_or((text, ""));
    let kind = LandmarkKind::parse(name).ok_or_else(|| format!("unknown landmark `{name}`"))?;
    Ok((kind, parse_share(name, share)?))
}

/// Reads the name of a sound and how often it is heard, like `owl 2`.
fn parse_sound(text: &str) -> Result<(String, f32), String> {
    let (name, rate) = text.split_once(' ').unwrap_or((text, ""));
    let rate = rate.trim().parse().ok();
    let rate = rate.filter(|rate| (0.0..=120.0).contains(rate));
    let rate = rate.ok_or_else(|| format!("`{name}` needs a number per minute, up to 120"))?;
    Ok((name.into(), rate))
}

/// Reads the name of an effect and how much of it there is, like `pollen 0.5`.
fn parse_particles(text: &str) -> Result<(String, f32), String> {
    let (name, amount) = text.split_once(' ').unwrap_or((text, ""));
    let amount = amount.trim().parse().ok();
    let amount = amount.filter(|amount| (0.0..=4.0).contains(amount));
    let amount = amount.ok_or_else(|| format!("`{name}` needs an amount from 0 to 4"))?;
    Ok((name.into(), amount))
}

/// Reads the name of a tree and its share, like `oak 0.5`. Without a share, it is 1. No part of the
/// tree may be further from its foot than `reach`, in meters.
fn parse_tree(text: &str, trees: &[Kind], reach: f32) -> Result<(usize, f32), String> {
    let (name, share) = text.split_once(' ').unwrap_or((text, "1"));
    let tree = brick_trees::find(trees, name)?;
    if trees[tree].reach() > reach {
        return Err(format!("`{name}` is too wide to stand there"));
    }
    Ok((tree, parse_share(name, share)?))
}

/// The biomes and the trees that come with the game.
pub fn included() -> (Vec<Biome>, Vec<Kind>) {
    let trees = brick_trees::parse_trees(brick_trees::DEFAULT_TREES);
    let trees = trees.expect("the included trees are valid");
    let biomes = parse_biomes(DEFAULT_BIOMES, &trees).expect("the included biomes are valid");
    (biomes, trees)
}

/// Reads a list of biomes. Each starts with its name in brackets. `trees` are the kinds of trees that
/// there are.
pub fn parse_biomes(text: &str, trees: &[Kind]) -> Result<Vec<Biome>, String> {
    let mut biomes: Vec<Biome> = Vec::new();
    for (line, entry) in entries(text) {
        let explain = |e: String| format!("line {line}: {e}");
        match entry.map_err(explain)? {
            Entry::Name(name) => biomes.push(Biome::new(name)),
            Entry::Value(key, value) => {
                let biome = biomes.last_mut();
                let biome =
                    biome.ok_or_else(|| explain("expected a name like [Forest] first".into()))?;
                biome.set(key, value, trees).map_err(explain)?;
            }
        }
    }
    if biomes.is_empty() {
        return Err("there are no biomes".into());
    }
    // The blue sea belongs to the lands around the start.
    for biome in biomes.iter_mut().filter(|b| b.climate.weird_step() > 0) {
        biome.sea = biome.water;
    }
    Ok(biomes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_included_biomes_are_valid() {
        let (biomes, _) = included();
        assert!(biomes.len() >= 10);
        assert!(biomes.iter().any(|b| b.climate.magic == 1.0));
        assert!(biomes.iter().any(|b| b.climate.magic == 0.0));
    }

    #[test]
    fn mistakes_are_explained() {
        let (_, trees) = included();
        for (text, message) in [
            (
                "ground = grass",
                "line 1: expected a name like [Forest] first",
            ),
            ("[A]\nground = gras", "line 2: unknown material `gras`"),
            (
                "[A]\nrock = stone, basalt, sand, dirt, ash",
                "line 2: `rock` has at most 4 layers",
            ),
            ("[A]\nkinds = oak, elm", "line 2: unknown tree `elm`"),
            (
                "[A]\nkinds = oak 3",
                "line 2: `oak` needs a share from 0 to 1",
            ),
            (
                "[A]\nshrubs = oak 0.1",
                "line 2: `oak` is too wide to stand there",
            ),
            (
                "[A]\ntrees = 2",
                "line 2: `trees` must be a number from 0 to 1",
            ),
            (
                "[A]\nsky = #ffffff 3",
                "line 2: `sky` needs a strength up to 1",
            ),
            (
                "[A]\nflora = rose 0.1, palm 1",
                "line 2: unknown plant `palm`",
            ),
            (
                "[A]\nflora = rose",
                "line 2: `rose` needs a share from 0 to 1",
            ),
            (
                "[A]\nparticles = pollen 1, snow",
                "line 2: `snow` needs an amount from 0 to 4",
            ),
            (
                "[A]\nsounds = owl 2, bird",
                "line 2: `bird` needs a number per minute, up to 120",
            ),
            (
                "[A]\nlandmarks = castle 1",
                "line 2: unknown landmark `castle`",
            ),
            ("[A]\ncolour = 1", "line 2: unknown key `colour`"),
            ("", "there are no biomes"),
        ] {
            assert_eq!(parse_biomes(text, &trees).unwrap_err(), message);
        }
    }
}
