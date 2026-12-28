//! The renderer: draws the rings of the world as rectangles that the GPU builds, traces rays through
//! them for sunlight and bounced light, keeps light in a cache, and turns the result into an image.

mod camera;
mod clouds;
mod coverage;
mod heaven;
mod mesh;
mod particles;
mod rings;
mod shaders;
mod sky;
mod waves;

pub use camera::Camera;
pub use coverage::Holes;
pub use rings::{RingState, RingView, Rings};
pub use shaders::compile_embedded;
pub use sky::sun_direction;
pub use waves::force as wind_force;

use brick_core::trace::{self, Lane};
use brick_core::{Config, Mood, Pod, error, info};
use brick_gpu::{Buffer, Commands, Device, Format, Math, Texture};
use brick_particles::Effect;
pub use brick_particles::{Place, SourceId};
use brick_world::{
    DEFAULT_MATERIALS, Material, RING_CELLS, RING_LEVELS, RingUpdate, Scale, Voxel, is_plant,
    materials, parse_materials,
};
use camera::View;
use coverage::{Counter, HolesStep};
use heaven::{Heaven, ORBS, OrbView};
use mesh::Meshes;
use particles::{Particles, Starting};
use shaders::{Pipelines, Watcher};
use sky::{Air, CachedSun, Light};
use waves::{LAYERS, Waves};

/// Frames until the GPU is certainly done with something. At most three are in flight.
const RETIRE_FRAMES: usize = 4;
/// Past frames to average while the camera moves. Longer is smoother, but trails more.
const MOVING_HISTORY: u32 = 16;
/// In the first frame after it stops, so that what trailed behind fades quickly.
const STOPPING_HISTORY: u32 = 4;
/// And while it rests, when nothing in view changes.
const RESTING_HISTORY: u32 = 1024;
/// Pixels between taps in each blur pass.
const BLUR_SPACINGS: [u32; 2] = [1, 3];
/// Paths per frame that refine the light cache, at 60 frames per second or fewer. Faster ones share
/// the work, so that light settles in the same time.
const CACHE_PATHS: (usize, usize) = (320, 180);
/// Fewest paths, as a share of those.
const FEWEST_PATHS: f32 = 0.45;
/// Same as `CACHE_SLOTS` in `shaders/cache.metal`, and the sizes of the structures there.
const CACHE_SLOTS: usize = 1 << 20;
/// Same as in `shaders/sun.metal`, and the size of a field there.
const SUN_SLOTS: usize = 1 << 22;
const SUN_FIELD_BYTES: usize = 16;
const PATCH_BYTES: usize = 32;
const PATCH_SUM_BYTES: usize = 24;
/// Shaders count positions from a point that moves in steps of this many voxels.
const BASE_STEP: i32 = 256;
/// Voxels along each edge of the map of waves around the camera. Same as in `shaders/water.metal`.
const WATER_MAP_SIDE: usize = 768;
/// Tops of waves are packed in blocks of this many columns squared. As in `shaders/water.metal`.
const TOP_BLOCK: usize = 4;
/// How far the finest voxels reach at full quality, in voxels. Rings must be filled this far. Same as
/// in `level_depth` in `shaders/mesh.metal`.
const LOD_DISTANCE: f32 = 630.0;
/// Voxels per pixel of the screen, up to which the finest ones are shown.
const FINEST_VOXELS: f32 = 0.95;
/// Light is found for every other pixel along each axis, or for fewer above this many rows per step.
const LIGHT_ROWS: usize = 360;
/// Samples that the light cache averages over: normally, and while the light changes.
const CACHE_HISTORY: f32 = 160.0;
const CACHE_HISTORY_CHANGING: f32 = 24.0;
/// How often the image is halved for bloom, after it was made four times smaller.
const BLOOM_LEVELS: usize = 5;
/// Share of light that spills over, at 100 %.
const BLOOM_SHARE: f32 = 0.1;
/// Frames without any change after which the image only gets more exact.
const STILL_FRAMES: u32 = 16;
/// Frames without any change after which the light cache is close enough to the truth that a
/// quarter of its paths keep it there.
const RESTED_FRAMES: u32 = 240;
/// How far the sun may move while light averages over past frames, as a length on the unit sphere:
/// one degree.
const SUN_DRIFT: f32 = 0.0175;
/// Frames it takes for a change of light to settle.
const SETTLE_FRAMES: u32 = 40;
/// Frames after which all that is known about sunlight is about the current sun. At least
/// `SUN_MOVING` times the longest of `SUN_PACES`.
const SUN_FRAMES: u32 = 136;
/// Most rays of a field that count while the sun moves.
const SUN_MOVING: u32 = 8;
/// Fewest rays that have to fit into the time in which the sun hardly moves, before fields wait longer
/// for the next one.
const SUN_FEWEST: u32 = 4;
/// Frames between two of them: the shortest and the longest. Always a power of two, so that a field
/// whose turn it is at one pace also has it at every shorter one.
const SUN_PACES: (u32, u32) = (4, 16);
/// Same as `VIEW_HOLES` in `shaders/common.metal`.
const VIEW_HOLES: u32 = 7;

/// How light is found. The order is that of the `lighting` setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Lighting {
    /// Bounced light, with fine shading in corners.
    Path = 1,
    /// Bounced light only.
    Ray = 2,
    /// Sun and sky, without anything bouncing.
    Simple = 3,
    /// Brute force. Slow and noisy, but the truth once enough frames are averaged.
    Reference = 0,
}

impl Lighting {
    pub fn from_config(config: &Config) -> Self {
        match config.lighting as u32 {
            0 => Self::Path,
            1 => Self::Ray,
            _ => Self::Simple,
        }
    }
}

/// The shaders count on this number.
const _: () = assert!(materials::WATER == 25);

