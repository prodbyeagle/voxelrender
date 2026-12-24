//! Kinds of trees, as described in `assets/trees.cfg`.

use brick_world::{Voxel, find_material, materials};

/// The kinds that come with the game.
pub const DEFAULT_TREES: &str = include_str!("../../../assets/trees.cfg");

/// The outline of a crown, and how it is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Form {
    /// A dome, widest below its middle.
    Round,
    /// Taller than wide, and narrow at both ends.
    Oval,
    /// Branches of all lengths end at the same height.
    Umbrella,
    /// Rings of drooping branches that get shorter towards the top.
    Cone,
    /// Long leaves that all start at the top.
    Palm,
    Mushroom,
    Cactus,
}

/// What a tree is like. Sizes are in meters, from the smallest to the largest of its kind.
#[derive(Clone, Debug, PartialEq)]
pub struct Kind {
    pub name: String,
    pub form: Form,
    /// Of the whole tree.
    pub height: [f32; 2],
    /// Of the crown.
    pub width: [f32; 2],
    /// Diameter at the foot of the largest.
    pub trunk: f32,
    /// Share of the height below the crown.
    pub bare: f32,
    /// How many balls of leaves the largest has, how wide each is as a share of the crown, and how
    /// high as a share of its width.
    pub clumps: f32,
    pub clump: f32,
    pub flat: f32,
    /// How crooked it is, and how often it changes direction on its way up.
    pub bend: f32,
    pub twist: f32,
    /// How uneven the edge of the leaves is.
    pub ragged: f32,
    /// How far leaves hang down from the crown.
    pub strands: f32,
    /// How far roots spread, as a multiple of the trunk.
    pub roots: f32,
    pub bark: Voxel,
    /// Single marks on the bark. The same as `bark` where there are none.
    pub marks: Voxel,
    /// Each tree has one of these: most of its leaves, and those that the sun shines on.
    pub leaves: Vec<[Voxel; 2]>,
    /// What is between the leaves, and the share of them it replaces.
    pub accent: (Voxel, f32),
    /// What lies on top, and how much of the top it covers.
    pub cover: (Voxel, f32),
    /// Only grows where the ground is no higher above water than this.
    pub shore: Option<f32>,
    /// Whether it sounds like a conifer in the wind, or not at all.
    pub sound: Rustle,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rustle {
    Leaves,
    Needles,
    Nothing,
}

impl Kind {
    fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            form: Form::Round,
            height: [3.0, 5.0],
            width: [2.5, 4.0],
            trunk: 0.35,
            bare: 0.35,
            clumps: 8.0,
            clump: 0.45,
            flat: 0.7,
            bend: 0.3,
            twist: 0.4,
            ragged: 0.5,
            strands: 0.0,
            roots: 1.0,
            bark: materials::WOOD,
            marks: materials::WOOD,
            leaves: vec![[materials::LEAVES, materials::LEAVES_LIGHT]],
            accent: (materials::AIR, 0.0),
            cover: (materials::AIR, 0.0),
            shore: None,
            sound: Rustle::Leaves,
        }
    }

    /// No part of any tree of this kind is further from the middle of its foot, in meters.
    pub fn reach(&self) -> f32 {
        self.width[1] * 0.5 + self.bend * self.height[1] * 0.25 + 0.4
    }

    fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        let parse = |text: &str, min: f32, max: f32| {
            let number = text.trim().parse().ok();
            let number = number.filter(|n| (min..=max).contains(n));
            number.ok_or_else(|| format!("`{key}` must be a number from {min} to {max}"))
        };
        let number = |min, max| parse(value, min, max);
        let sizes = |min, max| {
            let (small, large) = value.split_once(' ').unwrap_or((value, value));
            let sizes = [parse(small, min, max)?, parse(large, min, max)?];
            if sizes[0] > sizes[1] {
                return Err(format!("`{key}` needs the smaller size first"));
            }
            Ok(sizes)
        };
        let share = || {
            let (name, share) = value.split_once(' ').unwrap_or((value, "1"));
            Ok::<_, String>((find_material(name)?, parse(share, 0.0, 1.0)?))
        };
        match key {
            "form" => {
                self.form = match value {
                    "round" => Form::Round,
                    "oval" => Form::Oval,
                    "umbrella" => Form::Umbrella,
                    "cone" => Form::Cone,
                    "palm" => Form::Palm,
                    "mushroom" => Form::Mushroom,
                    "cactus" => Form::Cactus,
                    _ => return Err(format!("unknown form `{value}`")),
                };
            }
            "height" => self.height = sizes(0.2, 20.0)?,
            "width" => self.width = sizes(0.2, 14.0)?,
            "trunk" => self.trunk = number(0.0, 300.0)? * 0.01,
            "bare" => self.bare = number(0.0, 0.95)?,
            "clumps" => self.clumps = number(1.0, 60.0)?,
            "clump" => self.clump = number(0.05, 1.0)?,
            "flat" => self.flat = number(0.1, 3.0)?,
            "bend" => self.bend = number(0.0, 1.0)?,
            "twist" => self.twist = number(0.0, 4.0)?,
            "ragged" => self.ragged = number(0.0, 1.0)?,
            "strands" => self.strands = number(0.0, 10.0)?,
            "roots" => self.roots = number(0.0, 5.0)?,
            "bark" => {
                self.bark = find_material(value)?;
                self.marks = self.bark;
            }
            "marks" => self.marks = find_material(value)?,
            "leaves" if value == "none" => self.leaves.clear(),
            "leaves" => {
                let pair = |text: &str| {
                    let (main, light) = text.split_once('/').unwrap_or((text, text));
                    Ok::<_, String>([find_material(main.trim())?, find_material(light.trim())?])
                };
                self.leaves = value.split(',').map(pair).collect::<Result<_, _>>()?;
            }
            "accent" => self.accent = share()?,
            "cover" => self.cover = share()?,
            "shore" => self.shore = Some(number(0.0, 100.0)?),
            "sound" => {
                self.sound = match value {
                    "leaves" => Rustle::Leaves,
                    "needles" => Rustle::Needles,
                    "none" => Rustle::Nothing,
                    _ => return Err(format!("unknown sound `{value}`")),
                };
            }
            _ => return Err(format!("unknown key `{key}`")),
        }
        Ok(())
    }
}

