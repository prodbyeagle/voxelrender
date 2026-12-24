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

/// Reads the colors of all materials, in the order of their IDs.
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
    Ok(table.into_iter().flatten().collect())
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
        assert_eq!(table.len(), materials::NAMES.len());
        assert!(table[materials::LAVA as usize].emission > 1.0);
        assert!(table[materials::WATER as usize].reflectance > 0.0);
        assert!(table[materials::GRASS as usize].albedo[1] > 0.2);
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
