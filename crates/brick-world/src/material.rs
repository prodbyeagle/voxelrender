//! Materials: what voxels are made of. Their colors come from `assets/materials.cfg`.

use brick_core::{Pod, mood::parse_color};

/// A material ID, or part of a plant. Zero is air.
pub type Voxel = u16;

/// Set in voxels that hold part of a plant. `brick-plants` explains the other bits.
pub const PLANT: Voxel = 1 << 15;

/// Whether a voxel holds part of a plant. Those block neither the way nor most light.
pub fn is_plant(voxel: Voxel) -> bool {
    voxel & PLANT != 0
}

#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Material {
    /// Linear, not sRGB.
    pub albedo: [f32; 3],
    /// Emitted radiance is `albedo * emission`.
    pub emission: f32,
    /// Share of light mirrored when looking straight at the surface. 0 means fully matte.
    pub reflectance: f32,
}

unsafe impl Pod for Material {}

macro_rules! materials {
    ($($name:ident)*) => {
        /// Material IDs.
        pub mod materials {
            use super::Voxel;

            #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
            enum Id { AIR, $($name),* }
            pub const AIR: Voxel = Id::AIR as Voxel;
            $(pub const $name: Voxel = Id::$name as Voxel;)*

            /// Names by ID, in capitals.
            pub const NAMES: &[&str] = &["AIR", $(stringify!($name)),*];
        }
    };
}

materials! {
    GRASS
    FOREST_GRASS
    DRY_GRASS
    COLD_GRASS
    AUTUMN_GRASS
    MAGIC_GRASS
    MYCELIUM
    DIRT
    STONE
    RED_STONE
    SNOW
    ICE
    SAND
    RED_SAND
    ASH
    BASALT
    RUST
    SALT
    SULFUR
    TEAL_GRASS
    RED_GRASS
    GLACIER
    CORAL_SAND
    MOON_DUST
    WATER
    CRYSTAL
    LAVA
    WOOD
    BIRCH_WOOD
    DARK_WOOD
    MAGIC_WOOD
    CACTUS
    MUSHROOM_STEM
    LEAVES
    BIRCH_LEAVES
    PINE_LEAVES
    AUTUMN_RED
    AUTUMN_ORANGE
    AUTUMN_YELLOW
    BLOSSOM
    SAVANNA_LEAVES
    MAGIC_LEAVES
    MAGIC_GLOW
    MUSHROOM_RED
    MUSHROOM_PURPLE
    MUSHROOM_GLOW
    FLOWER
    FLOWER_RED
    FLOWER_BLUE
    FLOWER_GLOW
    PETAL_WHITE
    PETAL_PINK
    PETAL_PURPLE
    STEM
    SEEDS
    REED
    LILY_PAD
    DEAD_WOOD
    BROWN_MUSHROOM
    PINE_WOOD
    CHERRY_WOOD
    PALM_WOOD
    CACTUS_LIGHT
    MUSHROOM_GILLS
    LEAVES_LIGHT
    BIRCH_LIGHT
    PINE_LIGHT
    WILLOW_LEAVES
    WILLOW_LIGHT
    JUNGLE_LEAVES
    JUNGLE_LIGHT
    PALM_LEAVES
    BLOSSOM_LIGHT
    SAVANNA_LIGHT
    MAGIC_LIGHT
    MOLTEN
    CHARRED_WOOD
    ROSE_CRYSTAL
    GREEN_CRYSTAL
    PALE_WOOD
    CORAL_RED
    CORAL_YELLOW
    CORAL_VIOLET
    WHITE_LEAVES
    WHITE_LIGHT
    FLAME_LEAVES
    FLAME_LIGHT
    NIGHT_LEAVES
    NIGHT_GLOW
    FERN_LEAVES
    FERN_LIGHT
}

