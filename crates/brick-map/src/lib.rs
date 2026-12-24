//! A map of the land as a model on a table: a round piece of the world, cut out and made of blocks.
//! It gets finer the closer one looks, down to single trees.
//!
//! It works out the land by itself, see `brick_gen::Spot`, and needs none of what the world around
//! the player has loaded. So it can show any place at any time.
//!
//! - `levels` says how wide blocks are, and how much heights are raised from far away.
//! - `tiles` works out squares of land on background threads.
//! - `store` keeps them for the GPU, and changes between levels without anyone seeing a jump: the
//!   cells of a level start in the shape of the coarser one, and then take their own.
//! - `bend` lets mountains duck where they would hide what one looks at.
//! - `explored` remembers which land the player has seen. The rest can lie under fog.
//! - `shaders/map.metal` draws them. Every cell is a column with a top and two sides at most, as the
//!   others face away.

mod bend;
mod explored;
mod levels;
mod light;
#[cfg(test)]
mod preview;
mod store;
mod tiles;
mod view;

pub use explored::Explored;
pub use light::Light;
pub use view::{Lens, View};

use bend::Bend;
use brick_core::Pod;
use brick_gen::Terrain;
use brick_gpu::{
    Buffer, Commands, Device, DrawPipeline, Format, Library, Math, MeshDraw, MeshPipeline,
    Pipeline, Texture,
};
use brick_world::{DEFAULT_MATERIALS, Material, materials, parse_materials};
use std::sync::Arc;
use store::{Disc, MOST_ACROSS, Store};
use tiles::{TILE, TILE_CELLS};

/// Widths of land that can be shown, in meters.
pub const WIDTHS: (f64, f64) = (45.0, 14_000.0);
/// Cells along each side of the field that the land is prepared in. There is room for the largest
/// piece of land, wherever it starts.
const FIELD: usize = MOST_ACROSS as usize + 2 * TILE as usize;
/// Corners of the rectangles of a tile: a top and two sides for each cell.
const TILE_QUADS: usize = TILE_CELLS * 3;
const BLOCK_QUADS: usize = 6;
const SAMPLES: Format = Format::Rgba8;

/// A box over the map, in meters, which no land hides. Its position is that of its middle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Block {
    pub at: [f64; 3],
    /// Half of its size along each axis.
    pub size: [f32; 3],
    /// Turns it to the right, seen from above.
    pub yaw: f32,
    /// Linear, not sRGB. Alpha only counts for beams.
    pub color: [f32; 4],
    /// 0 is lit like the land, and 1 shines by itself.
    pub glow: f32,
}

/// All that a picture of the map shows, besides the land.
pub struct Scene<'a> {
    pub view: View,
    pub light: Light,
    /// For everything that moves by itself.
    pub seconds: f32,
    /// How far the land has risen from below, from 0 to 1.
    pub risen: f32,
    /// How much the background covers what is already in the picture. The land always does.
    pub backdrop: f32,
    /// How far fog has cleared up over land that is newly explored, from 0 to 1.
    pub cleared: f32,
    pub blocks: &'a [Block],
    /// Blocks that one can see through, and that fade towards the top.
    pub beams: &'a [Block],
}

/// `Scene` in `shaders/map.metal`. Positions are relative to the corner of the window of tiles.
#[repr(C)]
#[derive(Clone, Copy)]
struct Constants {
    eye: [f32; 4],
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    focus: [f32; 4],
    cell: [f32; 4],
    window: [i32; 4],
    origin: [i32; 4],
    sun: [f32; 4],
    sunlight: [f32; 4],
    sky: [f32; 4],
    bounce: [f32; 4],
    near: [f32; 4],
    far: [f32; 4],
    size: [f32; 4],
    toward: [f32; 4],
    fog: [f32; 4],
    fog_size: [i32; 4],
}

unsafe impl Pod for Constants {}

/// `TilePlace` in `shaders/map.metal`.
#[repr(C)]
#[derive(Clone, Copy)]
struct TilePlace {
    slot: u32,
    risen: f32,
}

