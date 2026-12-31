//! The shape of the land: seas, coasts, plains, hills, mountains, rivers and lakes.
//!
//! Everything here is in meters, and the sea is at height 0. Maps that change slowly over the land
//! are worked out on a coarse grid and blended in between, see [`Slow`]. The rest is worked out
//! for every column of voxels, see [`Land::surface`].
//!
//! Mountains rise from their foot in ridges, see [`Land::ridges`]. Their sides are too steep to walk
//! up: walls of rock, one above the other, with ledges in between, see [`Land::mountain`]. Here and
//! there the walls give way to a slope, which is where one gets up.

use crate::noise::Octaves;
use brick_core::Config;
use brick_core::math::{hash, smoothstep};

/// Where it is colder than this, snow lies and water is frozen.
pub const FROST: f32 = -0.78;
/// It gets colder with height from here on, in meters.
pub const COOLS_FROM: f32 = 11.0;

/// How the land is shaped. Factors are 1 for normal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landform {
    /// Size of everything below at once, heights included.
    pub land_size: f32,
    /// Size of land masses and seas.
    pub continent_size: f32,
    /// Share of the world under the sea, from 0 to 1.
    pub ocean: f32,
    /// Height of land away from mountains and hills.
    pub land_height: f32,
    /// How winding coasts, mountain ranges and rivers are.
    pub warp: f32,
    /// Height of the highest mountains, in meters.
    pub mountain_height: f32,
    /// Share of the land with mountains, from 0 to 1.
    pub mountain_share: f32,
    /// How wide mountains are, and how far apart their peaks.
    pub mountain_size: f32,
    /// From round mountains that one can walk up at 0 to walls of rock at 1.
    pub steepness: f32,
    /// Crags at the top of mountains.
    pub peaks: f32,
    pub hill_height: f32,
    pub hill_size: f32,
    /// Share of the lowland without hills, from 0 to 1.
    pub plains: f32,
    /// Height of cliffs in the lowland, which rise steeply on one side and sink gently on the other.
    pub cliffs: f32,
    /// Height of mesas, where biomes have them.
    pub mesas: f32,
    /// How wide and gentle valleys around rivers are.
    pub valleys: f32,
    /// Small bumps in the ground.
    pub bumps: f32,
    /// How many rivers there are.
    pub rivers: f32,
    pub river_width: f32,
    pub river_depth: f32,
    /// How much rivers wind.
    pub meanders: f32,
    pub lakes: f32,
    /// How wide and flat beaches and shallows by the sea are.
    pub beaches: f32,
    pub sea_depth: f32,
    /// Slopes steeper than this are bare rock, in degrees.
    pub rock_slope: f32,
    /// Height above which snow lies, in meters, where it is neither warm nor cold.
    pub snow_line: f32,
    /// Height of dunes, where biomes have them.
    pub dunes: f32,
    /// Heights of pillars of rock, of land between gorges, of round hills, and of columns in the ground,
    /// where biomes have them.
    pub towers: f32,
    pub canyons: f32,
    pub domes: f32,
    pub columns: f32,
    /// How soon weird land begins.
    pub weirdness: f32,
}

impl From<&Config> for Landform {
    fn from(config: &Config) -> Self {
        Self {
            land_size: config.land_size,
            continent_size: config.continent_size,
            ocean: config.ocean,
            land_height: config.land_height,
            warp: config.warp,
            mountain_height: config.mountain_height,
            mountain_share: config.mountain_share,
            mountain_size: config.mountain_size,
            steepness: config.steepness,
            peaks: config.peaks,
            hill_height: config.hill_height,
            hill_size: config.hill_size,
            plains: config.plains,
            cliffs: config.cliffs,
            mesas: config.mesas,
            valleys: config.valleys,
            bumps: config.bumps,
            rivers: config.rivers,
            river_width: config.river_width,
            river_depth: config.river_depth,
            meanders: config.meanders,
            lakes: config.lakes,
            beaches: config.beaches,
            sea_depth: config.sea_depth,
            rock_slope: config.rock_slope,
            snow_line: config.snow_line,
            dunes: config.dunes,
            towers: config.rock_towers,
            canyons: config.gorges,
            domes: config.round_hills,
            columns: config.rock_columns,
            weirdness: config.weirdness,
        }
    }
}

impl Default for Landform {
    fn default() -> Self {
        Self::from(&Config::default())
    }
}

/// Sizes in meters, for shapes with all factors at 1.
mod size {
    /// Of continents and seas.
    pub const CONTINENT: f64 = 1500.0;
    /// Bends in everything.
    pub const WARP: f64 = 670.0;
    pub const WARP_REACH: f64 = 145.0;
    /// Of chains of mountains, and of the areas that have them.
    pub const CHAIN: f64 = 780.0;
    pub const RANGE: f64 = 1250.0;
    /// Of the largest single mountain.
    pub const MOUNTAIN: f64 = 150.0;
    /// Between places where mountains have walls and where they have slopes.
    pub const WALLS: f64 = 130.0;
    /// Of clefts and ribs in walls.
    pub const CLEFT: f64 = 36.0;
    /// Of crags at the top.
    pub const CRAG: f64 = 22.0;
    pub const HILL: f64 = 60.0;
    pub const HILLY: f64 = 450.0;
    pub const BUMP: f64 = 14.0;
    /// Between neighboring rivers, more or less.
    pub const RIVERS: f64 = 580.0;
    /// Rivers bend at each of these sizes, one after the other. A single move that is far for its
    /// size would fold the land over itself. Several small ones wind as much without that.
    pub const BENDS: [f64; 3] = [380.0, 210.0, 115.0];
    pub const BEND_REACH: f64 = 0.24;
    /// Rivers get wider and narrower over this distance.
    pub const STREAM: f64 = 140.0;
    pub const LAKES: f64 = 280.0;
    pub const CLIFF: f64 = 120.0;
    pub const MESA: f64 = 110.0;
    pub const DUNE: f64 = 19.0;
    /// Of the squares that hold one tower, one round hill or one column each.
    pub const TOWERS: [f64; 2] = [38.0, 21.0];
    pub const DOMES: [f64; 2] = [70.0, 31.0];
    pub const COLUMN: f64 = 2.6;
    /// Between neighboring gorges.
    pub const GORGE: f64 = 260.0;
    /// Weird land begins this far from the start of the world, and is as weird and as common as it gets
    /// after so much more.
    pub const WEIRD_FROM: f64 = 2500.0;
    /// Magic begins between these.
    pub const MAGIC_FROM: [f32; 2] = [1000.0, 2200.0];
    pub const WEIRD_GROWS: f64 = 8000.0;

    /// The mean of an octave of ridges.
    pub const USUAL_RIDGE: f32 = 0.8;