/// `Frame` in `shaders/common.metal`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Frame {
    camera: View,
    previous: View,
    light: Light,
    jitter: [f32; 4],
    size: [u32; 2],
    index: u32,
    history: u32,
    mode: u32,
    shadows: u32,
    lod_distance: f32,
    view: u32,
    /// 1 if nothing changed for a while, 2 if only time passed while the camera rested.
    is_still: u32,
    light_step: u32,
    /// How many rays towards the sun count while it moves. 0 while it rests.
    sun_rays: u32,
    /// 1 to draw every level of detail in full, without distance-based choices.
    show_all_levels: u32,
    /// 1 to shade water like any other voxel, without waves.
    water_off: u32,
    /// Rays from before this frame went to where the sun no longer is.
    sun_since: u32,
    /// What particles that glow are multiplied by.
    dimmed: f32,
    orb_count: u32,
    /// Frames between two rays of a field while the sun moves.
    sun_pace: u32,
    /// Light that the cache gathered before this frame fell from where the sun no longer is.
    light_since: u32,
    spare: [u32; 2],
    clouds: [f32; 4],
    wind: [f32; 4],
    base: [i32; 4],
    squares: [i32; 4],
    water: [f32; 4],
    wave_places: [[f32; 4]; LAYERS],
    wave_sizes: [[f32; 4]; LAYERS],
    air: [f32; 4],
    /// Sine and cosine of how far the sky has turned, and of the direction in which it does.
    turn: [f32; 4],
    orbs: [OrbView; ORBS],
    rings: [RingView; RING_LEVELS],
}

unsafe impl Pod for Frame {}

/// `FilterStep` in `shaders/denoise.metal`.
#[repr(C)]
#[derive(Clone, Copy)]
struct FilterStep {
    frame: Frame,
    spacing: [u32; 4],
}

unsafe impl Pod for FilterStep {}

/// A light over a place that can be seen from far away. See `show_beacon` in `shaders/post.metal`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Beacon {
    /// Where it stands on the ground, in voxels.
    pub at: [f64; 3],
    /// Linear, not sRGB.
    pub color: [f32; 3],
}

/// Half the width of a beacon, in meters, and how bright it is by day.
const BEACON_WIDTH: f32 = 0.16;
const BEACON_LIGHT: f32 = 7.0;

/// `BeaconStep` in `shaders/post.metal`.
#[repr(C)]
#[derive(Clone, Copy)]
struct BeaconStep {
    frame: Frame,
    at: [f32; 4],
    color: [f32; 4],
}

unsafe impl Pod for BeaconStep {}

/// `Finish` in `shaders/present.metal`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Finish {
    grade: [f32; 4],
    tint: [f32; 4],
    effects: [f32; 4],
}

unsafe impl Pod for Finish {}

/// `ParticleFinish` in `shaders/present.metal`.
#[repr(C)]
#[derive(Clone, Copy)]
struct ParticleFinish {
    frame: Frame,
    finish: Finish,
}

// SAFETY: `repr(C)` around two structures that are `Pod` and come in whole vectors of four.
unsafe impl Pod for ParticleFinish {}

/// `ParticleBloom` in `shaders/post.metal`.
#[repr(C)]
#[derive(Clone, Copy)]
struct ParticleBloom {
    frame: Frame,
    screen: [u32; 2],
    is_toned: f32,
    spare: f32,
}

// SAFETY: `repr(C)` with `Frame` (itself `Pod`) and four 4-byte values after it, so there is no padding.
unsafe impl Pod for ParticleBloom {}

/// How traced pixels become screen pixels. The order is that of the `antialiasing` setting.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Antialiasing {
    /// Stretches every frame on its own.
    Off,
    /// The same, then smooths edges in the finished image. See `shaders/post.metal`.
    Fxaa,
    /// Collects samples over several frames. See `shaders/upscale.metal`.
    Temporal,
}

impl Antialiasing {
    fn from_config(config: &Config) -> Self {
        match config.antialiasing as u32 {
            0 => Self::Off,
            1 => Self::Fxaa,
            _ => Self::Temporal,
        }
    }
}

/// Textures that depend on the resolution. The pairs swap roles every frame: one is this frame's,
/// the other the last one's.
struct Targets {
    screen: (usize, usize),
    size: (usize, usize),
    half: (usize, usize),
    light_step: usize,
    upscaling: Antialiasing,
    color: Texture,
    /// The upscaler compares this frame's with the last one's.
    depth: [Texture; 2],
    /// Where pixels of water meet waves. See `shaders/water.metal`.
    wave_hits: Texture,
    /// As big as the screen. The upscaler needs the last one for the next.
    upscaled: [Texture; 2],
    surfaces: Texture,
    /// Where `Renderer::sun_fields` has what every pixel shows.
    sun: Texture,
    /// Pixels that need a ray towards the sun.
    sun_work: Buffer,
    /// Of the closest rectangles.
    mesh_depth: Texture,
    light: Texture,
    /// What is mirrored by surfaces that do.
    images: Texture,
    half_surfaces: [Texture; 2],
    history: [Texture; 2],
    moments: [Texture; 2],
    blur: [Texture; 2],
    /// The image at ever smaller sizes, and the same added up again from the smallest.
    bloom: [[Texture; 2]; BLOOM_LEVELS],
    /// Between the last two steps, if both are needed.
    finished: Texture,
    /// The image smeared by the camera's motion. See `motion_blur` in `shaders/post.metal`.
    blurred: Texture,
    /// The image with a beacon in it. Only there once one was shown.
    marked: Option<Texture>,
    /// Which particle covers each pixel of the screen, all 0 between two frames. Only there once there
    /// were any.
    dots: Option<Buffer>,
}

impl Targets {
    fn new(
        device: &Device,
        screen: (usize, usize),
        size: (usize, usize),
        upscaling: Antialiasing,
        light_step: usize,
    ) -> Self {
        let half = (size.0.div_ceil(light_step), size.1.div_ceil(light_step));
        let texture = |format, size: (usize, usize)| device.new_texture(format, size.0, size.1);
        let pair = |format| [texture(format, half), texture(format, half)];
        Self {
            screen,
            size,
            half,
            light_step,
            upscaling,
            color: texture(Format::Rgba16Float, size),
            depth: [(); 2].map(|_| texture(Format::R32Float, size)),
            wave_hits: texture(Format::R32Float, size),
            upscaled: [(); 2].map(|_| texture(Format::Rgba16Float, screen)),
            surfaces: texture(Format::Rg32Uint, size),
            sun_work: device.new_zeroed_buffer(20 + size.0 * size.1 * 4),
            sun: texture(Format::R32Uint, size),
            mesh_depth: texture(Format::Depth32Float, size),
            light: texture(Format::Rgba16Float, half),
            images: texture(Format::Rgba16Float, half),
            half_surfaces: pair(Format::Rg32Uint),
            history: pair(Format::Rgba32Float),
            moments: pair(Format::Rg16Float),
            blur: pair(Format::Rgba16Float),
            bloom: std::array::from_fn(|level| {
                let size = bloom_size(screen, level);
                [(); 2].map(|_| texture(Format::Rgba16Float, size))
            }),
            finished: texture(Format::Rgba16Float, screen),
            blurred: texture(Format::Rgba16Float, screen),
            marked: None,
            dots: None,
        }
    }
}