unsafe impl Pod for TilePlace {}

const NO_TILE: TilePlace = TilePlace {
    slot: u32::MAX,
    risen: 0.0,
};

/// `Block` in `shaders/map.metal`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Instance {
    at: [f32; 4],
    size: [f32; 4],
    color: [f32; 4],
}

unsafe impl Pod for Instance {}

struct Pipelines {
    field: Pipeline,
    light: Pipeline,
    ground: MeshPipeline,
    crown: MeshPipeline,
    block: MeshPipeline,
    beam: MeshPipeline,
    backdrop: MeshPipeline,
    /// For the window, and for images that can be saved.
    cover: [(Format, DrawPipeline); 2],
}

impl Pipelines {
    fn new(library: &Library) -> Result<Self, String> {
        let mesh = |vertex, fragment| library.smooth_pipeline(vertex, fragment, SAMPLES, false);
        let cover = |format| {
            let pipeline = library.draw_pipeline("cover_vertex", "cover_fragment", format)?;
            Ok::<_, String>((format, pipeline))
        };
        Ok(Self {
            field: library.pipeline("prepare_field")?,
            light: library.pipeline("cast_shadows")?,
            ground: mesh("ground_vertex", "ground_fragment")?,
            crown: mesh("crown_vertex", "crown_fragment")?,
            block: mesh("block_vertex", "block_fragment")?,
            beam: library.smooth_pipeline("block_vertex", "beam_fragment", SAMPLES, true)?,
            backdrop: mesh("backdrop_vertex", "backdrop_fragment")?,
            cover: [cover(Format::Bgra8)?, cover(Format::Rgba8)?],
        })
    }
}

/// What the GPU knows about explored land.
struct Fog {
    level: usize,
    first: [i32; 2],
    size: [i32; 2],
    revision: u64,
    values: Buffer,
}

/// What the map is doing, for the curious.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Status {
    pub level: usize,
    /// Width of a block in meters.
    pub cell: f32,
    /// Tiles on screen, in memory, and still to be made.
    pub shown: usize,
    pub loaded: usize,
    pub missing: usize,
}

/// Textures of the size of the picture.
struct Targets {
    size: (usize, usize),
    color: Texture,
    depth: Texture,
    picture: Texture,
}

pub struct Map {
    device: Device,
    pipelines: Pipelines,
    store: Store,
    targets: Option<Targets>,
    materials: Buffer,
    /// See `Field` in `shaders/map.metal`.
    field: Buffer,
    /// For rectangles, four corners each.
    indices: Buffer,
    /// How land is bent for the last view.
    bend: Option<Bend>,
    /// Which land the player has seen, and whether the rest is hidden.
    pub explored: Explored,
    hides: bool,
    fog: Option<Fog>,
}

/// The shader counts on these numbers, and cells on there being few enough materials.
const _: () = assert!(materials::AIR == 0 && materials::ICE == 12);
const _: () = assert!(materials::NAMES.len() <= 256);

/// Bytes of a `Field` in `shaders/map.metal`.
const FIELD_BYTES: usize = 24;
/// The fog is known this many squares further than needed, or it would be looked up all the time.
const FOG_MARGIN: f64 = 24.0;

impl Map {
    pub fn new(device: &Device) -> Result<Self, String> {
        let library = device.compile(include_str!("../shaders/map.metal"), Math::Fast)?;
        let corners = |quad: usize| [0, 1, 2, 2, 1, 3].map(|corner| (quad * 4 + corner) as u16);
        let indices: Vec<u16> = (0..TILE_QUADS).flat_map(corners).collect();
        Ok(Self {
            pipelines: Pipelines::new(&library)?,
            store: Store::new(device),
            targets: None,
            materials: device.new_buffer(&parse_materials(DEFAULT_MATERIALS)?),
            field: device.new_zeroed_buffer(FIELD * FIELD * FIELD_BYTES),
            indices: device.new_buffer(&indices),
            bend: None,
            explored: Explored::default(),
            hides: false,
            fog: None,
            device: device.clone(),
        })
    }

