//! Plants: small models made of tiny voxels.
//!
//! The world only stores which plant fills a voxel, and which slice of it. Shaders look up the rest
//! in the models, so a whole meadow takes hardly more memory than one flower. The land is divided
//! into squares with room for one plant each, which stands anywhere in there and may reach into the
//! next square. A number made from the place decides on where that is, how the plant is turned and
//! which variant it is. The generator and the shaders work that out in the same way.

mod canvas;
mod mesh;
mod shapes;

pub use shapes::{Habitat, SHAPES, Shape};

use brick_world::{PLANT, Scale, Voxel, materials};
use canvas::{Canvas, WIDTH};
use shapes::TINT;
use std::sync::OnceLock;

const VARIANTS: usize = 3;
const TURNS: usize = 4;
/// The most voxels a plant can reach across.
const MOST_ACROSS: usize = 9;
/// Each model comes in so many sizes, each half as fine as the last.
const MIPS: usize = 4;

/// Colors that grass can take on. The last one is for plants on any other ground.
const TINTS: [Voxel; 16] = [
    materials::GRASS,
    materials::FOREST_GRASS,
    materials::DRY_GRASS,
    materials::COLD_GRASS,
    materials::AUTUMN_GRASS,
    materials::MAGIC_GRASS,
    materials::MYCELIUM,
    materials::TEAL_GRASS,
    materials::RED_GRASS,
    // Free.
    materials::STEM,
    materials::STEM,
    materials::STEM,
    materials::STEM,
    materials::STEM,
    materials::STEM,
    materials::STEM,
];
/// A voxel has five bits for the shape of its plant.
const _: () = assert!(SHAPES.len() <= 32);

/// Finds a plant by its name.
pub fn find(name: &str) -> Option<usize> {
    SHAPES.iter().position(|shape| shape.name == name)
}

/// The index in [`TINTS`] of what a plant on some ground looks like.
fn tint_on(ground: Voxel) -> usize {
    let tint = TINTS.iter().position(|tint| *tint == ground);
    tint.unwrap_or(TINTS.len() - 1)
}

/// The voxel that shows the slice of a plant that starts `section` voxels above its foot. `beyond`
/// tells how many squares it is past the one that the plant belongs to, along x and z.
pub fn voxel(shape: usize, ground: Voxel, beyond: [i32; 2], section: i32) -> Voxel {
    let tint = tint_on(ground) as u16;
    let beyond = (beyond[0] | beyond[1] << 1) as u16;
    PLANT | (shape as u16) << 10 | tint << 6 | beyond << 4 | section as u16
}

/// Width of the squares that have room for one plant each, in voxels. As small as possible, while
/// no plant reaches further than into the next one.
pub fn spacing(scale: Scale) -> i32 {
    let parts = scale.parts();
    (WIDTH as i32 + 2 * parts - 3) / parts - 1
}

/// How the plant of one square looks, and where it stands.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    variant: usize,
    turn: usize,
    /// From the corner of the square to that of the model, in tiny voxels. Always even, so that
    /// plants share a grid of 2.5 cm.
    offset: [i32; 2],
}

/// Same as `plant_hash` and the start of `hit_plant` in `shaders/plants.metal`.
pub fn look(scale: Scale, square: [i32; 2]) -> Look {
    let [x, z] = square.map(|c| c as u32);
    let mut h = x.wrapping_mul(0x9E37_79B1) ^ z.wrapping_mul(0x85EB_CA77);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    let room = (spacing(scale) * scale.parts() / 2) as u32;
    Look {
        variant: (((h >> 22) * 3) >> 10) as usize,
        turn: (h >> 2 & 3) as usize,
        offset: [h >> 4, h >> 16].map(|bits| (((bits & 0xFFF) * room) >> 12) as i32 * 2),
    }
}

impl Look {
    /// The voxel that the plant's middle is in, from the corner of its square.
    pub fn foot(&self, scale: Scale) -> [i32; 2] {
        self.offset
            .map(|offset| (offset + WIDTH as i32 / 2) / scale.parts())
    }

    /// The first voxel that the model reaches into, from the corner of its square.
    pub fn start(&self, scale: Scale) -> [i32; 2] {
        self.offset.map(|offset| offset / scale.parts())
    }
}

/// The voxels that a plant reaches into, one layer per voxel of height. Layers have a bit per
/// column, rows first.
#[derive(Clone, Debug)]
pub struct Footprint {
    pub layers: Vec<[u16; MOST_ACROSS]>,
    /// The columns where it touches the ground.
    pub roots: [u16; MOST_ACROSS],
    /// How many voxels there are in total.
    pub count: u32,
}

