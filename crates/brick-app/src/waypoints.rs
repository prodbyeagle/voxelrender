//! Places that the player marked, for every world.

use brick_core::error;
use brick_gen::{Terrain, WaterKind};
use brick_ui::{Color, theme};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

const PATH: &str = "waypoints.cfg";
/// Characters that a name may have.
pub const LONGEST_NAME: usize = 24;

/// What a place is to the player.
pub struct Kind {
    /// In the file.
    pub key: &'static str,
    /// Of its mark, as on screen (sRGB).
    pub color: [f32; 3],
}

const fn kind(key: &'static str, color: u32) -> Kind {
    let [r, g, b, _] = theme::rgb(color);
    Kind {
        key,
        color: [r, g, b],
    }
}

impl Kind {
    /// The color for the interface.
    pub fn paint(&self) -> Color {
        let [r, g, b] = self.color;
        [r, g, b, 1.0]
    }
}

pub const FLAG: usize = 0;
const FOREST: usize = 7;
const PEAK: usize = 8;
const HARBOR: usize = 9;
const MUSHROOM: usize = 10;
const FLOWER: usize = 11;

pub const KINDS: [Kind; 12] = [
    kind("fahne", 0xC4604A),
    kind("haus", 0xD9A27C),
    kind("stern", 0xD9B65C),
    kind("herz", 0xC97A8C),
    kind("schatz", 0x6FB3B0),
    kind("gefahr", 0xE4E0D6),
    kind("lager", 0xC8742F),
    kind("wald", 0x86A35C),
    kind("gipfel", 0xA3AEBD),
    kind("hafen", 0x5F8FB8),
    kind("pilz", 0x9A6A9E),
    kind("blume", 0xC3A0CF),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Waypoint {
    /// Its number in [`KINDS`].
    pub kind: usize,
    /// Along x and z, in meters.
    pub at: [f64; 2],
    pub name: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
struct World {
    points: Vec<Waypoint>,
    /// The one that the player is on the way to.
    target: Option<usize>,
}

/// The waypoints of all worlds, of which one is played.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Waypoints {
    /// By seed.
    worlds: BTreeMap<u32, World>,
    seed: u32,
    /// Where they are kept. `None` keeps them only as long as the game runs.
    path: Option<PathBuf>,
}

impl Waypoints {
    /// Those saved earlier.
    pub fn load(seed: u32) -> Self {
        let text = fs::read_to_string(PATH).unwrap_or_default();
        let mut found = parse(&text).unwrap_or_else(|e| {
            error!("{PATH} was not read: {e}");
            // The next change would write over what could not be read.
            let _ = fs::copy(PATH, Path::new(PATH).with_extension("cfg.old"));
            Self::default()
        });
        found.seed = seed;
        found.path = Some(PATH.into());
        found
    }

    pub fn save(&self) {
        if let Some(path) = &self.path
            && let Err(e) = fs::write(path, self.to_text())
        {
            error!("{}: {e}", path.display());
        }
    }

    /// Continues with those of a world. Returns whether it is another one than before.
    pub fn set_world(&mut self, seed: u32) -> bool {
        std::mem::replace(&mut self.seed, seed) != seed
    }

    fn world(&mut self) -> &mut World {
        self.worlds.entry(self.seed).or_default()
    }

    pub fn all(&self) -> &[Waypoint] {
        self.worlds.get(&self.seed).map_or(&[], |w| &w.points)
    }

    pub fn get_mut(&mut self, index: usize) -> Option<&mut Waypoint> {
        self.world().points.get_mut(index)
    }

    /// Returns its number.
    pub fn add(&mut self, waypoint: Waypoint) -> usize {
        let points = &mut self.world().points;
        points.push(waypoint);
        points.len() - 1
    }

    pub fn remove(&mut self, index: usize) {
        let world = self.world();
        world.points.remove(index);
        world.target = match world.target {
            Some(target) if target == index => None,
            Some(target) if target > index => Some(target - 1),
            other => other,
        };
    }

    /// The number of the one that the player is on the way to.
    pub fn target_index(&self) -> Option<usize> {
        self.worlds.get(&self.seed)?.target
    }

    pub fn target(&self) -> Option<&Waypoint> {
        self.all().get(self.target_index()?)
    }

    pub fn set_target(&mut self, target: Option<usize>) {
        self.world().target = target;
    }

    fn to_text(&self) -> String {
        let mut text = String::from(
            "# Wegpunkte der Karte, für jede Welt nach ihrer Nummer.\n\
             # Art = x z Name, in Metern. Ein > davor heißt: dorthin unterwegs.\n",
        );
        for (seed, world) in self.worlds.iter().filter(|(_, w)| !w.points.is_empty()) {
            let _ = writeln!(text, "\n[Welt {seed}]");
            for (i, point) in world.points.iter().enumerate() {
                let mark = if world.target == Some(i) { "> " } else { "" };
                let [x, z] = point.at;
                let key = KINDS[point.kind].key;
                let _ = writeln!(text, "{mark}{key} = {x:.1} {z:.1} {}", point.name);
            }
        }
        text
    }
}

/// Reads what [`Waypoints::to_text`] writes.
fn parse(text: &str) -> Result<Waypoints, String> {
    let mut found = Waypoints::default();
    let mut seed = None;
    for (index, line) in text.lines().enumerate() {
        let fail = |message: &str| format!("line {}: {message}", index + 1);
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(title) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let number = title.trim().strip_prefix("Welt").map(str::trim);
            let number = number.and_then(|n| n.parse().ok());
            seed = Some(number.ok_or_else(|| fail("expected `[Welt 1]`"))?);
            continue;
        }
        let seed = seed.ok_or_else(|| fail("expected `[Welt 1]` first"))?;
        let (line, is_target) = match line.strip_prefix('>') {
            Some(rest) => (rest.trim(), true),
            None => (line, false),
        };
        let waypoint = parse_line(line).ok_or_else(|| fail("expected `haus = 12.5 -8.0 Name`"))?;
        let world: &mut World = found.worlds.entry(seed).or_default();
        if is_target {
            world.target = Some(world.points.len());
        }
        world.points.push(waypoint);
    }
    Ok(found)
}