    /// Changes the colors of all materials. The table is in the order of their IDs.
    pub fn set_materials(&mut self, table: &[Material]) {
        self.materials = self.device.new_buffer(table);
    }

    /// Shows another world from now on.
    pub fn set_terrain(&mut self, terrain: Arc<Terrain>) {
        self.store.set_terrain(terrain);
    }

    /// Whether land that is not explored lies under fog from now on.
    pub fn set_fog(&mut self, hides: bool) {
        self.hides = hides;
    }

    /// How well one can see the land at a place, from 0 to 1.
    pub fn known(&self, at: [f64; 2]) -> f32 {
        if self.hides {
            self.explored.at(at)
        } else {
            1.0
        }
    }

    /// Loads the land that a view shows, and what `goal` will show, where the view is heading.
    pub fn update(&mut self, view: &View, goal: &View, seconds: f32) {
        self.store.update(disc(view), disc(goal), seconds);
        self.bend = Some(Bend::new(view));
    }

    pub fn status(&self) -> Status {
        self.store.status()
    }

    /// Width of a block in meters.
    pub fn cell(&self) -> f64 {
        f64::from(self.store.levels.cell(self.store.level))
    }

    /// Whether there is something to see. Until then, the map has nothing but its background.
    pub fn is_ready(&self) -> bool {
        self.store.is_ready
    }

    /// Whether everything is there, in the shape that it will keep.
    pub fn is_settled(&self, view: &View) -> bool {
        let level = self.store.levels.for_width(view.width);
        self.is_ready() && self.store.level == level && self.store.shape == 1.0
    }

    /// How high the land is at a place, in meters of the map. It is 0 where nothing is loaded.
    pub fn ground(&self, at: [f64; 2]) -> f32 {
        self.store.height(at).unwrap_or(0.0)
    }

    /// The same as it is shown in the last view, where mountains may duck and fog may lie on top.
    pub fn height(&self, at: [f64; 2]) -> f32 {
        self.shown_height(at).unwrap_or(0.0)
    }

    fn shown_height(&self, at: [f64; 2]) -> Option<f32> {
        let ground = self.store.height(at)?;
        let Some(bend) = &self.bend else {
            return Some(ground);
        };
        let clear = bend::smoothstep(0.12, 0.96, self.known(at));
        let top = bend.apply(at, ground);
        let fog = bend.base + bend.radius() * FOG_TOP;
        Some(fog + (top - fog) * clear)
    }

    /// The place that is seen in a point of the picture. `None` beside the land.
    pub fn pick(&self, view: &View, lens: &Lens, at: [f32; 2]) -> Option<[f64; 2]> {
        let ray = lens.ray(at).to_array().map(f64::from);
        if ray[1] > -0.02 {
            return None;
        }
        // Nothing on the map is higher than this.
        let top = view.width * 0.4 + f64::from(view.height);
        let step = f64::from(self.store.levels.cell(self.store.level)) * 0.4;
        let mut t = ((lens.eye[1] - top) / -ray[1]).max(0.0);
        let bottom = f64::from(view.height).min(0.0) - step;
        let end = (lens.eye[1] - bottom) / -ray[1];
        while t <= end + step {
            let [x, y, z] = std::array::from_fn(|i| lens.eye[i] + ray[i] * t);
            let away = (x - view.focus[0]).hypot(z - view.focus[1]);
            if away < view.width * 0.5
                && self.shown_height([x, z]).is_some_and(|h| y <= f64::from(h))
            {
                return Some([x, z]);
            }
            t += step;
        }
        None
    }

    /// Gives back memory that is only needed while the map is seen.
    pub fn rest(&mut self) {
        self.targets = None;
    }

