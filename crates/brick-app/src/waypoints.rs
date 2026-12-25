//! Places that the player marked, for every world, and the pictures that stand for them.

use brick_core::error;
use brick_gen::{Terrain, WaterKind};
use brick_ui::{Color, Fill, Painter, Rect};
use std::collections::BTreeMap;
use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};

const PATH: &str = "waypoints.cfg";
/// Characters that a name may have.
pub const LONGEST_NAME: usize = 24;

/// Pixels along each side of a picture.
pub const ICON_SIZE: usize = 9;

/// A picture made of colored pixels, row by row from the top. Dots are empty.
pub struct Icon {
    /// In the file.
    pub key: &'static str,
    rows: [&'static str; ICON_SIZE],
    /// What shines at its place, as on screen (sRGB).
    pub color: [f32; 3],
}

pub const FLAG: usize = 0;
const FOREST: usize = 7;
const PEAK: usize = 8;
const HARBOR: usize = 9;
const MUSHROOM: usize = 10;
const FLOWER: usize = 11;

#[rustfmt::skip]
pub const ICONS: [Icon; 12] = [
    Icon {
        key: "fahne",
        rows: [
            ".nrr.....",
            ".nrrrr...",
            ".nrrrrrr.",
            ".nrrrrrr.",
            ".nrrrr...",
            ".nrr.....",
            ".n.......",
            ".n.......",
            ".n.......",
        ],
        color: [0.96, 0.33, 0.33],
    },
    Icon {
        key: "haus",
        rows: [
            "....r....",
            "...rrr...",
            "..rrrrr..",
            ".rrrrrrr.",
            "rrrrrrrrr",
            ".wwwwwww.",
            ".wbbwnnw.",
            ".wbbwnnw.",
            ".wwwwnnw.",
        ],
        color: [1.00, 0.62, 0.42],
    },
    Icon {
        key: "stern",
        rows: [
            "....y....",
            "....y....",
            "...yyy...",
            "yyywyyyyy",
            ".yyyyyyy.",
            "..yyyyy..",
            "..yyyyy..",
            ".yyy.yyy.",
            ".y.....y.",
        ],
        color: [1.00, 0.82, 0.28],
    },
    Icon {
        key: "herz",
        rows: [
            ".........",
            ".pp...pp.",
            "pwpp.pppp",
            "pwppppppp",
            "ppppppppp",
            ".ppppppp.",
            "..ppppp..",
            "...ppp...",
            "....p....",
        ],
        color: [1.00, 0.42, 0.66],
    },
    Icon {
        key: "schatz",
        rows: [
            ".........",
            "..cwccc..",
            ".cwccccc.",
            "cwccccccb",
            ".cccccbb.",
            "..cccbb..",
            "...cbb...",
            "....b....",
            ".........",
        ],
        color: [0.36, 0.88, 0.98],
    },
    Icon {
        key: "gefahr",
        rows: [
            "..wwwww..",
            ".wwwwwww.",
            "wwwwwwwww",
            "wkkwwwkkw",
            "wkkwwwkkw",
            "wwwwkwwww",
            ".wwwwwww.",
            "..w.w.w..",
            "..w.w.w..",
        ],
        color: [0.90, 0.92, 0.98],
    },
    Icon {
        key: "lager",
        rows: [
            "....o....",
            "...oo....",
            "...ooo.o.",
            "..ooyoo..",
            ".ooyyyoo.",
            ".oyywyyo.",
            ".oywwwyo.",
            "..oywyo..",
            "nnnnnnnnn",
        ],
        color: [1.00, 0.56, 0.20],
    },
    Icon {
        key: "wald",
        rows: [
            "...ggg...",
            "..ggggg..",
            ".gggGggg.",
            ".gGggggg.",
            ".ggggGgg.",
            "..ggggg..",
            "....n....",
            "....n....",
            "...nnn...",
        ],
        color: [0.45, 0.86, 0.38],
    },
    Icon {
        key: "gipfel",
        rows: [
            ".........",
            "....w....",
            "...www...",
            "...wsw...",
            "..ssssw..",
            "..sssss..",
            ".sssssssS",
            ".ssssssSS",
            "ssssssSSS",
        ],
        color: [0.74, 0.80, 0.96],
    },
    Icon {
        key: "hafen",
        rows: [
            "....c....",
            "...c.c...",
            "....c....",
            "..ccccc..",
            "....c....",
            "c...c...c",
            "cc..c..cc",
            ".ccccccc.",
            "...ccc...",
        ],
        color: [0.35, 0.66, 1.00],
    },
    Icon {
        key: "pilz",
        rows: [
            "..rrrrr..",
            ".rwwrrrr.",
            "rrwwrrwwr",
            "rrrrrrwwr",
            "rrrrrrrrr",
            "...www...",
            "...www...",
            "...www...",
            "..wwwww..",
        ],
        color: [0.98, 0.34, 0.42],
    },
    Icon {
        key: "blume",
        rows: [
            "...pp....",
            ".pppppp..",
            ".ppyypp..",
            ".ppyypp..",
            ".pppppp..",
            "...pp....",
            "....g.g..",
            "....ggg..",
            "....g....",
        ],
        color: [1.00, 0.55, 0.80],
    },
];

impl Icon {
    /// Column, row and color of all pixels, as on screen (sRGB).
    pub fn pixels(&self) -> impl Iterator<Item = ([usize; 2], [f32; 3])> {
        self.rows.iter().enumerate().flat_map(move |(row, line)| {
            let pixels = line.bytes().enumerate();
            pixels.filter_map(move |(column, letter)| {
                let color = match letter {
                    b'w' => [0.97, 0.96, 0.93],
                    b'r' => [0.90, 0.25, 0.24],
                    b'o' => [0.98, 0.50, 0.16],
                    b'y' => [1.00, 0.80, 0.26],
                    b'g' => [0.42, 0.76, 0.32],
                    b'G' => [0.26, 0.58, 0.24],
                    b'c' => [0.38, 0.84, 0.97],
                    b'b' => [0.22, 0.50, 0.88],
                    b'p' => [0.98, 0.48, 0.70],
                    b'n' => [0.52, 0.36, 0.24],
                    b's' => [0.60, 0.62, 0.68],
                    b'S' => [0.44, 0.45, 0.52],
                    b'k' => [0.14, 0.14, 0.18],
                    _ => return None,
                };
                Some(([column, row], color))
            })
        })
    }

