//! The renderer: ray traces the rings of the world, keeps light in a cache, and
//! turns the result into an image.

mod camera;
mod rings;
mod shaders;
mod sky;

pub use camera::Camera;
pub use rings::{RingView, Rings};
pub use shaders::compile_embedded;

use bs_core::{Config, Mood, Pod, error, info};
use bs_gpu::{Buffer, Commands, Device, Format, Math, Texture, Upscaler, UpscalerInput};
use bs_world::{DEFAULT_MATERIALS, Material, RING_LEVELS, RingUpdate, Voxel, parse_materials};
use camera::View;
use shaders::{Pipelines, Watcher};
use sky::Light;

/// Past frames to average while the camera moves. Longer is smoother, but trails more.
const MOVING_HISTORY: u32 = 16;
/// In the first frame after it stops, so that what trailed behind fades quickly.
const STOPPING_HISTORY: u32 = 4;
/// And while it rests, when nothing in view changes.
const RESTING_HISTORY: u32 = 1024;
/// Pixels between taps in each blur pass.
const BLUR_SPACINGS: [u32; 2] = [1, 3];
/// Paths per frame that refine the light cache.
const CACHE_PATHS: (usize, usize) = (320, 180);
/// Same as `CACHE_SLOTS` in `shaders/cache.metal`, and the sizes of the structures there.
const CACHE_SLOTS: usize = 1 << 20;
const PATCH_BYTES: usize = 32;
const PATCH_SUM_BYTES: usize = 24;
/// Shaders count positions from a point that moves in steps of this many voxels.
const BASE_STEP: i32 = 256;
/// How far the finest voxels reach at full quality, in voxels. Rings must be filled this far.
const LOD_DISTANCE: f32 = 380.0;
/// Samples that the light cache averages over: normally, and while the light changes.
const CACHE_HISTORY: f32 = 160.0;
const CACHE_HISTORY_CHANGING: f32 = 24.0;
/// Frames it takes for a change of light to settle.
const SETTLE_FRAMES: u32 = 40;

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
    cache_history: f32,
    view: u32,
    is_still: u32,
    padding: [u32; 2],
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

/// `Finish` in `shaders/present.metal`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Finish {
    grade: [f32; 4],
    tint: [f32; 4],
}

unsafe impl Pod for Finish {}

/// How traced pixels become screen pixels. The order is that of the `upscaler` setting.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Upscaling {
    /// Stretches every frame on its own.
    Stretch,
    /// Collects samples over several frames. See `shaders/upscale.metal`.
    Own,
    MetalFx,
}

/// Textures that depend on the resolution. The pairs swap roles every frame: one is this frame's,
/// the other the last one's.
struct Targets {
    screen: (usize, usize),
    size: (usize, usize),
    half: (usize, usize),
    upscaling: Upscaling,
    metalfx: Option<Upscaler>,
    color: Texture,
    /// The upscaler compares this frame's with the last one's.
    depth: [Texture; 2],
    motion: Texture,
    /// As big as the screen. Our own upscaler needs the last one for the next.
    upscaled: [Texture; 2],
    surfaces: Texture,
    light: Texture,
    half_surfaces: [Texture; 2],
    history: [Texture; 2],
    moments: [Texture; 2],
    blur: [Texture; 2],
}