    /// Records drawing the map over what is in `target`, which must be BGRA8 or RGBA8.
    pub fn draw(&mut self, commands: &mut Commands, target: &Texture, scene: &Scene) {
        let size = target.size();
        if self.targets.as_ref().is_none_or(|t| t.size != size) {
            self.targets = Some(Targets {
                size,
                color: self.device.new_samples(SAMPLES, size),
                depth: self.device.new_samples(Format::Depth32Float, size),
                picture: self.device.new_texture(SAMPLES, size.0, size.1),
            });
        }
        self.update_fog(&scene.view);
        let targets = self.targets.as_ref().expect("just made");
        let store = &self.store;
        let levels = &store.levels;
        let cell = levels.cell(store.level);
        let disc = store.fit(store.level, disc(&scene.view));
        let (first, across, tiles) = store.window(disc);
        // Coordinates of shaders start at the corner of the first tile.
        let corner = first.map(|c| f64::from(c) * f64::from(TILE) * f64::from(cell));
        let from_corner =
            |[x, y, z]: [f64; 3]| [(x - corner[0]) as f32, y as f32, (z - corner[1]) as f32];
        let lens = scene.view.lens(size.0 as f32 / size.1 as f32);
        let light = &scene.light;
        let [x, y, z] = from_corner(lens.eye);
        let focus = from_corner([
            scene.view.focus[0],
            f64::from(scene.view.height),
            scene.view.focus[1],
        ]);
        let constants = Constants {
            eye: [x, y, z, (scene.view.width * 0.05) as f32],
            right: lens.right.extend(0.0),
            up: lens.up.extend(0.0),
            forward: lens.forward.extend(0.0),
            focus: [focus[0], focus[1], focus[2], disc.radius as f32],
            cell: [cell, levels.step(store.level), store.shape, scene.risen],
            window: [across[0], across[1], across[0] * TILE, across[1] * TILE],
            origin: [first[0] * TILE, first[1] * TILE, 0, 0],
            sun: light.sun.extend(0.0),
            sunlight: light.sunlight.extend(0.0),
            sky: light.sky.extend(levels.lift(store.level)),
            bounce: light.bounce.extend(0.0),
            near: light.near.extend(light.stars),
            far: light.far.extend(scene.seconds % 3600.0),
            size: [size.0 as f32, size.1 as f32, scene.backdrop, 0.0],
            toward: {
                let (sin, cos) = scene.view.yaw.sin_cos();
                [-sin, cos, scene.view.pitch.tan().clamp(0.1, 20.0), 0.0]
            },
            fog: match &self.fog {
                Some(fog) => {
                    let width = Explored::width(fog.level);
                    let from = [0, 1].map(|a| (corner[a] / width - f64::from(fog.first[a])) as f32);
                    [from[0], from[1], (1.0 / width) as f32, scene.cleared]
                }
                None => [0.0; 4],
            },
            fog_size: match &self.fog {
                Some(fog) => [fog.size[0], fog.size[1], 1, 0],
                None => [0; 4],
            },
        };

        let places: Vec<TilePlace> = tiles
            .iter()
            .map(|tile| {
                tile.map_or(NO_TILE, |tile| TilePlace {
                    slot: tile.slot,
                    risen: tile.risen,
                })
            })
            .collect();
        let numbers = |is_wanted: &dyn Fn(&store::Shown) -> bool| {
            let shown = tiles.iter().enumerate();
            let shown = shown.filter(|(_, tile)| tile.as_ref().is_some_and(is_wanted));
            shown.map(|(i, _)| i as u32).collect::<Vec<u32>>()
        };
        let all = numbers(&|_| store.is_ready);
        let crowned = numbers(&|tile| store.is_ready && tile.has_crowns);
        let instance = |block: &Block| {
            let [x, y, z] = from_corner(block.at);
            Instance {
                at: [x, y, z, block.yaw],
                size: [block.size[0], block.size[1], block.size[2], block.glow],
                color: block.color,
            }
        };
        let blocks: Vec<Instance> = scene.blocks.iter().map(instance).collect();
        let beams: Vec<Instance> = scene.beams.iter().map(instance).collect();
        // Those of `MTLDrawIndexedPrimitivesIndirectArguments`.
        let count = |quads: usize, instances: usize| [quads as u32 * 6, instances as u32, 0, 0, 0];
        let arguments = [
            count(TILE_QUADS, all.len()),
            count(TILE_QUADS, crowned.len()),
            count(BLOCK_QUADS, blocks.len()),
            count(1, 1),
            count(BLOCK_QUADS, beams.len()),
        ];
        let device = &self.device;
        let [places, all, crowned] = [
            device.new_buffer(&places),
            device.new_buffer(&all),
            device.new_buffer(&crowned),
        ];
        let [blocks, beams] = [device.new_buffer(&blocks), device.new_buffer(&beams)];
        let arguments = device.new_buffer(&arguments);

        let pipelines = &self.pipelines;
        let (cells, field) = (&store.cells, &self.field);
        let field_size = (constants.window[2] as usize, constants.window[3] as usize);
        assert!(field_size.0 <= FIELD && field_size.1 <= FIELD);
        let known = self.fog.as_ref().map_or(&places, |fog| &fog.values);
        commands.step("Karte");
        commands.dispatch(
            &pipelines.field,
            field_size,
            &[cells, &places, field, known],
            &[],
            &constants,
        );
        commands.dispatch(&pipelines.light, field_size, &[field], &[], &constants);
        let land = [cells, &places, field, &self.materials, &store.water];
        let with = |shown| [land[0], land[1], land[2], land[3], land[4], shown];
        let (ground_buffers, crown_buffers) = (with(&all), with(&crowned));
        let (block_buffers, beam_buffers) = ([&blocks], [&beams]);
        let draw = |pipeline, buffers, place: usize| MeshDraw {
            pipeline,
            buffers,
            indices: &self.indices,
            arguments: (&arguments, place * 20),
        };
        let draws = [
            draw(&pipelines.ground, &ground_buffers, 0),
            draw(&pipelines.crown, &crown_buffers, 1),
            draw(&pipelines.block, &block_buffers, 2),
            draw(&pipelines.backdrop, &[], 3),
            draw(&pipelines.beam, &beam_buffers, 4),
        ];
        let samples = (&targets.color, &targets.depth);
        commands.draw_smooth("draw_map", samples, &targets.picture, &draws, &constants);
        let format = target.format();
        let (_, cover) = pipelines
            .cover
            .iter()
            .find(|(f, _)| *f as usize == format)
            .expect("cannot draw on this kind of texture");
        commands.draw(
            cover,
            target,
            &[0u32],
            &targets.picture,
            &0.0f32,
            &self.device,
        );
    }