/// Every two of the first so many materials, which are what the ground is made of, also come mixed.
const MIXED: Voxel = materials::MOON_DUST;
/// Mixtures of two materials go from one to the other in so many steps.
pub const MIX_STEPS: u8 = 8;

/// The material between two others. `step` goes from 0 for all `a` to [`MIX_STEPS`] for all `b`. Those
/// that do not come mixed change from one to the other halfway.
pub fn mix(a: Voxel, b: Voxel, step: u8) -> Voxel {
    let pure = if step * 2 < MIX_STEPS { a } else { b };
    if a == b
        || step == 0
        || step >= MIX_STEPS
        || !(1..=MIXED).contains(&a.min(b))
        || a.max(b) > MIXED
    {
        return pure;
    }
    let (low, high, step) = if a < b {
        (a, b, step)
    } else {
        (b, a, MIX_STEPS - step)
    };
    let pair = (high - 1) * (high - 2) / 2 + low - 1;
    let steps = Voxel::from(MIX_STEPS - 1);
    materials::NAMES.len() as Voxel + pair * steps + Voxel::from(step) - 1
}

/// What a material is mixed from, and the step between the two. The opposite of [`mix`]. Others are
/// mixed from themselves.
pub fn unmix(voxel: Voxel) -> (Voxel, Voxel, u8) {
    let first = materials::NAMES.len() as Voxel;
    let steps = Voxel::from(MIX_STEPS - 1);
    if voxel < first || voxel >= first + MIXED * (MIXED - 1) / 2 * steps {
        return (voxel, voxel, 0);
    }
    let (mut pair, step) = ((voxel - first) / steps, (voxel - first) % steps + 1);
    let mut high = 2;
    while pair >= high - 1 {
        pair -= high - 1;
        high += 1;
    }
    (pair + 1, high, step as u8)
}

/// The material that there is most of in a mixture, for everything that only knows pure ones.
pub fn main_material(voxel: Voxel) -> Voxel {
    let (a, b, step) = unmix(voxel);
    if step * 2 < MIX_STEPS { a } else { b }
}

/// Adds all mixtures to a table of pure materials, in the order of their IDs.
fn add_mixtures(table: &mut Vec<Material>) {
    for high in 2..=usize::from(MIXED) {
        for low in 1..high {
            let [a, b] = [table[low], table[high]];
            for step in 1..MIX_STEPS {
                let share = f32::from(step) / f32::from(MIX_STEPS);
                let between = |a: f32, b: f32| a + (b - a) * share;
                table.push(Material {
                    // Between their roots, so that all steps look equally wide.
                    albedo: std::array::from_fn(|i| {
                        between(a.albedo[i].sqrt(), b.albedo[i].sqrt()).powi(2)
                    }),
                    emission: between(a.emission, b.emission),
                    reflectance: between(a.reflectance, b.reflectance),
                });
            }
        }
    }
}

/// The colors that come with the game.
pub const DEFAULT_MATERIALS: &str = include_str!("../../../assets/materials.cfg");

/// Finds a material by its name in lower case.
pub fn find_material(name: &str) -> Result<Voxel, String> {
    let found = materials::NAMES
        .iter()
        .position(|known| known.eq_ignore_ascii_case(name));
    found
        .map(|id| id as Voxel)
        .ok_or_else(|| format!("unknown material `{name}`"))
}

/// Reads the colors of all materials, in the order of their IDs. Mixtures follow after those with a
/// name.
pub fn parse_materials(text: &str) -> Result<Vec<Material>, String> {
    let mut table = vec![None; materials::NAMES.len()];
    table[0] = Some(Material {
        albedo: [0.0; 3],
        emission: 0.0,
        reflectance: 0.0,
    });
    for (index, line) in text.lines().enumerate() {
        // Colors start with the same sign as comments, but follow a space and an equals sign.
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let entry = parse_line(line).map_err(|e| format!("line {}: {e}", index + 1))?;
        table[entry.0 as usize] = Some(entry.1);
    }
    let missing = table.iter().position(Option::is_none);
    if let Some(missing) = missing {
        let name = materials::NAMES[missing].to_lowercase();
        return Err(format!("material `{name}` is missing"));
    }
    let mut table = table.into_iter().flatten().collect();
    add_mixtures(&mut table);
    Ok(table)
}