/// Buffers of the light cache. See `shaders/cache.metal`.
struct Cache {
    keys: Buffer,
    sums: Buffer,
    patches: Buffer,
}

impl Cache {
    fn new(device: &Device) -> Self {
        let buffer = |bytes| device.new_zeroed_buffer(CACHE_SLOTS * bytes);
        Self {
            keys: buffer(4),
            sums: buffer(PATCH_SUM_BYTES),
            patches: buffer(PATCH_BYTES),
        }
    }
}

pub struct Renderer {
    device: Device,
    pipelines: Pipelines,
    watcher: Watcher,
    rings: Rings,
    meshes: Meshes,
    holes: Counter,
    cache: Cache,
    /// What is known about sunlight in the world. See `shaders/sun.metal`.
    sun_fields: Buffer,
    materials: Buffer,
    cloud_pattern: Buffer,
    /// See [`waves::picture`].
    wave_picture: Texture,
    wave_height: f32,
    /// Around the camera: how far it is to land along x, and then the waves and shores of
    /// `shaders/water.metal`.
    shore_land: Texture,
    shore_rows: Texture,
    water_columns: Texture,
    wave_tops: Texture,
    /// The highest top of each block.
    wave_highest: Texture,
    /// Models of plants. See `shaders/plants.metal`.
    plants: Buffer,
    targets: Option<Targets>,
    /// The last frame's camera, if its history is still usable.
    previous: Option<Camera>,
    previous_light: Option<Light>,
    /// The same for the sun alone, and the frames since it last moved.
    previous_sun: Option<Light>,
    sun_rests: u32,
    cached_sun: CachedSun,
    /// See `Frame::light_since`.
    light_since: u32,
    /// The frame in which the sun last began to move, and the number of past frames in which it was
    /// about where it is now.
    sun_began: u32,
    sun_stays: u32,
    /// Frames between two rays of a field, see [`sun_pace`].
    sun_pace: u32,
    /// Settings, mood and camera of the last frame.
    last_look: Option<(Config, Mood, Camera)>,
    /// Frames since anything changed that the image shows.
    unchanged: u32,
    /// The same, but time may have passed.
    unchanged_but_time: u32,
    /// Frames since the light last changed.
    settled: u32,
    resting: bool,
    index: u32,
    wind: Wind,
    scale: Scale,
    /// Seconds between frames, smoothed.
    pace: f32,
    beacon: Option<Beacon>,
    particles: Particles,
    heaven: Heaven,
}

impl Renderer {
    pub fn new(device: &Device) -> Result<Self, String> {
        let (wave_picture, wave_height) = waves::picture();
        let materials = parse_materials(DEFAULT_MATERIALS)?;
        Ok(Self {
            pipelines: Pipelines::new(&compile_embedded(device, Math::Fast)?)?,
            watcher: Watcher::default(),
            rings: Rings::new(device),
            meshes: Meshes::new(device, RING_LEVELS + rings::SPARE_SLOTS),
            holes: Counter::new(device),
            cache: Cache::new(device),
            sun_fields: device.new_zeroed_buffer(SUN_SLOTS * SUN_FIELD_BYTES),
            materials: device.new_buffer(&materials),
            particles: Particles::new(device, materials),
            plants: device.new_buffer(&brick_plants::library().shader_data()),
            cloud_pattern: device.new_buffer(&clouds::pattern()),
            wave_picture: device.new_picture(&wave_picture),
            wave_height,
            shore_land: device.new_texture(Format::R8, WATER_MAP_SIDE, WATER_MAP_SIDE),
            shore_rows: device.new_texture(Format::R8, WATER_MAP_SIDE, WATER_MAP_SIDE),
            water_columns: device.new_texture(Format::Rgba16Float, WATER_MAP_SIDE, WATER_MAP_SIDE),
            wave_tops: device.new_texture(
                Format::Rg32Uint,
                WATER_MAP_SIDE / TOP_BLOCK,
                WATER_MAP_SIDE / TOP_BLOCK,
            ),
            wave_highest: device.new_texture(
                Format::R8,
                WATER_MAP_SIDE / TOP_BLOCK,
                WATER_MAP_SIDE / TOP_BLOCK,
            ),
            targets: None,
            previous: None,
            previous_light: None,
            previous_sun: None,
            sun_rests: SUN_FRAMES,
            cached_sun: CachedSun::default(),
            light_since: 0,
            sun_began: 0,
            sun_stays: 0,
            sun_pace: SUN_PACES.0,
            last_look: None,
            unchanged: 0,
            unchanged_but_time: 0,
            settled: 0,
            resting: false,
            index: 0,
            wind: Wind::default(),
            scale: Scale::default(),
            pace: 1.0 / 60.0,
            beacon: None,
            heaven: Heaven::new(device),
            device: device.clone(),
        })
    }

    /// Changes the colors of all materials. The table is in the order of their IDs.
    pub fn set_materials(&mut self, table: &[Material]) {
        // A new buffer, as the GPU may still be reading the old one.
        self.materials = self.device.new_buffer(table);
        if let Err(e) = self.particles.set_materials(&self.device, table) {
            error!("particles keep their colors: {e}");
        }
        self.settled = 0;
        self.unchanged = 0;
        self.unchanged_but_time = 0;
    }

    /// Shows a light over a place from now on, or none.
    pub fn set_beacon(&mut self, beacon: Option<Beacon>) {
        self.beacon = beacon;
    }

    /// Replaces all effects. Those that keep their place in the list also keep how much there is of them.
    pub fn set_effects(&mut self, effects: Vec<Effect>) -> Result<(), String> {
        self.particles.set_effects(&self.device, effects)
    }

    pub fn effects(&self) -> &[Effect] {
        &self.particles.effects
    }

    /// Fills the air around the camera with an effect, by its place in the list. 1 is as much as it was
    /// made for, and 0 is none.
    pub fn set_air(&mut self, effect: usize, amount: f32) {
        self.particles.set_air(effect, amount);
    }

    /// Lets everything of an effect start at once that is made for that.
    pub fn burst(&mut self, effect: usize, place: &Place, config: &Config) {
        self.particles.burst(effect, place, config);
    }

