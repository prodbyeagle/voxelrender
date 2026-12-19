use bs_core::Pod;

/// A material ID. Zero is air.
pub type Voxel = u16;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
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
    ($($name:ident = $r:literal $g:literal $b:literal, $emission:literal, $reflectance:literal;)*) => {
        /// Material IDs, and the table the IDs index.
        pub mod materials {
            use super::{Material, Voxel};

            #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
            enum Id { $($name),* }
            $(pub const $name: Voxel = Id::$name as Voxel;)*

            pub const TABLE: &[Material] = &[
                $(Material { albedo: [$r, $g, $b], emission: $emission, reflectance: $reflectance }),*
            ];
        }
    };
}

materials! {
    AIR     = 0.0  0.0  0.0,  0.0, 0.0;
    GRASS   = 0.16 0.33 0.06, 0.0, 0.0;
    DIRT    = 0.25 0.14 0.07, 0.0, 0.0;
    STONE   = 0.32 0.31 0.30, 0.0, 0.0;
    SNOW    = 0.80 0.84 0.90, 0.0, 0.0;
    SAND    = 0.62 0.50 0.30, 0.0, 0.0;
    WATER   = 0.03 0.14 0.22, 0.0, 0.03;
    WOOD    = 0.20 0.11 0.05, 0.0, 0.0;
    LEAVES  = 0.10 0.26 0.04, 0.0, 0.0;
    FOREST  = 0.045 0.125 0.02, 0.0, 0.0;
    BLOSSOM = 0.75 0.28 0.36, 0.0, 0.0;
    FLOWER  = 0.85 0.65 0.10, 0.0, 0.0;
    CRYSTAL = 0.15 0.65 1.00, 7.0, 0.0;
    LAVA    = 1.00 0.22 0.02, 4.5, 0.0;
}