/// Finds a kind by its name.
pub fn find(kinds: &[Kind], name: &str) -> Result<usize, String> {
    let found = kinds.iter().position(|kind| kind.name == name);
    found.ok_or_else(|| format!("unknown tree `{name}`"))
}

/// Reads a list of kinds. Each starts with its name in brackets, and `like` takes over everything
/// from one before it.
pub fn parse_trees(text: &str) -> Result<Vec<Kind>, String> {
    let mut kinds: Vec<Kind> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let explain = |e: String| format!("line {}: {e}", index + 1);
        if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let name = name.trim();
            if find(&kinds, name).is_ok() {
                return Err(explain(format!("there are two trees `{name}`")));
            }
            kinds.push(Kind::new(name));
            continue;
        }
        let (key, value) = line
            .split_once('=')
            .ok_or_else(|| explain("expected `key = value`".into()))?;
        // Comments may follow after two spaces.
        let value = value.split("  #").next().unwrap_or(value).trim();
        let Some((kind, others)) = kinds.split_last_mut() else {
            return Err(explain("expected a name like [oak] first".into()));
        };
        if key.trim() == "like" {
            let other = others[find(others, value).map_err(explain)?].clone();
            *kind = Kind {
                name: std::mem::take(&mut kind.name),
                ..other
            };
        } else {
            kind.set(key.trim(), value).map_err(explain)?;
        }
    }
    if kinds.is_empty() {
        return Err("there are no trees".into());
    }
    Ok(kinds)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_included_trees_are_valid() {
        let kinds = parse_trees(DEFAULT_TREES).unwrap();
        assert!(kinds.len() >= 10);
        for kind in &kinds {
            assert!(kind.reach() < 8.0, "{} is too wide", kind.name);
        }
    }

    #[test]
    fn kinds_take_over_what_others_have() {
        let text = "[a]\nheight = 2 3\nbark = dark_wood\n[b]\nlike = a\nheight = 4";
        let kinds = parse_trees(text).unwrap();
        assert_eq!(kinds[1].name, "b");
        assert_eq!(kinds[1].height, [4.0, 4.0]);
        assert_eq!(kinds[1].bark, materials::DARK_WOOD);
    }

    #[test]
    fn mistakes_are_explained() {
        for (text, message) in [
            ("height = 2", "line 1: expected a name like [oak] first"),
            (
                "[a]\nheight = 5 2",
                "line 2: `height` needs the smaller size first",
            ),
            (
                "[a]\nbare = 2",
                "line 2: `bare` must be a number from 0 to 0.95",
            ),
            ("[a]\nform = cube", "line 2: unknown form `cube`"),
            (
                "[a]\nleaves = leaves/green",
                "line 2: unknown material `green`",
            ),
            ("[a]\nlike = b", "line 2: unknown tree `b`"),
            ("[a]\n[a]", "line 2: there are two trees `a`"),
            ("[a]\ncolour = 1", "line 2: unknown key `colour`"),
            ("", "there are no trees"),
        ] {
            assert_eq!(parse_trees(text).unwrap_err(), message);
        }
    }
}