    /// The same for something that goes on, like a torch, until it is stopped.
    pub fn start(&mut self, effect: usize, place: &Place, config: &Config) -> SourceId {
        self.particles.start(effect, place, config)
    }

    /// Says where a source is now. Particles start all along the way there.
    pub fn move_to(&mut self, source: SourceId, place: &Place) {
        self.particles.move_to(source, place);
    }

    /// Nothing new starts. Particles that are there live on.
    pub fn stop(&mut self, source: SourceId) {
        self.particles.stop(source);
    }

    /// Lets time pass slower for particles alone. 0 stops them.
    pub fn set_particle_pace(&mut self, pace: f32) {
        self.particles.pace = pace;
    }

    /// Removes all particles that started at a source, and the sources.
    pub fn clear_particles(&mut self) {
        self.particles.clear();
    }

    /// How many particles from sources there are, with some that may already be gone.
    pub fn particle_count(&self) -> usize {
        self.particles.stored_count()
    }

    /// How many particles are in the air.
    pub fn air_count(&self, config: &Config) -> usize {
        self.particles.air_count(config)
    }

    /// Lets the wind blow for some seconds, and particles fly.
    pub fn blow(&mut self, seconds: f32, config: &Config) {
        self.pace += (seconds - self.pace) * 0.1;
        self.wind.seconds += f64::from(seconds);
        self.wind.blown += f64::from(seconds * config.wind);
        let pace = waves::pace(self.wind.over_water(config));
        self.wind.drift += f64::from(seconds * pace);
        let wind = Wind::TOWARDS.map(|share| share * config.wind_speed());
        self.particles.advance(config, seconds, wind, self.scale);
    }

    /// Empties the world, to fill it with another one whose voxels are of some size.
    pub fn forget_world(&mut self, scale: Scale) {
        self.scale = scale;
        self.rings = Rings::new(&self.device);
        self.meshes = Meshes::new(&self.device, RING_LEVELS + rings::SPARE_SLOTS);
        self.cache = Cache::new(&self.device);
        self.sun_fields = self.device.new_zeroed_buffer(SUN_SLOTS * SUN_FIELD_BYTES);
        self.previous = None;
        self.particles.forget_world();
    }

    /// Whether [`Renderer::apply`] can take another ring before the next frame is drawn.
    pub fn has_room(&self) -> bool {
        self.rings.has_room()
    }

    /// Whether the next ring should be built now, to be ready once there is room for it.
    pub fn wants_ring(&self) -> bool {
        self.rings.will_have_room()
    }

    /// Replaces a ring of the world, starting with the next frame.
    pub fn apply(&mut self, update: RingUpdate) {
        self.unchanged = 0;
        self.unchanged_but_time = 0;
        self.rings.apply(update);
    }

    /// Like [`Renderer::apply`], for when the GPU is idle. Returns brick slots no longer used.
    pub fn apply_now(&mut self, update: RingUpdate) -> Vec<u32> {
        let mut unused = self.finish_rings();
        self.apply(update);
        unused.extend(self.finish_rings());
        unused
    }

    /// Finishes the ring that [`Renderer::apply`] started with, for when the GPU is idle. Returns
    /// brick slots no longer used.
    pub fn finish_rings(&mut self) -> Vec<u32> {
        self.rings.retire_all()
    }

    /// How much of the world around a place is loaded, from 0 to 1. `levels` is how many rings of
    /// detail are wanted.
    pub fn coverage(&self, at: [i32; 3], levels: usize) -> f32 {
        self.rings.coverage(at, levels)
    }

    /// What is loaded of every level of detail around a place.
    pub fn ring_states(&self, at: [i32; 3]) -> Vec<RingState> {
        self.rings.states(at, |slot| self.meshes.used_room(slot))
    }

    /// The voxel at a world position, or `None` if it is not loaded at full detail.
    pub fn voxel(&self, at: [i32; 3]) -> Option<Voxel> {
        self.rings.find(at)
    }

    /// Counts holes in every frame from now on, with a ray for one pixel in `spacing` along each
    /// axis. The debug view for holes always counts them.
    pub fn count_holes(&mut self, spacing: Option<u32>) {
        self.holes.on = spacing.is_some();
        self.holes.spacing = spacing.unwrap_or(1).max(1);
    }

    /// The holes in the image from four frames ago, if they were counted.
    pub fn holes(&self) -> Option<Holes> {
        self.holes.latest()
    }

    /// Recompiles the shaders if their source changed. Broken shaders are logged and the last
    /// working ones stay in use.
    pub fn reload_shaders(&mut self) {
        let Some(source) = self.watcher.poll() else {
            return;
        };
        let compiled = self.device.compile(&source, Math::Fast);
        match compiled.and_then(|library| Pipelines::new(&library)) {
            Ok(pipelines) => {
                self.pipelines = pipelines;
                self.previous = None;
                info!("shaders reloaded");
            }
            Err(e) => error!("shaders not reloaded: {e}"),
        }
    }