fn parse_line(line: &str) -> Result<(Voxel, Material), String> {
    let (name, value) = line.split_once('=').ok_or("expected `name = #color`")?;
    let mut words = value.split_whitespace();
    let mut material = Material {
        albedo: parse_color(words.next().unwrap_or(""))?,
        emission: 0.0,
        reflectance: 0.0,
    };
    for word in words.take_while(|word| !word.starts_with('#')) {
        let number = |text: &str| {
            let number = text.parse().ok().filter(|n| (0.0..=100.0).contains(n));
            number.ok_or_else(|| format!("invalid number in `{word}`"))
        };
        match word.split_once('=') {
            Some(("glow", text)) => material.emission = number(text)?,
            Some(("mirror", text)) => material.reflectance = number(text)?.min(1.0),
            _ => return Err(format!("unknown property `{word}`")),
        }
    }
    Ok((find_material(name.trim())?, material))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_included_colors_are_complete() {
        let table = parse_materials(DEFAULT_MATERIALS).unwrap();
        assert!(table.len() > materials::NAMES.len() && table.len() < usize::from(PLANT));
        assert!(table[materials::LAVA as usize].emission > 1.0);
        assert!(table[materials::WATER as usize].reflectance > 0.0);
        assert!(table[materials::GRASS as usize].albedo[1] > 0.2);
    }

    #[test]
    fn mixtures_lie_between_what_they_are_made_of() {
        let table = parse_materials(DEFAULT_MATERIALS).unwrap();
        let mut known = std::collections::HashSet::new();
        for a in 1..=MIXED {
            for b in 1..=MIXED {
                assert_eq!((mix(a, b, 0), mix(a, b, MIX_STEPS)), (a, b));
                for step in (1..MIX_STEPS).filter(|_| a != b) {
                    let mixed = mix(a, b, step);
                    assert_eq!(mixed, mix(b, a, MIX_STEPS - step));
                    assert_eq!(
                        unmix(mix(a.min(b), a.max(b), step)),
                        (a.min(b), a.max(b), step)
                    );
                    let [low, middle, high] =
                        [a, mixed, b].map(|voxel| table[usize::from(voxel)].albedo[0]);
                    assert!(middle > low.min(high) - 1e-5 && middle < low.max(high) + 1e-5);
                    known.insert(mixed);
                }
            }
        }
        assert_eq!(known.len(), table.len() - materials::NAMES.len());
        assert_eq!(
            main_material(mix(materials::GRASS, materials::SNOW, 2)),
            materials::GRASS
        );
        assert_eq!(
            main_material(mix(materials::GRASS, materials::SNOW, 6)),
            materials::SNOW
        );
        // Water has no mixtures.
        assert_eq!(mix(materials::GRASS, materials::WATER, 3), materials::GRASS);
        assert_eq!(
            unmix(materials::WATER),
            (materials::WATER, materials::WATER, 0)
        );
    }

    #[test]
    fn mistakes_are_explained() {
        for (text, message) in [
            (
                "grass = green",
                "line 1: `green` is not a color like #ff8040",
            ),
            ("# hi\ngras = #00ff00", "line 2: unknown material `gras`"),
            ("grass = #00ff00 shiny", "line 1: unknown property `shiny`"),
            (
                "grass = #00ff00 glow=x",
                "line 1: invalid number in `glow=x`",
            ),
            (
                "grass = #00ff00 # nice",
                "material `forest_grass` is missing",
            ),
        ] {
            assert_eq!(parse_materials(text).unwrap_err(), message);
        }
    }
}