/// Footprints of all plants, for one size of voxels.
pub struct Footprints {
    scale: Scale,
    /// Made when they are first needed.
    known: Vec<OnceLock<Footprint>>,
}

impl Footprints {
    pub fn new(scale: Scale) -> Self {
        let shifts = (scale.parts() / 2).pow(2) as usize;
        let count = SHAPES.len() * VARIANTS * TURNS * shifts;
        Self {
            scale,
            known: (0..count).map(|_| OnceLock::new()).collect(),
        }
    }

    pub fn get(&self, shape: usize, look: &Look) -> &Footprint {
        let parts = self.scale.parts();
        let [x, z] = look.offset.map(|offset| offset % parts);
        let shifts = parts as usize / 2;
        let model = shape * VARIANTS + look.variant;
        let index = (model * TURNS + look.turn) * shifts + z as usize / 2;
        self.known[index * shifts + x as usize / 2].get_or_init(|| {
            let bend = SHAPES[shape].bend;
            footprint(&library().models[model], bend, look.turn, [x, z], parts)
        })
    }
}

/// Pixels of [`Drawing`] are as wide as this many tiny voxels.
const DRAWN: usize = 2;

/// A plant seen from the front, without anything around it.
#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub width: usize,
    /// Row by row from the top: the material, and how bright it is, with 1 for as it is.
    pub pixels: Vec<Option<(Voxel, f32)>>,
}

/// Draws one of the variants of a plant that grows on `ground`, from the side that shows most of it.
pub fn draw(shape: usize, variant: usize, ground: Voxel) -> Drawing {
    let model = &library().models[shape * VARIANTS + variant % VARIANTS];
    let tint = TINTS[tint_on(ground)];
    let count = |drawing: &Drawing| drawing.pixels.iter().flatten().count();
    let [front, side] = [false, true].map(|aside| draw_from(model, aside, tint));
    if count(&side) > count(&front) {
        side
    } else {
        front
    }
}

fn draw_from(model: &Canvas, aside: bool, tint: Voxel) -> Drawing {
    let (columns, rows) = (WIDTH / DRAWN, model.height / DRAWN);
    let mut pixels = Vec::with_capacity(columns * rows);
    for row in (0..rows).rev() {
        for column in 0..columns {
            // What is closest, of all tiny voxels behind this pixel.
            let seen = (0..WIDTH * DRAWN * DRAWN).find_map(|i| {
                let (deep, i) = (i / (DRAWN * DRAWN), i % (DRAWN * DRAWN));
                let along = column * DRAWN + i % DRAWN;
                let y = row * DRAWN + i / DRAWN;
                let (x, z) = if aside {
                    (WIDTH - 1 - deep, along)
                } else {
                    (along, deep)
                };
                let voxel = model.voxels[x + WIDTH * (z + WIDTH * y)];
                (voxel != 0).then_some((voxel, deep))
            });
            pixels.push(seen.map(|(voxel, deep)| {
                let material = voxel & 0xFF;
                let material = if material == TINT { tint } else { material };
                // What is further back gets less light.
                let light = 1.1 - 0.35 * deep as f32 / WIDTH as f32;
                (material, f32::from(voxel >> 8) / 128.0 * light)
            }));
        }
    }
    let used = |column: &usize| (0..rows).any(|row| pixels[row * columns + column].is_some());
    let first = (0..columns).find(used).unwrap_or(0);
    let last = (0..columns).rfind(used).unwrap_or(0);
    let top = pixels.iter().position(Option::is_some).unwrap_or(0) / columns;
    let rows = pixels.chunks(columns).skip(top);
    Drawing {
        width: last - first + 1,
        pixels: rows.flat_map(|row| &row[first..=last]).copied().collect(),
    }
}

pub struct Library {
    models: Vec<Canvas>,
}

/// All plants, drawn when they are first needed.
pub fn library() -> &'static Library {
    static LIBRARY: OnceLock<Library> = OnceLock::new();
    LIBRARY.get_or_init(Library::new)
}

impl Library {
    fn new() -> Self {
        let mut models = Vec::new();
        for (i, shape) in SHAPES.iter().enumerate() {
            for variant in 0..VARIANTS {
                let mut canvas = Canvas::new(shape.height, (i * VARIANTS + variant + 1) as u32);
                (shape.draw)(&mut canvas, variant);
                models.push(canvas);
            }
        }
        Self { models }
    }