    /// Records one frame into `output`. Returns brick slots that the world no longer uses.
    ///
    /// No more than three frames may be unfinished on the GPU at any time.
    pub fn draw(
        &mut self,
        commands: &mut Commands,
        (config, mood): (&Config, &Mood),
        lighting: Lighting,
        camera: &Camera,
        output: &Texture,
    ) -> Vec<u32> {
        let _span = trace::span(Lane::Main, "Bild aufbauen");
        let screen = output.size();
        let upscaling = Antialiasing::from_config(config);
        let size = (
            scaled(screen.0, config.render_scale),
            scaled(screen.1, config.render_scale),
        );
        // Light changes slowly across the image, so it does not need more than about 500 rows.
        let light_step = match lighting {
            Lighting::Reference => 1,
            _ => (size.1 / LIGHT_ROWS).max(2),
        };
        let fits = |t: &Targets| {
            (t.size, t.screen) == (size, screen)
                && (t.upscaling, t.light_step) == (upscaling, light_step)
        };
        if !self.targets.as_ref().is_some_and(fits) {
            self.targets = Some(Targets::new(
                &self.device,
                screen,
                size,
                upscaling,
                light_step,
            ));
            self.previous = None;
        }
        if let (Some(_), Some(targets)) = (self.beacon, &mut self.targets) {
            targets.marked.get_or_insert_with(|| {
                self.device
                    .new_texture(Format::Rgba16Float, screen.0, screen.1)
            });
        }
        let mut starting = Starting::default();
        if let (true, Some(targets)) = (self.particles.shows(config), &mut self.targets) {
            starting = self.particles.prepare(config, camera, self.scale);
            let bytes = screen.0 * screen.1 * 4;
            targets
                .dots
                .get_or_insert_with(|| self.device.new_zeroed_buffer(bytes));
        }
        let targets = self.targets.as_ref().expect("just created");

        let light = Light::new(config, mood);
        let air = Air::new(config, mood);
        // Compared with the last frame: light that changes slowly, as with the time of day, is
        // followed at the usual pace. Only a jump, like a time set by hand, makes the light cache
        // and the history forget quickly, which shows as noise for a moment.
        let sun_step = self
            .previous_light
            .map_or(0.0, |old| light.sun_distance(&old));
        if self
            .previous_light
            .is_some_and(|old| light.is_close_to(&old))
        {
            self.settled = self.settled.saturating_add(1);
        } else {
            self.settled = 0;
        }
        // Paths end at patches that they trust, and never look at those again. Out of view, such a
        // patch would hand on the light of another sun until it expires. The next frame is the first
        // whose samples are all new, as half of the patches have some from the last one.
        if self.cached_sun.is_outdated(config, &light) {
            self.light_since = self.index.wrapping_add(1);
        }
        self.previous_light = Some(light);
        if self.previous_sun.is_none_or(|old| light.same_sun(&old)) {
            self.previous_sun = self.previous_sun.or(Some(light));
            self.sun_rests = self.sun_rests.saturating_add(1);
        } else {
            self.previous_sun = Some(light);
            if self.sun_rests >= SUN_FRAMES {
                self.sun_began = self.index;
            }
            self.sun_rests = 0;
        }
        let light_changes = self.settled < SETTLE_FRAMES;
        let look = Some((config.clone(), *mood, *camera));
        self.unchanged = if look == self.last_look {
            self.unchanged.saturating_add(1)
        } else {
            0
        };
        let timeless = |look: &(Config, Mood, Camera)| {
            let config = Config {
                time: 0.0,
                ..look.0.clone()
            };
            (config, look.1, look.2)
        };
        self.unchanged_but_time =
            if look.as_ref().map(timeless) == self.last_look.as_ref().map(timeless) {
                self.unchanged_but_time.saturating_add(1)
            } else {
                0
            };
        // Other views show something else entirely. Nothing of the last image fits.
        let view = |look: &(Config, Mood, Camera)| (look.0.debug_view, look.0.lighting);
        if self.last_look.as_ref().map(view) != look.as_ref().map(view) {
            self.previous = None;
        }
        self.last_look = look;

        let base = camera.voxel().map(|v| v.div_euclid(BASE_STEP) * BASE_STEP);
        let aspect = size.0 as f32 / size.1 as f32;
        let sun_moves = self.sun_rests < SUN_FRAMES;
        // As many rays as fit into the time in which the sun hardly moves.
        let stay = (SUN_DRIFT / sun_step.max(1e-6)) as u32;
        self.sun_stays = self.sun_stays.saturating_add(1).min(stay);
        // After a jump, the sun rests at once, and shadows must follow as quickly as before.
        if sun_step > 0.0 {
            self.sun_pace = sun_pace(stay, self.sun_pace);
        }
        let sun_since = if !sun_moves {
            self.index.saturating_sub(self.sun_rests)
        } else if self.index.saturating_sub(self.sun_began) > 2 * self.sun_pace {
            self.index - 2 * self.sun_pace
        } else {
            // Everything in view still waits for its first ray to the moving sun.
            0
        };
        // A moving sun alone does not stop light from averaging over many frames, only over fewer
        // than it takes the sun to move a degree.
        let steady = self.previous == Some(*camera) && !light_changes;
        let rests = steady && !sun_moves;
        let sun_history = match sun_step {
            step if sun_moves && step > 0.0 => {
                ((SUN_DRIFT / step) as u32).clamp(MOVING_HISTORY, RESTING_HISTORY)
            }
            _ => RESTING_HISTORY,
        };
        let jitter_at = |index| match upscaling {
            Antialiasing::Off | Antialiasing::Fxaa => [0.0; 2],
            Antialiasing::Temporal => Camera::jitter(index),
        };
        let jitter = jitter_at(self.index);
        let old_jitter = jitter_at(self.index.wrapping_sub(1));
        // Voxels much smaller than a pixel only flicker.
        let finest = screen.1 as f32 / (2.0 * (camera.fov * 0.5).tan()) * FINEST_VOXELS;
        let is_still = rests && self.unchanged >= STILL_FRAMES;
        // Only the time of day moves the light, and slowly.
        let drifts = !is_still && steady && self.unchanged_but_time >= STILL_FRAMES;
        let around = self.rings.find(camera.voxel()).unwrap_or(materials::AIR);
        let submerged = around == materials::WATER;
        let is_clear = submerged || around == materials::AIR || is_plant(around);
        let inside = (!is_clear).then_some(around);
        let wind = self.wind.of(config);
        let waves = Waves::new(
            [wind[0], wind[1]],
            self.wind.over_water(config),
            self.wind.drift,
            base,
            self.scale,
            self.wave_height,
        );
        let water_off = config.water_off > 0.0;
        // Only a camera that moved smears anything, and views that explain the image show none.
        let smears = self.previous.is_some_and(|old| old != *camera)
            && config.motion_blur > 0.0
            && config.debug_view == 0.0;
        // From the middle of the image to its corners.
        let half = (camera.fov * 0.5).tan();
        let reach = half.hypot(half * aspect).atan();
        let sight = (camera.forward(), reach);
        let (orbs, orb_count) = self.heaven.views(config.time, config.sun_angle, sight);
        let frame = Frame {
            camera: camera.view(base, aspect),
            previous: self.previous.unwrap_or(*camera).view(base, aspect),
            light,
            jitter: [jitter[0], jitter[1], old_jitter[0], old_jitter[1]],
            size: [size.0 as u32, size.1 as u32],
            index: self.index,
            history: match self.previous {
                None => 0,
                Some(_) if !steady => MOVING_HISTORY,
                Some(_) if !self.resting => STOPPING_HISTORY,
                Some(_) => sun_history,
            },
            mode: lighting as u32,
            shadows: u32::from(config.shadows > 0.0),
            lod_distance: if config.lod_off > 0.0 {
                f32::INFINITY
            } else {
                (LOD_DISTANCE * config.lod).min(finest)
            },
            view: config.debug_view as u32,
            is_still: if is_still { 1 } else { 2 * u32::from(drifts) },
            light_step: targets.light_step as u32,
            sun_rays: if sun_moves {
                (self.sun_stays / self.sun_pace).clamp(1, SUN_MOVING)
            } else {
                0
            },
            show_all_levels: u32::from(config.lod_off > 0.0),
            water_off: u32::from(water_off),
            sun_since,
            dimmed: 1.0 / light.adaptation(),
            orb_count: orb_count as u32,
            sun_pace: self.sun_pace,
            light_since: self.light_since,
            spare: [0; 2],
            clouds: [
                air.clouds,
                cloud_origin(base[0], self.wind.blown, self.scale),
                cloud_origin(base[2], 0.0, self.scale),
                base[1] as f32,
            ],
            wind,
            base: [base[0], base[1], base[2], self.scale.parts()],
            squares: {
                let width = brick_plants::spacing(self.scale);
                let [x, z] = [base[0], base[2]];
                let rest = x.rem_euclid(width) | z.rem_euclid(width) << 16;
                [x.div_euclid(width), z.div_euclid(width), rest, width]
            },
            water: [
                f32::from(submerged),
                // Waves wash up the shore every few seconds.
                (self.wind.drift * 0.9).rem_euclid(std::f64::consts::TAU) as f32,
                foam(self.wind.over_water(config)),
                0.0,
            ],
            wave_places: waves.places,
            wave_sizes: waves.sizes,
            air: [
                air.fog,
                air.clear,
                f32::from(upscaling == Antialiasing::Temporal),
                if smears { config.motion_blur } else { 0.0 },
            ],
            turn: sky::turn(config.time, config.sun_angle),
            orbs,
            rings: self.rings.views(base, rings_for(config, self.scale)),
        };
        let shows_holes = frame.view == VIEW_HOLES;
        let counts_holes = shows_holes || self.holes.on;
        let holes_place = self.holes.advance(self.index, counts_holes);
        let new = self.index as usize % 2;
        let old = 1 - new;
        let fresh = std::mem::take(&mut self.rings.fresh);
        let missing = self.rings.missing_meshes();
        let next = self.rings.next_mesh();
        let drawing = (&self.pipelines.draw_heaven, &self.pipelines.draw_band);
        self.heaven.draw(commands, drawing, self.wind.seconds);
        let Self {
            pipelines,
            rings:
                Rings {
                    cells,
                    bricks,
                    water,
                    ..
                },
            cache,
            sun_fields,
            materials,
            cloud_pattern,
            wave_picture,
            plants,
            shore_land,
            shore_rows,
            water_columns,
            wave_tops,
            wave_highest,
            heaven:
                Heaven {
                    pictures: sky_pictures,
                    ..
                },
            ..
        } = &*self;
        let half_surfaces = &targets.half_surfaces[new];
        let surfaces = &targets.surfaces;
        for slot in fresh {
            self.meshes.clear(slot);
        }
        let spacing = brick_plants::spacing(self.scale);
        commands.step("Rechtecke bauen");
        for step in missing {
            self.meshes
                .build(commands, pipelines, &self.rings, step, spacing);
        }

        let rested = rests && self.unchanged >= RESTED_FRAMES;
        // Halves paths along both axes.
        let share =
            (self.pace * 60.0).clamp(FEWEST_PATHS, 1.0).sqrt() * if rested { 0.5 } else { 1.0 };
        let paths = |count: usize| (count as f32 * share).round() as usize;
        let cache_paths = (paths(CACHE_PATHS.0), paths(CACHE_PATHS.1));

        let images = (surfaces, &targets.mesh_depth);
        commands.step("Rechtecke zeichnen");
        self.meshes.draw(
            commands,
            pipelines,
            (&self.rings, plants),
            images,
            &frame,
            inside,
        );
        commands.step("Licht");
        commands.dispatch(
            &pipelines.pick,
            targets.half,
            &[],
            &[surfaces, half_surfaces],
            &frame.light_step,
        );
        let (sun, sun_work) = (&targets.sun, &targets.sun_work);
        commands.step("Schatten");
        commands.dispatch_alongside(&pipelines.prepare_sun, (1, 1), &[sun_work], &[], &0u32);
        commands.dispatch(
            &pipelines.find_sun,
            size,
            &[sun_fields, sun_work],
            &[surfaces, sun],
            &frame,
        );
        commands.dispatch(&pipelines.prepare_sun, (1, 1), &[sun_work], &[], &1u32);
        commands.barrier();
        commands.dispatch_indirect(
            &pipelines.trace_sun,
            (sun_work, 0),
            64,
            &[cells, bricks, plants, sun_fields, sun_work],
            &[surfaces, sun],
            &frame,
        );
        // Light only needs what was found first, not every pixel.
        commands.step("Licht");
        commands.dispatch_alongside(
            &pipelines.trace_light,
            targets.half,
            &[
                cells,
                bricks,
                materials,
                &cache.keys,
                &cache.patches,
                cloud_pattern,
                plants,
            ],
            &[half_surfaces, &targets.light, &targets.images, sky_pictures],
            &frame,
        );
        commands.dispatch(
            &pipelines.accumulate,
            targets.half,
            &[],
            &[
                &targets.light,
                half_surfaces,
                &targets.half_surfaces[old],
                &targets.history[old],
                &targets.moments[old],
                &targets.history[new],
                &targets.moments[new],
                &targets.blur[0],
            ],
            &frame,
        );
        let blurs = match lighting {
            _ if config.denoise_off > 0.0 => 0,
            Lighting::Path => BLUR_SPACINGS.len(),
            // Only the edges of shadows are noisy.
            Lighting::Ray | Lighting::Simple => 1,
            Lighting::Reference => 0,
        };
        commands.step("Entrauschen");
        for (i, spacing) in BLUR_SPACINGS.into_iter().take(blurs).enumerate() {
            commands.dispatch(
                &pipelines.blur,
                targets.half,
                &[],
                &[
                    &targets.blur[i % 2],
                    half_surfaces,
                    &targets.blur[(i + 1) % 2],
                ],
                &FilterStep {
                    frame,
                    spacing: [spacing; 4],
                },
            );
        }
        if !water_off {
            commands.step("Wasser");
            let water_map = (WATER_MAP_SIDE, WATER_MAP_SIDE);
            commands.dispatch(
                &pipelines.shore_land,
                water_map,
                &[cells, bricks],
                &[shore_land],
                &frame,
            );
            commands.dispatch(
                &pipelines.shore_rows,
                water_map,
                &[],
                &[shore_land, shore_rows],
                &0u32,
            );
            commands.dispatch(
                &pipelines.water_columns,
                water_map,
                &[water],
                &[shore_rows, wave_picture, water_columns],
                &frame,
            );
            commands.dispatch(
                &pipelines.pack_tops,
                (WATER_MAP_SIDE / TOP_BLOCK, WATER_MAP_SIDE / TOP_BLOCK),
                &[],
                &[water_columns, wave_tops, wave_highest],
                &0u32,
            );
            commands.dispatch(
                &pipelines.find_waves,
                size,
                &[],
                &[
                    &targets.surfaces,
                    wave_tops,
                    wave_highest,
                    &targets.wave_hits,
                ],
                &frame,
            );
        }
        commands.step("Bild zusammensetzen");
        commands.dispatch(
            &pipelines.compose,
            size,
            &[
                cells,
                bricks,
                materials,
                &cache.keys,
                &cache.patches,
                cloud_pattern,
                water,
                sun_fields,
            ],
            &[
                &targets.blur[blurs % 2],
                surfaces,
                half_surfaces,
                &targets.images,
                &targets.color,
                &targets.depth[new],
                wave_picture,
                sun,
                water_columns,
                &targets.wave_hits,
                sky_pictures,
            ],
            &frame,
        );
        if counts_holes {
            commands.step("Löcher suchen");
            let spacing = if shows_holes { 1 } else { self.holes.spacing };
            // Other pixels in every frame, so that none is never looked at.
            let shift = [self.index, self.index / spacing].map(|i| i % spacing);
            commands.dispatch(
                &pipelines.find_holes,
                (
                    size.0.div_ceil(spacing as usize),
                    size.1.div_ceil(spacing as usize),
                ),
                &[cells, bricks, &self.holes.counts],
                &[surfaces, &targets.color],
                &HolesStep {
                    frame,
                    grid: [spacing, shift[0], shift[1], holes_place as u32],
                },
            );
        }
        commands.step("Hochskalieren");
        let image = match upscaling {
            Antialiasing::Temporal => {
                commands.dispatch(
                    &pipelines.upscale,
                    screen,
                    &[],
                    &[
                        &targets.color,
                        &targets.depth[new],
                        &targets.depth[old],
                        &targets.upscaled[old],
                        &targets.upscaled[new],
                    ],
                    &frame,
                );
                &targets.upscaled[new]
            }
            Antialiasing::Off | Antialiasing::Fxaa => &targets.color,
        };
        // What the next frames need has time while the image is finished.
        commands.step("Rechtecke bauen");
        if let Some(step) = next {
            self.meshes
                .build(commands, pipelines, &self.rings, step, spacing);
        }
        commands.step("Licht-Cache");
        if matches!(lighting, Lighting::Path | Lighting::Ray) && config.cache_off == 0.0 {
            commands.dispatch_alongside(
                &pipelines.update_cache,
                cache_paths,
                &[
                    cells,
                    bricks,
                    materials,
                    &cache.keys,
                    &cache.sums,
                    &cache.patches,
                ],
                &[surfaces],
                &frame,
            );
            let history = if light_changes {
                CACHE_HISTORY_CHANGING
            } else {
                CACHE_HISTORY
            };
            // One half of the patches per frame.
            commands.dispatch(
                &pipelines.resolve_cache,
                (CACHE_SLOTS / 2, 1),
                &[&cache.keys, &cache.sums, &cache.patches],
                &[],
                &[
                    f32::from_bits(self.index),
                    history,
                    f32::from_bits(self.light_since),
                    0.0,
                ],
            );
        }
        let is_toned = f32::from(upscaling == Antialiasing::Temporal);
        // Views that explain the image must show exact colors.
        let effect = |strength: f32| {
            if config.debug_view > 0.0 {
                0.0
            } else {
                strength
            }
        };
        let bloom = effect(config.bloom);
        // Before bloom and the final image, so that they see the smeared picture. The upscaler has
        // had its turn, so the smear does not get into the history.
        let (image, is_toned) = if smears {
            commands.step("Bewegungsunschärfe");
            commands.dispatch(
                &pipelines.motion_blur,
                screen,
                &[],
                &[image, &targets.depth[new], &targets.blurred],
                &frame,
            );
            (&targets.blurred, 0.0)
        } else {
            (image, is_toned)
        };
        // Views that explain the image show only what is in the world.
        let beacon = self.beacon.filter(|_| config.debug_view == 0.0);
        let (image, is_toned) = if let (Some(beacon), Some(marked)) = (beacon, &targets.marked) {
            commands.step("Wegpunkt");
            let local = |a: usize| (beacon.at[a] - f64::from(base[a])) as f32;
            let light = BEACON_LIGHT / light.adaptation();
            let [r, g, b] = beacon.color.map(|c| c * light);
            commands.dispatch(
                &pipelines.show_beacon,
                screen,
                &[],
                &[image, &targets.depth[new], marked],
                &BeaconStep {
                    frame,
                    at: [
                        local(0),
                        local(1),
                        local(2),
                        BEACON_WIDTH / self.scale.meters(),
                    ],
                    color: [r, g, b, (self.wind.seconds % 3600.0) as f32],
                },
            );
            (marked, 0.0)
        } else {
            (image, is_toned)
        };
        // They only go into what comes behind the upscaler, which would turn small things that move into
        // trails.
        let dots = targets.dots.as_ref();
        let dots = dots.filter(|_| self.particles.shows(config));
        if let Some(dots) = dots {
            commands.step("Partikel");
            // Rain and snow do not fall in water.
            let view = (config, camera, self.scale, !submerged);
            let pixels = (dots, &targets.depth[new], screen);
            let world = (&frame, &self.rings, starting);
            self.particles
                .find(commands, pipelines, view, world, pixels);
        }
        commands.step("Bloom");
        if bloom > 0.0 {
            let levels = &targets.bloom;
            for (level, [small, _]) in levels.iter().enumerate() {
                let (source, is_toned) = match level {
                    0 => (image, is_toned),
                    _ => (&levels[level - 1][0], 0.0),
                };
                let size = bloom_size(screen, level);
                let textures = [source, small];
                if let (0, Some(dots), true) = (level, dots, self.particles.glows(config)) {
                    commands.dispatch(
                        &pipelines.bloom_particles,
                        size,
                        &[dots, &self.particles.colors],
                        &[source, small, &targets.depth[new]],
                        &ParticleBloom {
                            frame,
                            screen: [screen.0 as u32, screen.1 as u32],
                            is_toned,
                            spare: 0.0,
                        },
                    );
                    continue;
                }
                if level > 0 {
                    commands.barrier();
                }
                commands.dispatch_alongside(&pipelines.bloom_down, size, &[], &textures, &is_toned);
            }
            for level in (0..BLOOM_LEVELS - 1).rev() {
                let coarser = match level + 2 {
                    BLOOM_LEVELS => &levels[level + 1][0],
                    _ => &levels[level + 1][1],
                };
                let [small, sum] = &levels[level];
                let size = bloom_size(screen, level);
                let textures = [small, coarser, sum];
                commands.dispatch(&pipelines.bloom_up, size, &[], &textures, &0u32);
            }
        }
        let smooths = upscaling == Antialiasing::Fxaa;
        let sharpness = effect(config.sharpness);
        let needs_polish = smooths || sharpness > 0.0;
        let finished = if needs_polish {
            &targets.finished
        } else {
            output
        };
        commands.step("Abschluss");
        let finish = Finish {
            grade: [
                config.exposure * light.adaptation(),
                config.saturation * mood.saturation,
                is_toned,
                0.0,
            ],
            tint: [
                mood.tint[0],
                mood.tint[1],
                mood.tint[2],
                (mood.vignette + effect(config.vignette)).min(1.0),
            ],
            effects: [
                bloom * BLOOM_SHARE,
                effect(config.fringes),
                effect(config.grain),
                // Standing grain uses the same seed in every frame.
                if config.grain_still > 0.0 {
                    0.0
                } else {
                    f32::from_bits(self.index)
                },
            ],
        };
        let bloomed = &targets.bloom[0][1];
        if let Some(dots) = dots {
            commands.dispatch(
                &pipelines.finish_particles,
                screen,
                &[dots, &self.particles.colors],
                &[image, finished, bloomed, &targets.depth[new]],
                &ParticleFinish { frame, finish },
            );
        } else {
            let textures = [image, finished, bloomed];
            commands.dispatch(&pipelines.finish, screen, &[], &textures, &finish);
        }
        if needs_polish {
            let constants = [f32::from(smooths), sharpness];
            let textures = [&targets.finished, output];
            commands.dispatch(&pipelines.polish, screen, &[], &textures, &constants);
        }

        self.previous = Some(*camera);
        self.resting = steady;
        self.index = self.index.wrapping_add(1);
        self.rings.advance()
    }
}