    /// Heights.
    pub const INLAND: f32 = 4.6;
    /// Far from the sea, land rises by so much more.
    pub const HIGHLAND: f32 = 12.0;
    pub const SEA: f32 = 11.0;
    pub const HILLS: f32 = 5.2;
    pub const BUMPS: f32 = 0.14;
    pub const DUNES: f32 = 1.8;
    pub const CLIFFS: f32 = 4.8;
    pub const MESAS: f32 = 7.4;
    /// Between the ledges in walls of rock, and between the walls themselves, as a share of the height
    /// of the mountains.
    pub const LEDGE: f32 = 4.2;
    pub const WALL: f32 = 0.27;
    /// How far ribs stand out from a wall, as a share of the size of clefts, and how much of the noise
    /// behind them makes one block.
    pub const RIB: f32 = 0.25;
    pub const BLOCK: f32 = 0.17;
    pub const TOWER: f32 = 30.0;
    pub const PLATEAU: f32 = 17.0;
    pub const COLUMNS: f32 = 1.5;
    pub const LAKE: f32 = 2.4;
    /// Rivers: half the width of the water, and the depth.
    pub const RIVER: f32 = 2.6;
    pub const RIVER_DEPTH: f32 = 1.2;
    /// Further away than the sides of any valley reach.
    pub const RIVER_END: f32 = 60.0;
    /// Banks rise this steeply from the water to this height, and the sides of the valley from
    /// there.
    pub const BANK_SLOPE: f32 = 0.4;
    pub const BANK: f32 = 0.35;
    /// Steepest slope of the sides of a valley, at the factor 1.
    pub const VALLEY_SLOPE: f32 = 0.6;
    pub const BEACH: f32 = 0.8;
    /// Mountains begin this far from the middle of a river, and rise to their full height up to there,
    /// as a share of that height.
    pub const ASIDE: [f32; 2] = [0.1, 1.15];
}

/// Maps that change slowly from place to place. Blending between points where they are worked
/// out gives nearly the same as working them out everywhere.
#[derive(Clone, Copy, Debug, Default)]
pub struct Slow {
    /// How far inland: the coast is at 0, the sea below and land above. Goes to about ±1.
    pub inland: f32,
    /// Height of the mountains here, in meters.
    pub mountains: f32,
    /// How fast that changes along x and z, per meter.
    pub tilt: [f32; 2],
    /// Rivers run where this noise is 0. It comes with how fast it changes along x and z, per meter.
    pub river: [f32; 3],
    /// So many meters are added to the distance to rivers, where they end.
    pub river_end: f32,
    /// How wide a river here would be, from 0 to 1.
    pub stream: f32,
    /// From 0 on land to 1 in a lake.
    pub lake: f32,
    /// Height of hills, and of dunes, in meters.
    pub hills: f32,
    pub dunes: f32,
    /// Height of cliffs, and of mesas, in meters.
    pub cliffs: f32,
    pub mesas: f32,
    /// How much of the land can have mesas, from 0 to 1. Where it is less, there are fewer and smaller
    /// ones, but not lower ones: those would be steps in the ground without a reason.
    pub mesa_share: f32,
    /// As in [`Landform`].
    pub towers: f32,
    pub canyons: f32,
    pub domes: f32,
    pub columns: f32,
    /// How much of their walls has ledges, from 0 to 1. Biomes set this.
    pub terraces: f32,
    pub temperature: f32,
    pub moisture: f32,
    pub magic: f32,
    /// The same as `magic`, but changing over a longer distance.
    pub soft_magic: f32,
    /// As in [`crate::Climate`].
    pub weirdness: f32,
    /// Caves are open to the surface where this is above 0.
    pub entrance: f32,
}

impl Slow {
    pub fn mix(a: &Self, b: &Self, t: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * t;
        Self {
            inland: mix(a.inland, b.inland),
            mountains: mix(a.mountains, b.mountains),
            tilt: std::array::from_fn(|i| mix(a.tilt[i], b.tilt[i])),
            river: std::array::from_fn(|i| mix(a.river[i], b.river[i])),
            river_end: mix(a.river_end, b.river_end),
            stream: mix(a.stream, b.stream),
            lake: mix(a.lake, b.lake),
            hills: mix(a.hills, b.hills),
            dunes: mix(a.dunes, b.dunes),
            cliffs: mix(a.cliffs, b.cliffs),
            mesas: mix(a.mesas, b.mesas),
            mesa_share: mix(a.mesa_share, b.mesa_share),
            towers: mix(a.towers, b.towers),
            canyons: mix(a.canyons, b.canyons),
            domes: mix(a.domes, b.domes),
            columns: mix(a.columns, b.columns),
            terraces: mix(a.terraces, b.terraces),
            temperature: mix(a.temperature, b.temperature),
            moisture: mix(a.moisture, b.moisture),
            magic: mix(a.magic, b.magic),
            soft_magic: mix(a.soft_magic, b.soft_magic),
            weirdness: mix(a.weirdness, b.weirdness),
            entrance: mix(a.entrance, b.entrance),
        }
    }

    /// Distance to the middle of the nearest river, in meters, if there are rivers.
    pub fn river_distance(&self) -> f32 {
        let [value, dx, dz] = self.river;
        value.abs() / dx.hypot(dz).max(1e-7) + self.river_end
    }
}

/// A place, moved by noise so that lines on the maps wind, and how the move stretches the land
/// around it. The stretch is needed to know how fast maps change at the place itself.
struct Warped {
    at: [f64; 2],
    /// Rows are the change of the moved place along x and z.
    stretch: [[f32; 2]; 2],
}

impl Warped {
    fn new(x: f64, z: f64) -> Self {
        Self {
            at: [x, z],
            stretch: [[1.0, 0.0], [0.0, 1.0]],
        }
    }

    /// Moves the place further, by `reach` times the noise.
    fn by(&self, noise: &[Octaves; 2], reach: f64) -> Self {
        let [x, z] = self.at;
        let [u, v] = noise.map(|n| n.sum(x, z, 0.0));
        let r = reach as f32;
        let s = &self.stretch;
        // The chain rule: the new place changes with the old one, which changes with the world.
        let through = |row: usize| [u[1 + row] * r, v[1 + row] * r];
        let [ux, vx] = through(0);
        let [uz, vz] = through(1);
        let local = [[1.0 + ux, vx], [uz, 1.0 + vz]];
        Self {
            at: [x + f64::from(u[0]) * reach, z + f64::from(v[0]) * reach],
            stretch: std::array::from_fn(|row| {
                std::array::from_fn(|col| s[row][0] * local[0][col] + s[row][1] * local[1][col])
            }),
        }
    }

    /// How fast a map at the moved place changes along x and z of the world.
    fn slope(&self, [dx, dz]: [f32; 2]) -> [f32; 2] {
        let s = &self.stretch;
        [s[0][0] * dx + s[0][1] * dz, s[1][0] * dx + s[1][1] * dz]
    }

    /// How much the move squeezes the land: 1 where it keeps sizes, 0 or less where it folds the
    /// land over itself.
    fn squeeze(&self) -> f32 {
        let s = &self.stretch;
        s[0][0] * s[1][1] - s[0][1] * s[1][0]
    }
}

/// Everything that does not change while a world exists.
pub struct Land {
    seed: u32,
    shape: Landform,
    /// Meters in the world per meter here.
    scale: f32,
    warp: [Octaves; 2],
    warp_reach: f64,
    continent: Octaves,
    /// Added to the continent map, so that the wanted share of it is below 0.
    continent_offset: f32,
    chains: Octaves,
    ranges: Octaves,
    /// Mountains start to rise where their map is above the first, and are at their full height
    /// above the second.
    mountain_threshold: [f32; 2],
    mountain: Octaves,
    walls: Octaves,
    clefts: Octaves,
    /// What the sum of the octaves of mountains is in valleys and on the highest peaks.
    mountain_range: [f32; 2],
    crags: Octaves,
    hilly: Octaves,
    /// Hills rise where their map is above this.
    hill_threshold: f32,
    hills: Octaves,
    bumps: Octaves,
    dunes: Octaves,
    cliffs: Octaves,
    mesas: Octaves,
    gorges: Octaves,
    rivers: Option<Octaves>,
    bends: [[Octaves; 2]; 3],
    streams: Octaves,
    lakes: Octaves,
    climate: [Octaves; 3],
    weirdness: Octaves,
    /// Meters per unit of temperature, higher up.
    lapse: f32,
}