fn parse_line(line: &str) -> Option<Waypoint> {
    let (key, value) = line.split_once('=')?;
    let mut parts = value.trim().splitn(3, ' ');
    let mut number = || {
        let number: f64 = parts.next()?.parse().ok()?;
        number.is_finite().then_some(number)
    };
    let at = [number()?, number()?];
    Some(Waypoint {
        // Kinds may come and go. The place is what matters.
        kind: KINDS
            .iter()
            .position(|kind| kind.key == key.trim())
            .unwrap_or(FLAG),
        at,
        name: parts.next().unwrap_or("").trim().into(),
    })
}

/// Names for places, by what one finds there.
const NAMES: [(usize, [&str; 10]); 6] = [
    (
        FLAG,
        [
            "Weites Feld",
            "Wegkreuz",
            "Sonnenfleck",
            "Steinwurf",
            "Halber Weg",
            "Windstille",
            "Offenes Land",
            "Alter Rastplatz",
            "Grasmeer",
            "Nirgendwo",
        ],
    ),
    (
        FOREST,
        [
            "Eulengrund",
            "Moosbett",
            "Schattenholz",
            "Fuchsbau",
            "Grünes Dach",
            "Wurzelpfad",
            "Stiller Hain",
            "Knarrholz",
            "Hirschlichtung",
            "Tiefer Tann",
        ],
    ),
    (
        PEAK,
        [
            "Adlerhorst",
            "Wolkenzahn",
            "Windkamm",
            "Sturmnase",
            "Krähenfels",
            "Himmelstritt",
            "Stille Höhe",
            "Graue Krone",
            "Donnerstein",
            "Dach der Welt",
        ],
    ),
    (
        HARBOR,
        [
            "Möwenstrand",
            "Stille Bucht",
            "Treibholz",
            "Salzufer",
            "Nebelbucht",
            "Lange Welle",
            "Muschelbank",
            "Fischerstelle",
            "Kalte Füße",
            "Spiegelwasser",
        ],
    ),
    (
        MUSHROOM,
        [
            "Hutzelgrund",
            "Rote Kappen",
            "Sporenfeld",
            "Schwammwald",
            "Glimmergrund",
            "Kappenkreis",
            "Pilzmarkt",
            "Morchelheim",
            "Schirmherr",
            "Zwergendach",
        ],
    ),
    (
        FLOWER,
        [
            "Blütenmeer",
            "Hummelwiese",
            "Rosenrain",
            "Kirschgrund",
            "Bienenweide",
            "Duftgarten",
            "Farbfleck",
            "Blütenrast",
            "Rosa Regen",
            "Konfetti",
        ],
    ),
];

/// Makes a waypoint for a place in meters: of the kind that fits what is there, and with a name that
/// none of the others has.
pub fn suggest(terrain: &Terrain, at: [f64; 2], others: &[Waypoint]) -> Waypoint {
    let meters = f64::from(terrain.settings().scale.meters());
    let site = |dx: f64, dz: f64| {
        let [x, z] = [at[0] + dx, at[1] + dz].map(|c| (c / meters) as i32);
        terrain.site(x, z, 8.0)
    };
    let here = site(0.0, 0.0);
    let around = [(9.0, 0.0), (-9.0, 0.0), (0.0, 9.0), (0.0, -9.0)].map(|(x, z)| site(x, z));
    let biome = &terrain.biomes()[here.biome].name;
    let is_wet = |water: Option<WaterKind>| water.is_some();
    let kind = match () {
        () if is_wet(here.water) || around.iter().any(|s| is_wet(s.water)) => HARBOR,
        () if f64::from(here.height) * meters > 24.0 => PEAK,
        () if biome.starts_with("Pilz") => MUSHROOM,
        () if ["Kirsch", "Blüten"].iter().any(|b| biome.starts_with(b)) => FLOWER,
        () if here.trees > 0.45 => FOREST,
        () => FLAG,
    };
    named(kind, at, others)
}