/// Frames between two rays of a field while the sun moves, if it stays about where it is for `stay`
/// frames. The slower it is, the longer fields can wait. `last` is what it was in the last frame: it
/// only gets longer with some room, so that uneven frames do not make it go back and forth.
fn sun_pace(stay: u32, last: u32) -> u32 {
    let longest = |stay: u32| match stay / SUN_FEWEST {
        0 => SUN_PACES.0,
        frames => (1 << frames.ilog2()).clamp(SUN_PACES.0, SUN_PACES.1),
    };
    longest(stay).min(last.max(longest(stay / 5 * 4)))
}

/// What the wind has done so far.
#[derive(Default)]
struct Wind {
    /// How far it has carried clouds, in meters.
    blown: f64,
    seconds: f64,
    /// For how many seconds water has moved, if it always did so at its full speed.
    drift: f64,
}

impl Wind {
    /// Wind speed that bends plants as far as they go.
    const STRONGEST: f32 = 14.0;
    /// Where it blows: towards positive x, like the clouds, and a little to the side.
    const TOWARDS: [f32; 2] = [0.95, 0.31];

    /// In m/s. There is none before it has started to blow.
    fn speed(&self, config: &Config) -> f32 {
        if self.seconds > 0.0 {
            config.wind_speed()
        } else {
            0.0
        }
    }