impl Land {
    pub fn new(seed: u32, shape: Landform, biome_size: f32) -> Self {
        let octaves = |salt: u32, wavelength: f64, count: u32, gain: f32| Octaves {
            seed: seed ^ salt,
            wavelength,
            count,
            gain,
        };
        let size = |s: f32| f64::from(s.max(0.05));
        let continent = size(shape.continent_size);
        let mountain = size(shape.mountain_size);
        let biome = size(biome_size);
        let mut land = Self {
            seed,
            shape,
            scale: shape.land_size.max(0.05),
            warp: [
                octaves(0x3A7C, size::WARP * continent.sqrt(), 3, 0.45),
                octaves(0x9E1B, size::WARP * continent.sqrt(), 3, 0.45),
            ],
            warp_reach: size::WARP_REACH * continent.sqrt() * f64::from(shape.warp.max(0.0)),
            continent: octaves(0xC047, size::CONTINENT * continent, 5, 0.5),
            continent_offset: 0.0,
            chains: octaves(0x51D6, size::CHAIN * mountain, 2, 0.35),
            ranges: octaves(0x9EA4, size::RANGE * mountain.sqrt(), 2, 0.5),
            mountain_threshold: [f32::INFINITY; 2],
            mountain: octaves(0x6C1F, size::MOUNTAIN * mountain, 6, 0.5),
            walls: octaves(0x3A11, size::WALLS * mountain, 2, 0.5),
            clefts: octaves(0xC1EF, size::CLEFT * mountain.sqrt(), 4, 0.5),
            mountain_range: [0.0, 1.0],
            crags: octaves(0xC4A6, size::CRAG * mountain.sqrt(), 2, 0.35),
            hilly: octaves(0x4111, size::HILLY, 2, 0.5),
            hill_threshold: 0.0,
            hills: octaves(0x4E11, size::HILL * size(shape.hill_size), 4, 0.5),
            bumps: octaves(0xB0B5, size::BUMP, 2, 0.5),
            dunes: octaves(0xD07E, size::DUNE, 2, 0.3),
            cliffs: octaves(0xC11F, size::CLIFF, 5, 0.45),
            mesas: octaves(0x3E5A, size::MESA, 5, 0.45),
            gorges: octaves(0x60C6, size::GORGE, 3, 0.4),
            rivers: (shape.rivers > 0.01)
                .then(|| octaves(0x7171, size::RIVERS / f64::from(shape.rivers), 1, 0.4)),
            bends: std::array::from_fn(|i| {
                [0x3E4B, 0x5C2D].map(|salt| octaves(salt + i as u32, size::BENDS[i], 1, 0.5))
            }),
            streams: octaves(0x5743, size::STREAM, 2, 0.5),
            lakes: octaves(0x1A4E, size::LAKES, 2, 0.45),
            // Biomes are about as big as these waves. At half the length the land was cut into
            // patches of some tens of meters, which looked like noise.
            climate: [
                octaves(0x7E39, 2200.0 * biome, 2, 0.5),
                octaves(0x4D01, 2600.0 * biome, 2, 0.5),
                octaves(0x3A61, 3200.0 * biome, 2, 0.5),
            ],
            weirdness: octaves(0x57A6, 4600.0 * biome, 2, 0.35),
            lapse: (shape.snow_line - COOLS_FROM).max(1.0) / -FROST,
        };
        land.calibrate();
        land
    }

    /// Meters per unit of temperature. Above [`COOLS_FROM`], it gets colder by one for each of them.
    pub fn lapse(&self) -> f32 {
        self.lapse
    }

    /// Finds thresholds that give the shares of sea, mountains and plains that the shape asks for,
    /// by looking at many places far apart.
    fn calibrate(&mut self) {
        const SIDE: i32 = 56;
        let spacing = self.continent.wavelength * 0.413;
        let mut continents = Vec::new();
        let mut places = Vec::new();
        for i in 0..SIDE * SIDE {
            let [x, z] = [i % SIDE, i / SIDE].map(|c| f64::from(c - SIDE / 2) * spacing);
            let warped = Warped::new(x, z).by(&self.warp, self.warp_reach);
            continents.push(self.continent.sum(warped.at[0], warped.at[1], 0.0)[0]);
            places.push(warped);
        }
        let quantile = |values: &mut Vec<f32>, share: f32| {
            values.sort_by(f32::total_cmp);
            let i = (share.clamp(0.0, 1.0) * values.len() as f32) as usize;
            values.get(i).copied().unwrap_or(f32::INFINITY)
        };
        let mut sorted = continents.clone();
        self.continent_offset = -quantile(&mut sorted, self.shape.ocean);
        // Only the land counts for the rest.
        let land = places
            .iter()
            .zip(&continents)
            .filter(|(_, c)| **c + self.continent_offset > 0.05);
        let (mut mountains, mut hills): (Vec<f32>, Vec<f32>) = land
            .map(|(place, _)| {
                let [x, z] = place.at;
                (self.mountain_map(x, z)[0], self.hilly.sum(x, z, 0.0)[0])
            })
            .unzip();
        let share = self.shape.mountain_share;
        if share > 0.0 {
            // More than asked for, as rivers and the valleys between ridges take some of it.
            let start = quantile(&mut mountains, 1.0 - share * 1.8);
            let full = quantile(&mut mountains, 1.0 - share * 1.3);
            self.mountain_threshold = [start, full.max(start + 0.05)];
        }
        self.hill_threshold = quantile(&mut hills, self.shape.plains);
        // Whatever the ridges and erosion, valleys are at 0 and the highest peaks at 1.
        let mut shapes: Vec<f32> = (0..2500)
            .map(|i| {
                let [x, z] =
                    [i % 50, i / 50].map(|c| f64::from(c) * self.mountain.wavelength * 0.29);
                self.ridge_sum(x, z, 0.0)[0]
            })
            .collect();
        self.mountain_range = [quantile(&mut shapes, 0.03), quantile(&mut shapes, 0.995)];
    }

    /// Where mountains are: along lines in a noise, where another one allows them. Comes with how fast
    /// it changes along x and z.
    fn mountain_map(&self, x: f64, z: f64) -> [f32; 3] {
        let chain = self.chains.sum(x, z, 0.0);
        let range = self.ranges.sum(x, z, 0.0);
        // The crest is round: √(n² + k²) instead of |n|. A sharp one was a straight line in the land.
        let length = (chain[0] * chain[0] + 0.06 * 0.06).sqrt();
        let away = -chain[0] / length * 1.6 * 0.55;
        [
            0.55 - length * 1.6 * 0.55 + range[0] * 0.8,
            chain[1] * away + range[1] * 0.8,
            chain[2] * away + range[2] * 0.8,
        ]
    }