    /// Everything that `shaders/plants.metal` needs: the tints, a header for each model, then their
    /// contents.
    pub fn shader_data(&self) -> Vec<u32> {
        const HEADER: usize = 2 * MIPS + 4;
        let mut data: Vec<u32> = TINTS.iter().map(|tint| u32::from(*tint)).collect();
        let headers = data.len();
        data.resize(headers + self.models.len() * HEADER, 0);
        for (i, model) in self.models.iter().enumerate() {
            let header = headers + i * HEADER;
            let mut voxels = model.voxels.clone();
            let mut width = WIDTH;
            for mip in 0..MIPS {
                if mip > 0 {
                    voxels = shrink(&voxels, width);
                    width /= 2;
                }
                data[header + mip] = data.len() as u32;
                data.extend(blocks(&voxels, width));
                data[header + MIPS + mip] = data.len() as u32;
                let (pairs, _) = voxels.as_chunks::<2>();
                data.extend(
                    pairs
                        .iter()
                        .map(|[a, b]| u32::from(*a) | u32::from(*b) << 16),
                );
            }
            data[header + 2 * MIPS] = model.height as u32;
            data[header + 2 * MIPS + 1] = SHAPES[i / VARIANTS].bend.to_bits();
            let [low, high] = extent(model);
            data[header + 2 * MIPS + 2] = low;
            data[header + 2 * MIPS + 3] = high;
        }
        data
    }
}

/// The smallest box around everything solid: its lowest corner, and the one past its highest. Both
/// have a byte for x, y and z each.
fn extent(model: &Canvas) -> [u32; 2] {
    let mut low = [u32::MAX; 3];
    let mut high = [0; 3];
    for (i, _) in model.voxels.iter().enumerate().filter(|(_, v)| **v != 0) {
        let at = [i % WIDTH, i / (WIDTH * WIDTH), i / WIDTH % WIDTH].map(|c| c as u32);
        low = std::array::from_fn(|a| low[a].min(at[a]));
        high = std::array::from_fn(|a| high[a].max(at[a] + 1));
    }
    [low, high].map(|[x, y, z]| x | y << 8 | z << 16)
}

/// Finds the voxels that a model touches, `shift` tiny voxels from the corner of the first one.
fn footprint(model: &Canvas, bend: f32, turn: usize, shift: [i32; 2], parts: i32) -> Footprint {
    let parts_up = parts as usize;
    let mut layers = vec![[0u16; MOST_ACROSS]; model.height.div_ceil(parts_up)];
    let mut roots = [0; MOST_ACROSS];
    let half = WIDTH as f32 * 0.5;
    for (i, _) in model.voxels.iter().enumerate().filter(|(_, v)| **v != 0) {
        let middle = |i: usize| i as f32 + 0.5 - half;
        let (x, z) = (middle(i % WIDTH), middle(i / WIDTH % WIDTH));
        let y = i / (WIDTH * WIDTH);
        let (x, z) = [(x, z), (-z, x), (-x, -z), (z, -x)][turn];
        // The wind may push it to any side.
        let sway = bend * ((y + 1) as f32 / model.height as f32).powi(2) + 0.5;
        let columns = |at: f32, shift: i32| {
            let column = |at: f32| {
                let at = (at + half).clamp(0.0, WIDTH as f32 - 0.01);
                ((at + shift as f32) / parts as f32) as usize
            };
            column(at - sway)..=column(at + sway)
        };
        for cz in columns(z, shift[1]) {
            for cx in columns(x, shift[0]) {
                layers[y / parts_up][cz] |= 1 << cx;
                if y < 2 {
                    roots[cz] |= 1 << cx;
                }
            }
        }
    }
    let count = layers.as_flattened().iter().map(|row| row.count_ones());
    Footprint {
        count: count.sum(),
        layers,
        roots,
    }
}

/// Halves a model. Thin stems must not vanish, so a quarter of the space has to be filled.
fn shrink(voxels: &[u16], width: usize) -> Vec<u16> {
    let (small, height) = (width / 2, voxels.len() / (width * width));
    let mut result = Vec::with_capacity(voxels.len() / 8);
    for y in 0..height / 2 {
        for z in 0..small {
            for x in 0..small {
                let parts: [u16; 8] = std::array::from_fn(|i| {
                    let (x, z) = (x * 2 + (i & 1), z * 2 + (i >> 1 & 1));
                    voxels[x + width * (z + width * (y * 2 + (i >> 2)))]
                });
                result.push(blend(&parts));
            }
        }
    }
    result
}

/// The most common material, with the average of its shades.
fn blend(parts: &[u16; 8]) -> u16 {
    let solid = parts.iter().filter(|part| **part != 0);
    if solid.clone().count() < 2 {
        return 0;
    }
    let count = |part: &&u16| solid.clone().filter(|p| *p & 0xFF == **part & 0xFF).count();
    let material = solid
        .clone()
        .max_by_key(count)
        .map_or(0, |part| part & 0xFF);
    let same = solid.filter(|part| **part & 0xFF == material);
    let (count, sum) = same.fold((0, 0), |(n, sum), part| (n + 1, sum + (part >> 8)));
    material | (sum / count).max(1) << 8
}