    /// What water feels of it. Storms are for the eyes, and must not turn lakes into rapids.
    fn over_water(&self, config: &Config) -> f32 {
        if self.seconds > 0.0 {
            config.wind * (1.0 + 0.6 * config.storm)
        } else {
            0.0
        }
    }

    /// As shaders need it.
    fn of(&self, config: &Config) -> [f32; 4] {
        let strength = (self.speed(config) / Self::STRONGEST).min(1.0).sqrt();
        let [x, z] = Self::TOWARDS;
        // Starts over every hour, to stay exact.
        [x, z, strength, (self.seconds % 3600.0) as f32]
    }
}

/// Where the base of shader positions lies in the pattern of clouds. The pattern repeats after some
/// hundred kilometers, so that numbers stay small enough to be exact.
fn cloud_origin(base: i32, wind: f64, scale: Scale) -> f32 {
    // A multiple of `CLOUD_CELL` in `shaders/sky.metal`.
    const PERIOD: f64 = 11.2 * clouds::PERIOD as f64;
    let meters = f64::from(scale.meters());
    ((f64::from(base) * meters - wind).rem_euclid(PERIOD) / meters) as f32
}

/// How much foam the wind makes out at sea, from 0 to 1. Only strong wind breaks waves.
fn foam(wind: f32) -> f32 {
    ((wind - 7.0) / 30.0).clamp(0.0, 1.0).sqrt()
}

/// Size of the image for bloom. Each level is half as large as the one before.
fn bloom_size(screen: (usize, usize), level: usize) -> (usize, usize) {
    let shrink = |size: usize| (size >> (level + 2)).max(1);
    (shrink(screen.0), shrink(screen.1))
}

fn scaled(size: usize, scale: f32) -> usize {
    ((size as f32 * scale).round() as usize).max(1)
}

/// How many rings it takes to see as far as the settings want. Each doubles the distance.
pub fn rings_for(config: &Config, scale: Scale) -> usize {
    // The setting counts rings of 128 cells with voxels of 5 cm.
    let wider = RING_CELLS as f32 / 128.0;
    let rings = config.view - (wider * scale.meters() / 0.05).log2();
    (rings.ceil() as usize).clamp(1, RING_LEVELS)
}

#[cfg(test)]
#[path = "lib.tests.rs"]
mod tests;