    /// The maps at a place.
    pub fn slow(&self, x: f64, z: f64) -> Slow {
        let shape = &self.shape;
        let [x, z] = [x, z].map(|c| c / f64::from(self.scale));
        let warped = Warped::new(x, z).by(&self.warp, self.warp_reach);
        let [wx, wz] = warped.at;
        let inland = self.continent.sum(wx, wz, 0.0)[0] + self.continent_offset;

        let [map, map_x, map_z] = self.mountain_map(wx, wz);
        let [start, full] = self.mountain_threshold;
        // Without mountains, both are infinite.
        let (mut rise, mut tilt) = if start.is_finite() {
            let (rise, change) = smooth_rise(start, full, map);
            (rise, warped.slope([map_x, map_z]).map(|d| d * change))
        } else {
            (0.0, [0.0; 2])
        };
        let highest = shape.mountain_height.max(0.0);
        let hilly = self.hilly.sum(wx, wz, 0.0)[0];
        let hilly = smoothstep(
            self.hill_threshold - 0.08,
            self.hill_threshold + 0.22,
            hilly,
        );
        // Hills gather at the foot of mountains, too.
        let foothills = smoothstep(0.0, 0.5, rise);
        // Together, without the edge that the larger of both has where they change places.
        let hills = (hilly + foothills - hilly * foothills) * (1.0 - 0.7 * rise);
        let hills = size::HILLS * shape.hill_height.max(0.0) * hills;

        let mut river = [0.0, 0.0, 1.0];
        let mut river_end = 0.0;
        let mut stream = 0.0;
        if let Some(rivers) = &self.rivers {
            let place = self.bend(warped);
            let [value, dx, dz] = rivers.sum(place.at[0], place.at[1], 0.0);
            // Where the moves fold the land over itself, a river would show up several times, as
            // pieces of rings. It ends there instead, by seeming further away. That has to be added to
            // the distance: a factor makes rivers narrow, until they are cracks as deep as before.
            river_end = size::RIVER_END * smoothstep(0.3, 0.08, place.squeeze());
            let [dx, dz] = place.slope([dx, dz]);
            river = [value, dx, dz];
            stream = 0.5 + 0.5 * self.streams.sum(wx, wz, 0.0)[0] * 1.4;
            // Rivers run in valleys between mountains, instead of cutting through them.
            // The noise says how far away they are, more or less. Where there are many rivers, the
            // valleys get narrower, or there would be no room for mountains.
            let per_meter = 1.9 / rivers.wavelength as f32;
            let [from, to] = size::ASIDE.map(|share| share * highest * shape.valleys.max(0.05));
            let to = (to * per_meter).clamp(0.02, 0.36);
            let (share, change) = smooth_rise((from * per_meter).min(0.2 * to), to, value.abs());
            let change = change * value.signum() * rise;
            tilt = [tilt[0] * share + dx * change, tilt[1] * share + dz * change];
            rise *= share;
        }
        let coast = smoothstep(-0.08, 0.22, inland);
        let mountains = highest * rise * coast;
        let tilt = tilt.map(|d| d * highest * coast);

        let mut ground = inland;
        let lake = if shape.lakes > 0.0 {
            let map = self.lakes.sum(wx, wz, 0.0)[0];
            let threshold = 0.6 - 0.13 * shape.lakes;
            // Land sinks towards lakes, or their banks would be walls where the land is high.
            let basin = smoothstep(threshold - 0.4, threshold - 0.02, map);
            let above = inland - 0.16;
            ground -= 0.5 * (above + (above * above + 0.0016).sqrt()) * basin;
            smoothstep(threshold, threshold + 0.16, map)
                * smoothstep(0.02, 0.12, inland)
                * smoothstep(14.0, 4.0, mountains)
        } else {
            0.0
        };

        // Noise rarely gets past 0.6. Stretch it to about -1 to 1.
        let [temperature, moisture, magic] = self.climate.map(|map| map.sum(wx, wz, 0.0)[0] * 1.7);
        // Nor does the world begin next to magic.
        let away = (x.hypot(z) * f64::from(self.scale)) as f32;
        let magic = magic - 1.6 * smoothstep(size::MAGIC_FROM[1], size::MAGIC_FROM[0], away);
        Slow {
            inland: ground,
            mountains,
            tilt,
            river,
            river_end,
            stream: stream.clamp(0.0, 1.0),
            lake,
            hills,
            dunes: size::DUNES * shape.dunes.max(0.0),
            // Not where the land sinks into the sea, or beaches would end at walls.
            cliffs: size::CLIFFS * shape.cliffs.max(0.0) * smoothstep(0.03, 0.14, inland),
            mesas: size::MESAS * shape.mesas.max(0.0),
            mesa_share: smoothstep(0.03, 0.14, inland),
            towers: shape.towers.max(0.0),
            canyons: shape.canyons.max(0.0),
            domes: shape.domes.max(0.0),
            columns: shape.columns.max(0.0),
            terraces: 0.0,
            temperature,
            moisture,
            magic: smoothstep(0.34, 0.46, magic),
            soft_magic: smoothstep(0.1, 0.7, magic),
            weirdness: self.weirdness_at([x, z], [wx, wz]),
            entrance: 0.0,
        }
    }

    /// The maps for a place some meters away from the one they were made for. Only mountains and valleys
    /// change fast enough to matter.
    pub fn moved(&self, slow: &Slow, by: [f32; 2]) -> Slow {
        let [x, z] = by.map(|c| c / self.scale);
        let rise = slow.tilt[0] * x + slow.tilt[1] * z;
        let [river, dx, dz] = slow.river;
        Slow {
            mountains: (slow.mountains + rise).max(0.0),
            river: [river + dx * x + dz * z, dx, dz],
            ..*slow
        }
    }

    /// Around the start, all land is usual. Further out, there are islands of weird land, rare at first,
    /// and the further away, the weirder they can get. That is in their middle.
    fn weirdness_at(&self, [x, z]: [f64; 2], warped: [f64; 2]) -> f32 {
        let sooner = f64::from(self.scale) * f64::from(self.shape.weirdness.max(0.0));
        let away = (x.hypot(z) * sooner / size::WEIRD_FROM) as f32;
        if away <= 1.0 {
            return -1.0;
        }
        let far = ((away - 1.0) * (size::WEIRD_FROM / size::WEIRD_GROWS) as f32).min(1.2);
        let map = self.weirdness.sum(warped[0], warped[1], 0.0)[0] + 0.04 * far;
        let island = smoothstep(0.17, 0.45, map);
        if island <= 0.0 {
            return -1.0;
        }
        // Not all islands get as weird as they could, or there would be only one kind of them far out.
        let [x, z] = warped.map(|c| c * 0.45 + 70_000.0);
        let kind = 0.45 + 0.55 * smoothstep(-0.2, 0.2, self.weirdness.sum(x, z, 0.0)[0]);
        // Weird land begins a little above 0.25. That is where this starts, too.
        let most = 0.25 + 0.75 * far * kind;
        (island * (most + 1.0) - 1.0).min(1.0)
    }

    /// Height of the ground without rivers, lakes and beaches, which do not depend on it.
    fn base(&self, inland: f32) -> f32 {
        if inland >= 0.0 {
            let near = size::INLAND * inland / (inland + 0.25);
            let far = size::HIGHLAND * smoothstep(0.12, 0.75, inland);
            (near + far) * self.shape.land_height.max(0.0)
        } else {
            -size::SEA * self.shape.sea_depth.max(0.0) * (1.0 - (inland * 4.0).exp())
        }
    }