    /// Draws it into a square.
    pub fn draw(&self, painter: &mut Painter, area: Rect, opacity: f32) {
        let size = area.width / ICON_SIZE as f32;
        for ([column, row], [r, g, b]) in self.pixels() {
            let pixel = Rect::new(
                area.x + column as f32 * size,
                area.y + row as f32 * size,
                size,
                size,
            );
            let color: Color = [r, g, b, opacity];
            painter.rect(
                pixel,
                Fill {
                    color,
                    ..Fill::default()
                },
            );
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Waypoint {
    /// Its number in [`ICONS`].
    pub icon: usize,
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
             # Bild = x z Name, in Metern. Ein > davor heißt: dorthin unterwegs.\n",
        );
        for (seed, world) in self.worlds.iter().filter(|(_, w)| !w.points.is_empty()) {
            let _ = writeln!(text, "\n[Welt {seed}]");
            for (i, point) in world.points.iter().enumerate() {
                let mark = if world.target == Some(i) { "> " } else { "" };
                let [x, z] = point.at;
                let key = ICONS[point.icon].key;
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
        // Pictures may come and go. The place is what matters.
        icon: ICONS
            .iter()
            .position(|icon| icon.key == key.trim())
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

/// Makes a waypoint for a place in meters: with a picture that fits what is there, and a name that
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
    let icon = match () {
        () if is_wet(here.water) || around.iter().any(|s| is_wet(s.water)) => HARBOR,
        () if f64::from(here.height) * meters > 24.0 => PEAK,
        () if biome.starts_with("Pilz") => MUSHROOM,
        () if ["Kirsch", "Blüten"].iter().any(|b| biome.starts_with(b)) => FLOWER,
        () if here.trees > 0.45 => FOREST,
        () => FLAG,
    };
    named(icon, at, others)
}

/// The same for a place of which nothing is known.
pub fn suggest_unknown(at: [f64; 2], others: &[Waypoint]) -> Waypoint {
    named(FLAG, at, others)
}

fn named(icon: usize, at: [f64; 2], others: &[Waypoint]) -> Waypoint {
    let names = NAMES.iter().find(|(known, _)| *known == icon);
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
    Waypoint { icon, at, name }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_are_square() {
        for (i, icon) in ICONS.iter().enumerate() {
            assert!(icon.rows.iter().all(|row| row.len() == ICON_SIZE), "{i}");
            let letters: usize = icon
                .rows
                .iter()
                .map(|row| row.bytes().filter(|b| *b != b'.').count())
                .sum();
            assert_eq!(icon.pixels().count(), letters, "{}", icon.key);
        }
        assert_eq!(ICONS[HARBOR].key, "hafen");
    }

    #[test]
    fn what_is_written_can_be_read() {
        let mut points = Waypoints {
            seed: 7,
            ..Waypoints::default()
        };
        let point = |icon, name: &str| Waypoint {
            icon,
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
                icon: FLAG,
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