/// 64 bits for each block of 4³, set where it is solid.
fn blocks(voxels: &[u16], width: usize) -> Vec<u32> {
    let height = voxels.len() / (width * width);
    let blocks = width / 4;
    let mut masks = vec![0; blocks * blocks * (height / 4) * 2];
    for (i, _) in voxels.iter().enumerate().filter(|(_, v)| **v != 0) {
        let (x, z, y) = (i % width, i / width % width, i / (width * width));
        let block = x / 4 + blocks * (z / 4 + blocks * (y / 4));
        let bit = x % 4 + 4 * (z % 4) + 16 * (y % 4);
        masks[block * 2 + bit / 32] |= 1 << (bit % 32);
    }
    masks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn drawings_show_the_whole_plant_and_nothing_else() {
        for (shape, plant) in SHAPES.iter().enumerate() {
            let drawing = draw(shape, 0, materials::GRASS);
            let rows: Vec<_> = drawing.pixels.chunks(drawing.width).collect();
            let name = plant.name;
            assert!(rows.iter().all(|row| row.len() == drawing.width), "{name}");
            assert!(rows[0].iter().any(Option::is_some), "{name}");
            for column in [0, drawing.width - 1] {
                assert!(rows.iter().any(|row| row[column].is_some()), "{name}");
            }
        }
        let grass = |ground| draw(0, 0, ground).pixels.into_iter().flatten().next();
        assert_eq!(grass(materials::MYCELIUM).unwrap().0, materials::MYCELIUM);
        assert_eq!(grass(materials::SAND).unwrap().0, materials::STEM);
    }

    #[test]
    fn every_plant_is_drawn_and_fits() {
        assert!(SHAPES.len() <= 64);
        for (i, model) in library().models.iter().enumerate() {
            let name = SHAPES[i / VARIANTS].name;
            let solid = model.voxels.iter().filter(|v| **v != 0).count();
            assert!((20..20_000).contains(&solid), "{name} has {solid}");
            assert_eq!(model.height % 32, 0, "{name}");
            assert!(model.height <= 64, "{name}");
            // Everything stands on the ground, or lies on the water.
            assert!(
                model.voxels[..WIDTH * WIDTH].iter().any(|v| *v != 0),
                "{name} hovers"
            );
        }
    }

    #[test]
    fn small_models_keep_their_shape() {
        for (i, model) in library().models.iter().enumerate() {
            let solid = |voxels: &[u16]| voxels.iter().filter(|v| **v != 0).count() as f32;
            let small = shrink(&model.voxels, WIDTH);
            let ratio = solid(&small) * 8.0 / solid(&model.voxels);
            let name = SHAPES[i / VARIANTS].name;
            assert!((0.6..4.0).contains(&ratio), "{name}: {ratio}");
        }
    }

    #[test]
    fn plants_stay_within_reach_at_every_scale() {
        for centimeters in [5.0, 7.5, 10.0, 12.5, 15.0, 17.5, 20.0] {
            let scale = Scale::from_centimeters(centimeters);
            let spacing = spacing(scale);
            let footprints = Footprints::new(scale);
            let mut seen = [0; 4];
            for i in 0..4000 {
                let look = look(scale, [i % 63 - 31, i / 63 - 31]);
                seen[look.turn] += 1;
                let footprint = footprints.get(i as usize % SHAPES.len(), &look);
                assert!(footprint.layers.len() <= 16);
                let is_empty = footprint.layers.as_flattened().iter().all(|row| *row == 0);
                assert!(!is_empty, "a plant without a footprint");
                let start = look.start(scale);
                let rows = footprint
                    .layers
                    .iter()
                    .flat_map(|layer| layer.iter().enumerate());
                for (z, row) in rows.filter(|(_, row)| **row != 0) {
                    let x = 15 - row.leading_zeros() as i32;
                    assert!(start[0] + x < 2 * spacing && start[1] + (z as i32) < 2 * spacing);
                }
            }
            assert!(seen.iter().all(|count| *count > 800), "{seen:?}");
        }
    }

    #[test]
    fn voxels_tell_plants_apart() {
        let grass = voxel(0, materials::GRASS, [0, 0], 0);
        assert!(brick_world::is_plant(grass));
        assert!(!brick_world::is_plant(materials::GRASS));
        for other in [
            voxel(0, materials::DRY_GRASS, [0, 0], 0),
            voxel(1, materials::GRASS, [0, 0], 0),
            voxel(0, materials::GRASS, [1, 0], 0),
            voxel(0, materials::GRASS, [0, 1], 0),
            voxel(0, materials::GRASS, [0, 0], 15),
        ] {
            assert_ne!(grass, other);
        }
    }
}