    /// From 0 in valleys to 1 on the highest peaks, and how fast that changes along x and z, per meter.
    fn ridges(&self, x: f64, z: f64, detail: f64) -> [f32; 3] {
        let [low, high] = self.mountain_range;
        let [sum, dx, dz] = self.ridge_sum(x, z, detail);
        let size = high - low;
        // Bent into the range instead of cut off, or flat spots would have a sharp edge.
        let (above_low, bend_low) = above_zero((sum - low) / size);
        let (below_high, bend_high) = above_zero(1.0 - above_low);
        let bend = bend_low * bend_high / size;
        [1.0 - below_high, dx * bend, dz * bend]
    }

    /// Octaves of noise with a crest where each of them is 0. Finer ones only show near the crests of
    /// the coarser ones, so that ridges are rough and valleys are not.
    fn ridge_sum(&self, x: f64, z: f64, detail: f64) -> [f32; 3] {
        // Round crests are √(n² + k²) instead of |n|.
        let round = 0.03 + 0.4 * (1.0 - self.shape.steepness.clamp(0.0, 1.0));
        let mut sum = 0.0;
        let mut change = [0.0f32; 2];
        let mut weight = 1.0;
        let mut seen = 0;
        self.mountain.each(x, z, detail, |octave| {
            let n = octave.value;
            let (value, along) = if seen == 0 {
                // The largest has peaks, as its crests would run in rings.
                (0.5 + 0.5 * n, 0.5)
            } else {
                let length = (n * n + round * round).sqrt();
                (1.0 + round - length, -n / length)
            };
            let strength = octave.strength * weight;
            sum += value * strength;
            change[0] += octave.slope[0] * along * strength;
            change[1] += octave.slope[1] * along * strength;
            if seen > 0 {
                weight *= (value * 1.4).clamp(0.2, 1.0);
            }
            seen += 1;
        });
        // What is left out counts as usual ground, or mountains would be lower far away.
        for octave in seen..self.mountain.count {
            let usual = if octave == 0 { 0.5 } else { size::USUAL_RIDGE };
            sum += usual * weight * self.mountain.gain.powi(octave as i32);
        }
        [sum, change[0], change[1]]
    }

    /// Height of the mountains at a place, in meters.
    fn mountain(&self, slow: &Slow, x: f64, z: f64, detail: f64) -> f32 {
        let shape = &self.shape;
        let highest = shape.mountain_height;
        let rise = slow.mountains / highest;
        let [ridge, dx, dz] = self.ridges(x, z, detail);
        // Ridges reach further out into the plain than the valleys between them. The foot is
        // rounded off.
        let foot = |above: f32| 0.5 * (above + (above * above + 0.006).sqrt());
        let valley = -0.95 * (1.0 - ridge);
        // Without what the rounding leaves where mountains begin, or they would begin with a step.
        let above = foot(rise + valley) - foot(valley);
        let along = |ridge: f32, tilt: f32| ridge * 0.95 * highest + tilt;
        let slope = along(dx, slow.tilt[0]).hypot(along(dz, slow.tilt[1]));
        let mut height = above * highest;

        // Rock grows out of the foot, which is as smooth as the land around it.
        let steepness = shape.steepness.clamp(0.0, 1.0) * smoothstep(0.5, 3.0, height);
        if steepness > 0.0 {
            // Rock breaks into blocks with corners. Moving them sideways makes ribs and clefts, which
            // show more the steeper it is.
            let clefts = self.clefts.sum(x, z, detail)[0];
            let block = terrace(clefts, size::BLOCK, 0.8, 1.0).0;
            let ribs = 0.7 * block + 0.3 * clefts;
            let reach = size::RIB * self.clefts.wavelength as f32 * steepness;
            height += ribs * slope.min(2.0) * reach * smoothstep(0.0, 8.0, height);
            // Walls are not everywhere, or there would be no way up. They start and end at other heights
            // elsewhere, and are nowhere even.
            let walls = self.walls.sum(x, z, detail)[0];
            let wall = size::WALL * highest;
            let share = smoothstep(-0.3, 0.1, walls) * smoothstep(0.0, 0.5 * wall, height);
            let shift = (walls * 1.6 + clefts * 0.3) * wall;
            let (walled, steeper) = terrace(height + shift, wall, 0.62, share * steepness);
            height = walled - shift;
            // Ledges, level along each block, in some places more than in others.
            let ledge = size::LEDGE;
            if detail < f64::from(ledge) {
                let grain = self.bumps.sum(x * 0.7, z * 0.7, detail)[0];
                let steep = smoothstep(0.7, 1.3, slope * steeper)
                    * smoothstep(-0.6, -0.1, grain + slow.terraces);
                let shift = (block * 4.7 + grain * 0.4) * ledge;
                height = terrace(height + shift, ledge, 0.68, steep * steepness).0 - shift;
            }
        }
        if shape.peaks > 0.0 && above > 0.5 {
            let crags = self.crags.sum(x, z, detail)[0];
            let spikes = (1.0 - crags.abs() * 1.6).max(0.0);
            let top = smoothstep(0.5, 0.9, above);
            height += spikes * spikes * top * highest * 0.1 * shape.peaks;
        }
        height
    }

    /// Height of the ground at a place, in meters. Features smaller than `detail` are left out.
    pub fn surface(&self, slow: &Slow, x: f64, z: f64, detail: f64) -> f32 {
        self.finish(slow, self.rough(slow, x, z, detail))
    }

    /// The part of [`Land::surface`] that takes time: mountains, hills and bumps. It changes
    /// smoothly enough to be blended between points about a third of a meter apart, or one voxel
    /// where those are wider.
    pub fn rough(&self, slow: &Slow, x: f64, z: f64, detail: f64) -> f32 {
        let shape = &self.shape;
        let [x, z, detail] = [x, z, detail].map(|c| c / f64::from(self.scale));
        let mut raised = 0.0;
        if slow.mountains > 0.0 {
            raised += self.mountain(slow, x, z, detail);
        }
        let mut rolling = 0.0;
        if slow.hills > 0.0 || slow.cliffs > 0.0 {
            rolling = smoothstep(-0.55, 0.55, self.hills.sum(x, z, detail)[0]);
            raised += slow.hills * rolling;
        }
        if slow.cliffs > 0.0 {
            // Steep where the noise gets above 0, and gently down again further on. Hills decide
            // where along the line the cliff is high, so that it starts and ends somewhere.
            let line = self.cliffs.sum(x, z, detail)[0];
            let ledges = smoothstep(0.0, 0.012, line) * 0.6 + smoothstep(0.022, 0.032, line) * 0.4;
            let cliff = ledges * smoothstep(0.5, 0.05, line);
            raised += slow.cliffs * cliff * smoothstep(0.5, 0.66, rolling);
        }
        if slow.mesas > 0.0 && slow.mesa_share > 0.0 {
            // Two storeys with flat tops.
            let mesa = self.mesas.sum(x, z, detail)[0] - 0.9 * (1.0 - slow.mesa_share);
            let storeys = smoothstep(0.16, 0.185, mesa) * 0.6 + smoothstep(0.31, 0.335, mesa) * 0.4;
            raised += slow.mesas * storeys;
        }
        if slow.weirdness > 0.0 {
            raised += self.weird_forms(slow, [x, z], detail);
        }
        let mut height = self.base(slow.inland) + raised;
        if shape.bumps > 0.0 {
            height += self.bumps.sum(x, z, detail)[0] * size::BUMPS * shape.bumps;
        }
        if slow.dunes > 0.01 && detail < size::DUNE {
            // Long dunes across the wind.
            let wind = self.dunes.sum(x + z * 0.4, z * 0.45, detail)[0];
            // Crests are rounded, or they would be steep enough to be bare rock.
            let away = (wind * wind + 0.02).sqrt() * 1.6;
            height += smoothstep(1.0, 0.1, away) * slow.dunes;
        }
        height
    }