impl Targets {
    fn new(
        device: &Device,
        screen: (usize, usize),
        size: (usize, usize),
        upscaling: Upscaling,
    ) -> Self {
        let half = (size.0.div_ceil(2), size.1.div_ceil(2));
        let texture = |format, size: (usize, usize)| device.new_texture(format, size.0, size.1);
        let pair = |format| [texture(format, half), texture(format, half)];
        Self {
            screen,
            size,
            half,
            upscaling,
            metalfx: (upscaling == Upscaling::MetalFx)
                .then(|| Upscaler::new(device, size, screen))
                .flatten(),
            color: texture(Format::Rgba16Float, size),
            depth: [(); 2].map(|_| texture(Format::R32Float, size)),
            motion: texture(Format::Rg16Float, size),
            upscaled: [(); 2].map(|_| texture(Format::Rgba16Float, screen)),
            surfaces: texture(Format::Rg32Uint, size),
            light: texture(Format::Rgba16Float, half),
            half_surfaces: pair(Format::Rg32Uint),
            history: pair(Format::Rgba32Float),
            moments: pair(Format::Rg16Float),
            blur: pair(Format::Rgba16Float),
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
    cache: Cache,
    materials: Buffer,
    targets: Option<Targets>,
    /// The last frame's camera, if its history is still usable.
    previous: Option<Camera>,
    previous_light: Option<Light>,
    /// Settings, mood and camera of the last frame.
    last_look: Option<(Config, Mood, Camera)>,
    /// Frames since anything changed that the image shows.
    unchanged: u32,
    /// Frames since the light last changed.
    settled: u32,
    resting: bool,
    index: u32,
}

impl Renderer {
    pub fn new(device: &Device) -> Result<Self, String> {
        Ok(Self {
            pipelines: Pipelines::new(&compile_embedded(device, Math::Fast)?)?,
            watcher: Watcher::default(),
            rings: Rings::new(device),
            cache: Cache::new(device),
            materials: device.new_buffer(&parse_materials(DEFAULT_MATERIALS)?),
            targets: None,
            previous: None,
            previous_light: None,
            last_look: None,
            unchanged: 0,
            settled: 0,
            resting: false,
            index: 0,
            device: device.clone(),
        })
    }

    /// Changes the colors of all materials. The table is in the order of their IDs.
    pub fn set_materials(&mut self, table: &[Material]) {
        // A new buffer, as the GPU may still be reading the old one.
        self.materials = self.device.new_buffer(table);
        self.settled = 0;
        self.unchanged = 0;
    }

    /// Empties the world, to fill it with another one.
    pub fn forget_world(&mut self) {
        self.rings = Rings::new(&self.device);
        self.cache = Cache::new(&self.device);
        self.previous = None;
    }

    /// Whether [`Renderer::apply`] can take another ring before the next frame is drawn.
    pub fn has_room(&self) -> bool {
        self.rings.has_room()
    }

    /// Replaces a ring of the world, starting with the next frame.
    pub fn apply(&mut self, update: RingUpdate) {
        self.unchanged = 0;
        self.rings.apply(update);
    }

    /// Like [`Renderer::apply`], for when the GPU is idle. Returns brick slots no longer used.
    pub fn apply_now(&mut self, update: RingUpdate) -> Vec<u32> {
        self.rings.apply(update);
        self.rings.retire_all()
    }

    /// The voxel at a world position, or `None` if it is not loaded at full detail.
    pub fn voxel(&self, at: [i32; 3]) -> Option<Voxel> {
        self.rings.find(at)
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
        let screen = output.size();
        let scale = config.render_scale;
        let size = (scaled(screen.0, scale), scaled(screen.1, scale));
        let upscaling = match config.upscaler as u32 {
            0 => Upscaling::Stretch,
            1 => Upscaling::Own,
            _ => Upscaling::MetalFx,
        };
        let fits = |t: &Targets| t.size == size && t.screen == screen && t.upscaling == upscaling;
        if !self.targets.as_ref().is_some_and(fits) {
            self.targets = Some(Targets::new(&self.device, screen, size, upscaling));
            self.previous = None;
        }
        let targets = self.targets.as_ref().expect("just created");

        let light = Light::new(config, mood);
        // Compare with the light of the last change, so that slow changes count as well.
        if self
            .previous_light
            .is_some_and(|old| light.is_close_to(&old))
        {
            self.settled = self.settled.saturating_add(1);
        } else {
            self.previous_light = Some(light);
            self.settled = 0;
        }
        let light_changes = self.settled < SETTLE_FRAMES;
        let look = Some((config.clone(), *mood, *camera));
        self.unchanged = if look == self.last_look {
            self.unchanged.saturating_add(1)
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
        let rests = self.previous == Some(*camera) && !light_changes;
        let jitter_at = |index| match upscaling {
            Upscaling::Stretch => [0.0; 2],
            _ => Camera::jitter(index),
        };
        let jitter = jitter_at(self.index);
        let old_jitter = jitter_at(self.index.wrapping_sub(1));
        let frame = Frame {
            camera: camera.view(base, aspect),
            previous: self.previous.unwrap_or(*camera).view(base, aspect),
            light,
            jitter: [jitter[0], jitter[1], old_jitter[0], old_jitter[1]],
            size: [size.0 as u32, size.1 as u32],
            index: self.index,
            history: match self.previous {
                None => 0,
                Some(_) if !rests => MOVING_HISTORY,
                Some(_) if !self.resting => STOPPING_HISTORY,
                Some(_) => RESTING_HISTORY,
            },
            mode: lighting as u32,
            shadows: u32::from(config.shadows > 0.0),
            lod_distance: LOD_DISTANCE * config.lod,
            cache_history: if light_changes {
                CACHE_HISTORY_CHANGING
            } else {
                CACHE_HISTORY
            },
            view: config.debug_view as u32,
            is_still: u32::from(rests && self.unchanged >= SETTLE_FRAMES),
            padding: [0; 2],
            rings: self.rings.views(base, config.view as usize),
        };
        let new = self.index as usize % 2;
        let old = 1 - new;
        let Self {
            pipelines,
            rings: Rings { cells, bricks, .. },
            cache,
            materials,
            ..
        } = &*self;
        let half_surfaces = &targets.half_surfaces[new];

        commands.dispatch(
            &pipelines.trace_half,
            targets.half,
            &[cells, bricks],
            &[half_surfaces],
            &frame,
        );
        commands.dispatch(
            &pipelines.trace_full,
            size,
            &[cells, bricks],
            &[half_surfaces, &targets.surfaces],
            &frame,
        );
        if matches!(lighting, Lighting::Path | Lighting::Ray) {
            commands.dispatch(
                &pipelines.update_cache,
                CACHE_PATHS,
                &[
                    cells,
                    bricks,
                    materials,
                    &cache.keys,
                    &cache.sums,
                    &cache.patches,
                ],
                &[&targets.surfaces],
                &frame,
            );
            commands.dispatch(
                &pipelines.resolve_cache,
                (CACHE_SLOTS, 1),
                &[&cache.keys, &cache.sums, &cache.patches],
                &[],
                &[f32::from_bits(self.index), frame.cache_history],
            );
        }
        commands.dispatch(
            &pipelines.trace_light,
            targets.half,
            &[cells, bricks, materials, &cache.keys, &cache.patches],
            &[half_surfaces, &targets.light],
            &frame,
        );
        commands.dispatch(
            &pipelines.accumulate,
            targets.half,
            &[materials],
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
            Lighting::Path => BLUR_SPACINGS.len(),
            // Only the edges of shadows are noisy.
            Lighting::Ray | Lighting::Simple => 1,
            Lighting::Reference => 0,
        };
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
        commands.dispatch(
            &pipelines.compose,
            size,
            &[materials, &cache.keys, &cache.patches],
            &[
                &targets.blur[blurs % 2],
                &targets.surfaces,
                half_surfaces,
                &targets.color,
                &targets.depth[new],
                &targets.motion,
            ],
            &frame,
        );
        let image = match (upscaling, &targets.metalfx) {
            (Upscaling::Own, _) => {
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
            (Upscaling::MetalFx, Some(upscaler)) => {
                let input = UpscalerInput {
                    color: &targets.color,
                    depth: &targets.depth[new],
                    motion: &targets.motion,
                    jitter,
                    reset: self.previous.is_none(),
                };
                upscaler.encode(commands, &input, &targets.upscaled[0]);
                &targets.upscaled[0]
            }
            _ => &targets.color,
        };
        commands.dispatch(
            &pipelines.finish,
            screen,
            &[],
            &[image, output],
            &Finish {
                grade: [
                    config.exposure * light.adaptation(),
                    config.saturation * mood.saturation,
                    f32::from(upscaling == Upscaling::Own),
                    0.0,
                ],
                tint: [mood.tint[0], mood.tint[1], mood.tint[2], mood.vignette],
            },
        );

        self.previous = Some(*camera);
        self.resting = rests;
        self.index = self.index.wrapping_add(1);
        self.rings.advance()
    }
}

fn scaled(size: usize, scale: f32) -> usize {
    ((size as f32 * scale).round() as usize).max(1)
}