/// The same for a place of which nothing is known.
pub fn suggest_unknown(at: [f64; 2], others: &[Waypoint]) -> Waypoint {
    named(FLAG, at, others)
}

fn named(kind: usize, at: [f64; 2], others: &[Waypoint]) -> Waypoint {
    let names = NAMES.iter().find(|(known, _)| *known == kind);
    let names = names.map_or(&NAMES[0].1, |(_, names)| names);
    // The same place always gets the same name first.
    let start = at.map(|c| (c / 4.0) as i64);
    let start = (start[0] * 7 + start[1] * 13).rem_euclid(names.len() as i64) as usize;
    let is_free = |name: &str| others.iter().all(|other| other.name != name);
    let free = (0..names.len())
        .map(|i| names[(start + i) % names.len()])
        .find(|name| is_free(name));
    let name = free.map_or_else(
        || {
            let numbered = (2..).map(|i| format!("{} {i}", names[start]));
            numbered
                .into_iter()
                .find(|name| is_free(name))
                .unwrap_or_default()
        },
        String::from,
    );
    Waypoint { kind, at, name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_of_kinds_fit() {
        for (number, key) in [
            (FLAG, "fahne"),
            (FOREST, "wald"),
            (PEAK, "gipfel"),
            (HARBOR, "hafen"),
            (MUSHROOM, "pilz"),
            (FLOWER, "blume"),
        ] {
            assert_eq!(KINDS[number].key, key);
        }
    }

    #[test]
    fn what_is_written_can_be_read() {
        let mut points = Waypoints {
            seed: 7,
            ..Waypoints::default()
        };
        let point = |kind, name: &str| Waypoint {
            kind,
            at: [12.5, -340.0],
            name: name.into(),
        };
        points.add(point(1, "Zuhause = hier"));
        points.add(point(PEAK, ""));
        points.set_target(Some(1));
        points.set_world(1);
        points.add(point(FLAG, "Höhle"));
        let mut read = parse(&points.to_text()).unwrap();
        read.set_world(1);
        assert_eq!(read, points);
        assert_eq!(read.target(), None);
        read.set_world(7);
        assert_eq!(read.target(), Some(&point(PEAK, "")));
    }

    #[test]
    fn mistakes_are_reported_with_their_line() {
        assert!(parse("haus = 1 2").unwrap_err().contains("line 1"));
        assert!(parse("[Welt 1]\nhaus 1 2").unwrap_err().contains("line 2"));
        assert!(
            parse("[Welt 1]\nhaus = 1 x")
                .unwrap_err()
                .contains("line 2")
        );
        assert!(parse("[Welt x]").is_err());
    }

    #[test]
    fn removing_one_keeps_the_way_to_another() {
        let mut points = Waypoints::default();
        for name in ["a", "b", "c"] {
            points.add(Waypoint {
                kind: FLAG,
                at: [0.0; 2],
                name: name.into(),
            });
        }
        points.set_target(Some(1));
        points.remove(0);
        assert_eq!(points.target().unwrap().name, "b");
        points.remove(0);
        assert_eq!(points.target(), None);
        assert_eq!(points.all().len(), 1);
    }

    #[test]
    fn without_water_no_harbor_is_suggested() {
        let (biomes, trees) = brick_gen::included();
        let settings = brick_gen::WorldSettings {
            seed: 1,
            water: false,
            ..Default::default()
        };
        let dry = Terrain::new(settings, biomes, &trees);
        let wet = Terrain::with_seed(1);
        let meters = f64::from(wet.settings().scale.meters());
        let sea = (0..1000)
            .map(|i| i * 500)
            .find(|&x| wet.site(x, 0, 8.0).water.is_some())
            .expect("water along the way");
        let at = [f64::from(sea) * meters, 0.0];
        assert_eq!(suggest(&wet, at, &[]).kind, HARBOR);
        assert_ne!(suggest(&dry, at, &[]).kind, HARBOR);
    }

    #[test]
    fn every_waypoint_gets_a_name_of_its_own() {
        let terrain = Terrain::with_seed(1);
        let mut points: Vec<Waypoint> = Vec::new();
        for _ in 0..25 {
            points.push(suggest(&terrain, [40.0, 80.0], &points));
        }
        for (i, point) in points.iter().enumerate() {
            assert!(!point.name.is_empty() && point.name.chars().count() <= LONGEST_NAME);
            assert!(points[..i].iter().all(|other| other.name != point.name));
        }
    }
}