    /// What there is only in weird lands.
    fn weird_forms(&self, slow: &Slow, [x, z]: [f64; 2], detail: f64) -> f32 {
        // Not where the land sinks into the sea.
        let inland = smoothstep(0.02, 0.16, slow.inland);
        if inland <= 0.0 {
            return 0.0;
        }
        // Rivers have room on both sides, instead of cutting through whatever stands there.
        let dry = if self.rivers.is_some() {
            smoothstep(12.0, 48.0, slow.river_distance()) * (1.0 - slow.lake)
        } else {
            1.0
        };
        let mut raised = 0.0;
        if slow.canyons > 0.02 {
            // Walls are never straight, and rubble lies at their foot.
            let rough = self.crags.sum(x, z, detail)[0] * 0.016;
            let line = self.gorges.sum(x, z, detail)[0].abs() + rough;
            // Three steps down, with ledges between them.
            let wall = smoothstep(0.02, 0.075, line) * 0.22
                + smoothstep(0.075, 0.09, line) * 0.40
                + smoothstep(0.13, 0.15, line) * 0.38;
            raised += size::PLATEAU * slow.canyons * wall * (0.25 + 0.75 * dry);
        }
        if slow.domes > 0.02 && dry > 0.0 {
            raised += self.domes(x, z, detail) * slow.domes * dry;
        }
        if slow.towers > 0.02 && dry > 0.0 {
            raised += self.towers(x, z, detail) * slow.towers * dry;
        }
        if slow.columns > 0.02 && detail < size::COLUMN {
            raised += self.columns(x, z) * slow.columns;
        }
        raised * inland
    }

    /// Asks for the squares of a grid around a place. `add` gets how far away the thing in a square is,
    /// in meters, and three numbers from 0 to 1 that make it different from others.
    fn things(&self, salt: u32, cell: f64, [x, z]: [f64; 2], mut add: impl FnMut(f32, [f32; 3])) {
        let [cell_x, cell_z] = [x, z].map(|c| (c / cell).floor() as i32);
        for i in 0..9 {
            let [column, row] = [cell_x + i % 3 - 1, cell_z + i / 3 - 1];
            let h = hash(self.seed ^ salt, column, 0, row);
            let place = hash(h, 1, 0, 0);
            let part = |h: u32, shift: u32| (h >> shift & 0xFF) as f32 / 255.0;
            let middle = |c: i32, at: f32| (f64::from(c) + 0.2 + 0.6 * f64::from(at)) * cell;
            let away = (x - middle(column, part(place, 0))).hypot(z - middle(row, part(place, 8)));
            add(away as f32, [0, 8, 16].map(|shift| part(h, shift)));
        }
    }

    /// Pillars of rock that stand in groups. Water and wind have worked on them: their outline has
    /// clefts, their sides have ledges where something grows, and rubble lies around them.
    fn towers(&self, x: f64, z: f64, detail: f64) -> f32 {
        let group = self.hilly.sum(x, z, 0.0)[0];
        let clefts = self.crags.sum(x * 1.7, z * 1.7, detail)[0];
        let grain = self.bumps.sum(x * 2.3, z * 2.3, detail)[0];
        // Not the same as the clefts, or tops would be high where the outline reaches far.
        let top = self.hills.sum(x * 2.0, z * 2.0, detail)[0];
        let mut height = 0.0f32;
        for (salt, cell) in (0x70E2..).zip(size::TOWERS) {
            self.things(salt, cell, [x, z], |away, [is_there, wide, high]| {
                if is_there > 0.40 + group * 0.9 {
                    return;
                }
                let radius = cell as f32 * (0.15 + 0.17 * wide);
                let share = away / radius + clefts * 0.30 + grain * 0.10;
                if share > 1.9 {
                    return;
                }
                let tall = size::TOWER * (0.3 + 0.7 * high) * (cell / size::TOWERS[0]) as f32;
                // Three storeys, each with a ledge, the lowest one the widest.
                let storeys = smoothstep(1.12, 0.98, share) * 0.38
                    + smoothstep(0.90, 0.78, share) * 0.34
                    + smoothstep(0.66, 0.54, share) * 0.18;
                let rubble = smoothstep(1.9, 1.0, share) * 0.10;
                height = height.max(tall * (storeys + rubble) * (1.0 + 0.18 * top));
            });
        }
        height
    }

    /// Round, gentle hills that run into each other.
    fn domes(&self, x: f64, z: f64, detail: f64) -> f32 {
        let mut height = 0.0f32;
        let uneven = self.hills.sum(x, z, detail)[0] * 0.25;
        for (salt, cell) in (0xD03E..).zip(size::DOMES) {
            if cell * 0.4 < detail {
                break;
            }
            self.things(salt, cell, [x, z], |away, [is_there, wide, high]| {
                let radius = cell as f32 * (0.28 + 0.26 * wide);
                let share = away / radius + uneven;
                if is_there < 0.75 && share < 1.0 {
                    let bow = 1.0 - share.max(0.0) * share.max(0.0);
                    height += bow * bow * radius * (0.16 + 0.16 * high);
                }
            });
        }
        height
    }

    /// The height of the column that a place belongs to: the one whose middle is the closest.
    fn columns(&self, x: f64, z: f64) -> f32 {
        let (mut closest, mut height) = (f32::INFINITY, 0.0);
        self.things(0xBA5A, size::COLUMN, [x, z], |away, [_, _, high]| {
            if away < closest {
                (closest, height) = (away, high);
            }
        });
        let area = self.hills.sum(x, z, 0.0)[0];
        size::COLUMNS * height * smoothstep(-0.25, 0.35, area)
    }

    /// Adds lakes, rivers and beaches to the height from [`Land::rough`]. In meters.
    pub fn finish(&self, slow: &Slow, rough: f32) -> f32 {
        let mut height = rough;
        if slow.lake > 0.0 && height > -size::LAKE {
            height += (-size::LAKE - height) * slow.lake;
        }
        // Also out at sea: where hills rise from it, the river goes on through them.
        if self.rivers.is_some() {
            height = height.min(self.river_bed(slow, height));
        }
        // Only the sea has wide, flat beaches. Rivers and lakes have banks.
        let coast = self.coast(slow);
        if coast > 0.0 {
            height = self.beach(height, coast);
        }
        height * self.scale
    }

    /// From 1 at the coast of the sea to 0 some way inland.
    pub fn coast(&self, slow: &Slow) -> f32 {
        smoothstep(0.14, 0.04, slow.inland)
    }

    /// Moves a place so that straight lines wind like rivers.
    fn bend(&self, place: Warped) -> Warped {
        let reach = size::BEND_REACH * f64::from(self.shape.meanders.max(0.0));
        (self.bends.iter().zip(size::BENDS))
            .fold(place, |place, (noise, size)| place.by(noise, reach * size))
    }

    /// Half the width of the water of a river.
    fn river_half(&self, slow: &Slow) -> f32 {
        size::RIVER * self.shape.river_width.max(0.05) * (0.55 + 0.45 * slow.stream)
    }