    /// Hands what is explored around a view to the GPU, if that is not there yet.
    fn update_fog(&mut self, view: &View) {
        if !self.hides {
            self.fog = None;
            return;
        }
        let explored = &self.explored;
        let store = &self.store;
        let level = Explored::level_for(store.levels.cell(store.level));
        let width = Explored::width(level);
        let disc = store.fit(store.level, disc(view));
        // As far as tiles reach, which go beyond the disc.
        let reach = disc.radius + f64::from(TILE) * f64::from(store.levels.cell(store.level));
        let corners = |more: f64| {
            let reach = reach + more * width;
            [-reach, reach].map(|r| disc.middle.map(|c| c + r))
        };
        let holds = |fog: &Fog| {
            let [from, to] = corners(1.0).map(|at| at.map(|c| (c / width).floor() as i32));
            fog.level == level
                && fog.revision == explored.revision()
                && (0..2).all(|a| from[a] >= fog.first[a] && to[a] < fog.first[a] + fog.size[a])
        };
        if self.fog.as_ref().is_some_and(holds) {
            return;
        }
        let [from, to] = corners(FOG_MARGIN);
        let window = explored.window(level, from, to);
        self.fog = Some(Fog {
            level,
            first: window.first,
            size: window.size,
            revision: explored.revision(),
            values: self.device.new_buffer(&window.values),
        });
    }
}

/// About how high the fog lies over the middle of the view, as a share of the radius.
const FOG_TOP: f32 = 0.026;

fn disc(view: &View) -> Disc {
    Disc {
        middle: view.focus,
        radius: view.width * 0.5,
    }
}