    /// Height of the ground where rivers have cut into it, which is lower than `height`
    /// only close to them. Banks rise from the water, and then the sides of the valley, which
    /// get wider where the land is higher, so that they are never too steep.
    fn river_bed(&self, slow: &Slow, height: f32) -> f32 {
        let shape = &self.shape;
        let half = self.river_half(slow);
        let distance = slow.river_distance();
        if distance < half {
            let t = distance / half;
            return -size::RIVER_DEPTH * shape.river_depth * (1.0 - t * t);
        }
        let bank = ((distance - half) * size::BANK_SLOPE).min(size::BANK);
        let shore = half + size::BANK / size::BANK_SLOPE;
        let above = (height - size::BANK).max(0.0);
        let side = shape.valleys.max(0.05) * (above / size::VALLEY_SLOPE + 4.0);
        if distance > shore + side {
            return height;
        }
        // Steepest at the bank, and level where it meets the land.
        let t = ((distance - shore) / side).clamp(0.0, 1.0);
        bank + above * t * (2.0 - t)
    }

    /// Land just above the sea, and the sea just below it, gets flat, by a share of `coast`.
    fn beach(&self, height: f32, coast: f32) -> f32 {
        let width = size::BEACH * self.shape.beaches.max(0.0);
        if width <= 0.0 {
            return height;
        }
        let flat = if height >= 0.0 {
            height * smoothstep(0.0, width, height)
        } else {
            height * smoothstep(0.0, width * 0.6, -height)
        };
        height + (flat - height) * coast
    }

    /// Whether a place is on a river, rather than a lake, if it is under water.
    pub fn is_river(&self, slow: &Slow) -> bool {
        self.rivers.is_some() && slow.river_distance() < self.river_half(slow) * 1.5
    }
}

/// The same as [`smoothstep`], and how fast it changes.
fn smooth_rise(from: f32, to: f32, x: f32) -> (f32, f32) {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    (t * t * (3.0 - 2.0 * t), 6.0 * t * (1.0 - t) / (to - from))
}

/// The larger of 0 and `x`, but round where the two meet, and how fast it changes.
fn above_zero(x: f32) -> (f32, f32) {
    let length = (x * x + 0.004).sqrt();
    (0.5 * (x + length), 0.5 * (1.0 + x / length))
}

/// Steps of some height, level for the given share of their width and rising in the rest. On average,
/// the height stays the same. Also returns how much steeper the ground gets here.
fn terrace(height: f32, step: f32, level: f32, amount: f32) -> (f32, f32) {
    let steps = height / step + 0.5 * level;
    let floor = steps.floor();
    let t = ((steps - floor - level) / (1.0 - level)).max(0.0);
    let rise = t * t * (3.0 - 2.0 * t);
    let steeper = 6.0 * t * (1.0 - t) / (1.0 - level);
    (
        height + ((floor + rise) * step - height) * amount,
        1.0 + (steeper - 1.0) * amount,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warped_slopes_match_the_change_of_the_map() {
        let land = Land::new(5, Landform::default(), 1.0);
        let rivers = land.rivers.unwrap();
        let map = |x: f64, z: f64| {
            let warped = Warped::new(x, z).by(&land.warp, land.warp_reach);
            let bent = land.bend(warped);
            let [value, dx, dz] = rivers.sum(bent.at[0], bent.at[1], 0.0);
            (value, bent.slope([dx, dz]))
        };
        for i in 0..300 {
            let [x, z] = [f64::from(i) * 37.3 - 5000.0, f64::from(i) * -21.7 + 800.0];
            let (_, [dx, dz]) = map(x, z);
            // Meters are small against the smallest bends.
            let step = 0.25;
            let along_x = (map(x + step, z).0 - map(x - step, z).0) / (2.0 * step) as f32;
            let along_z = (map(x, z + step).0 - map(x, z - step).0) / (2.0 * step) as f32;
            let scale = dx.abs().max(dz.abs());
            assert!(
                (along_x - dx).abs() < scale * 0.03,
                "{along_x} instead of {dx}"
            );
            assert!(
                (along_z - dz).abs() < scale * 0.03,
                "{along_z} instead of {dz}"
            );
        }
    }

    #[test]
    fn the_tilt_of_mountains_matches_their_change() {
        for land_size in [1.0, 2.0] {
            let shape = Landform {
                land_size,
                ..Landform::default()
            };
            let land = Land::new(3, shape, 1.0);
            let mut off = Vec::new();
            for i in 0..20_000 {
                let [x, z] = [i % 141, i / 141].map(|c| f64::from(c) * 43.7 - 3000.0);
                let slow = land.slow(x, z);
                // Mountains sink towards the sea, which the tilt leaves out.
                if slow.inland < 0.25 || slow.mountains < 1.0 {
                    continue;
                }
                let by = [0.8, -0.6];
                let there = land.slow(x + f64::from(by[0]), z + f64::from(by[1]));
                off.push((land.moved(&slow, by).mountains - there.mountains).abs());
            }
            off.sort_by(f32::total_cmp);
            assert!(off.len() > 500, "only {} places in mountains", off.len());
            // Where the land is folded, it cannot be right.
            let most = off[off.len() * 95 / 100];
            assert!(most < 0.1, "{most} m off");
        }
    }

    #[test]
    fn mountains_are_as_high_far_away_as_close_by() {
        let land = Land::new(2, Landform::default(), 1.0);
        let mean = |detail: f64| {
            let heights = (0..20_000).filter_map(|i| {
                let [x, z] = [i % 141, i / 141].map(|c| f64::from(c) * 143.7 - 9000.0);
                let slow = land.slow(x, z);
                (slow.mountains > 40.0).then(|| land.mountain(&slow, x, z, detail))
            });
            let heights: Vec<f32> = heights.collect();
            heights.iter().sum::<f32>() / heights.len() as f32
        };
        let close = mean(0.0);
        for detail in [2.0, 10.0, 40.0, 100.0] {
            let far = mean(detail);
            assert!((far / close - 1.0).abs() < 0.05, "{far} instead of {close}");
        }
    }

    #[test]
    fn mountains_cover_the_share_that_the_shape_asks_for() {
        for asked in [0.1, 0.25, 0.4] {
            let shape = Landform {
                mountain_share: asked,
                ..Landform::default()
            };
            let land = Land::new(2, shape, 1.0);
            let (mut mountains, mut all) = (0, 0);
            for i in 0..20_000 {
                let [x, z] = [i % 141, i / 141].map(|c| f64::from(c) * 143.7 - 9000.0);
                let slow = land.slow(x, z);
                if slow.inland > 0.05 {
                    all += 1;
                    let is_high = slow.mountains > 0.05 && land.mountain(&slow, x, z, 0.0) > 6.0;
                    mountains += usize::from(is_high);
                }
            }
            let share = mountains as f32 / all as f32;
            assert!(
                (share / asked - 1.0).abs() < 0.3,
                "{share} instead of {asked}"
            );
        }
    }

    #[test]
    fn shares_are_what_the_shape_asks_for() {
        for ocean in [0.1, 0.3, 0.6] {
            let shape = Landform {
                ocean,
                ..Landform::default()
            };
            let land = Land::new(2, shape, 1.0);
            let wet = (0..4000)
                .filter(|i| {
                    let [x, z] = [i % 63, i / 63].map(|c| f64::from(c) * 997.0 - 30_000.0);
                    land.slow(x, z).inland < 0.0
                })
                .count() as f32
                / 4000.0;
            assert!((wet - ocean).abs() < 0.08, "{wet} instead of {ocean}");
        }
    }

    #[test]
    fn land_without_mountains_keeps_its_lakes() {
        let shape = Landform {
            mountain_share: 0.0,
            ..Landform::default()
        };
        let land = Land::new(2, shape, 1.0);
        let mut lakes = 0;
        for i in 0..4000 {
            let [x, z] = [i % 63, i / 63].map(|c| f64::from(c) * 997.0 - 30_000.0);
            let slow = land.slow(x, z);
            assert_eq!(slow.mountains, 0.0, "at {x} {z}");
            assert!(slow.lake.is_finite(), "{} at {x} {z}", slow.lake);
            lakes += usize::from(slow.lake > 0.0);
        }
        assert!(lakes > 0);
    }

    /// Land far away may look weird, but one has to be able to walk there. It once was full of
    /// smooth walls, with rivers that cut through them like a knife.
    #[test]
    fn weird_land_is_mostly_gentle() {
        let plain = Landform {
            mountain_share: 0.0,
            cliffs: 0.0,
            mesas: 0.0,
            towers: 0.0,
            canyons: 0.0,
            domes: 0.0,
            columns: 0.0,
            ..Landform::default()
        };
        for (name, shape) in [
            (
                "towers",
                Landform {
                    towers: 1.5,
                    ..plain
                },
            ),
            (
                "canyons",
                Landform {
                    canyons: 1.1,
                    ..plain
                },
            ),
            (
                "domes",
                Landform {
                    domes: 1.3,
                    ..plain
                },
            ),
            (
                "columns",
                Landform {
                    columns: 1.2,
                    ..plain
                },
            ),
        ] {
            let land = Land::new(3, shape, 1.0);
            let (mut dry, mut steep, mut banks, mut walls) = (0, 0, 0, 0);
            for i in 0..12_000 {
                let [x, z] = [i % 109, i / 109].map(|c| f64::from(c) * 31.7 - 1700.0);
                let weird = |x, z| Slow {
                    weirdness: 1.0,
                    ..land.slow(x, z)
                };
                let slow = weird(x, z);
                if slow.inland < 0.1 {
                    continue;
                }
                let height = |x, z| land.surface(&weird(x, z), x, z, 0.0);
                let here = height(x, z);
                assert!(here.is_finite(), "{name} at {x} {z}");
                let slope = (height(x + 1.0, z) - here).hypot(height(x, z + 1.0) - here);
                dry += 1;
                steep += usize::from(slope > 1.2);
                if (4.0..9.0).contains(&slow.river_distance()) {
                    banks += 1;
                    walls += usize::from(here > 9.0);
                }
            }
            println!("{name}: {steep} of {dry} are steep, {walls} of {banks} banks are walls");
            assert!(steep * 100 < dry * 18, "{name}: {steep} of {dry} are steep");
            assert!(
                walls * 100 <= banks * 10,
                "{name}: {walls} of {banks} are walls"
            );
        }
    }

    /// Everyone gets to know the usual world first, and has to search for the weird one.
    #[test]
    fn weird_land_is_rare_and_far_away() {
        let mut shares = [[0.0f32; 4]; 4];
        let rings = [0.0, 3000.0, 6000.0, 12_000.0, 20_000.0];
        for seed in 0..12 {
            let land = Land::new(seed, Landform::default(), 1.0);
            for (ring, ends) in rings.windows(2).enumerate() {
                for i in 0..1500 {
                    let part = (f64::from(i) * 0.618_034).fract();
                    // As many everywhere in the ring.
                    let away = (ends[0] * ends[0] * (1.0 - part) + ends[1] * ends[1] * part).sqrt();
                    let (sin, cos) = (f64::from(i) * 0.37).sin_cos();
                    let weirdness = land.slow(cos * away, sin * away).weirdness;
                    assert!((-1.0..=1.0).contains(&weirdness));
                    let step = [0.375, 0.625, 0.875]
                        .iter()
                        .filter(|s| weirdness > **s)
                        .count();
                    shares[ring][step] += 1.0 / (12.0 * 1500.0);
                }
            }
        }
        for (ring, share) in rings.iter().zip(shares) {
            println!(
                "from {ring} m: {:.1} % usual, then {:.1?} %",
                share[0] * 100.0,
                share[1..].iter().map(|s| s * 100.0).collect::<Vec<_>>()
            );
        }
        let land = Land::new(1, Landform::default(), 1.0);
        let near = |i: i32| land.slow(f64::from(i % 40 - 20) * 50.0, f64::from(i / 40 - 20) * 50.0);
        assert!((0..1600).all(|i| near(i).magic < 0.5), "magic at the start");
        assert_eq!(
            shares[0][0],
            shares[0].iter().sum::<f32>(),
            "weird land at the start"
        );
        let weird = shares.map(|share| share[1..].iter().sum::<f32>());
        assert!(weird.is_sorted(), "{weird:?}");
        assert!(weird[1] > 0.005 && weird[1] < 0.08, "{weird:?}");
        assert!(weird[3] > 0.1 && weird[3] < 0.25, "{weird:?}");
        // Far out, there is some of every kind.
        assert!(shares[3][1..].iter().all(|s| *s > 0.02), "{shares:?}");
    }

    /// Where a part of the land begins, it must begin at nothing. Mountains once started with a step of
    /// up to a meter, which ran through meadows as a line that looked like a crack.
    #[test]
    fn the_land_has_no_cracks() {
        const STEP: f64 = 0.02;
        for (name, steepness, mountain_height) in [("gentle", 0.0, 30.0), ("usual", 0.8, 80.0)] {
            let shape = Landform {
                steepness,
                mountain_height,
                mountain_share: 0.35,
                hill_height: 1.4,
                ..Landform::default()
            };
            let (mut worst, mut cracks, mut meters) = ((0.0f32, 0.0, 0.0), 0, 0.0);
            for seed in 0..2 {
                let land = Land::new(seed, shape, 1.0);
                let height = |x, z| land.surface(&land.slow(x, z), x, z, 0.0);
                // Walks of 400 m, looking closer only where the ground changes a lot.
                for walk in 0..40 {
                    let z = f64::from(walk) * 97.3 - 1900.0;
                    let mut last = height(-200.0, z);
                    for i in 1..1000 {
                        let x = -200.0 + f64::from(i) * 0.4;
                        let here = height(x, z);
                        meters += 0.4;
                        if (here - last).abs() > 0.05 {
                            let mut before = last;
                            for k in 1..=20 {
                                let at = x - 0.4 + f64::from(k) * STEP;
                                let now = height(at, z);
                                let jump = (now - before).abs();
                                // Higher up, walls of rock are meant to be steep.
                                if land.slow(at, z).mountains > 2.0 {
                                    before = now;
                                    continue;
                                }
                                cracks += usize::from(jump > 0.05);
                                if jump > worst.0 {
                                    worst = (jump, at, z);
                                }
                                before = now;
                            }
                        }
                        last = here;
                    }
                }
            }
            println!("{name}: {cracks} cracks in {meters:.0} m, worst {worst:?}");
            assert_eq!(cracks, 0, "{name}: worst {worst:?}");
        }
    }
}
