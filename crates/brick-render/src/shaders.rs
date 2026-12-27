//! Shader loading, with hot reload while the source tree is around.

use brick_gpu::{Device, Format, Library, Math, MeshPipeline, Pipeline};
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};
use std::{fs, io};

const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/shaders");

/// A file of this crate.
macro_rules! own {
    ($name:literal) => {
        (FOLDER, $name, include_str!(concat!("../shaders/", $name)))
    };
}

/// Folder, name and contents, in the order they are joined: later files use what earlier ones define.
const FILES: [(&str, &str, &str); 18] = [
    own!("common.metal"),
    own!("plants.metal"),
    own!("tracer.metal"),
    own!("mesh.metal"),
    own!("plant_mesh.metal"),
    own!("sky.metal"),
    own!("heaven.metal"),
    own!("cache.metal"),
    own!("water.metal"),
    own!("sun.metal"),
    own!("trace.metal"),
    own!("coverage.metal"),
    own!("denoise.metal"),
    own!("upscale.metal"),
    (
        brick_particles::SHADER_FOLDER,
        "particles.metal",
        brick_particles::SHADER,
    ),
    own!("show_particles.metal"),
    own!("present.metal"),
    own!("post.metal"),
];
const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Compiles the shaders built into the binary.
pub fn compile_embedded(device: &Device, math: Math) -> Result<Library, String> {
    device.compile(
        &join(FILES.map(|(_, name, text)| (name, text.into()))),
        math,
    )
}

/// Joins the files into one source, keeping file names and line numbers in error messages.
fn join(files: [(&str, String); FILES.len()]) -> String {
    let texts = files
        .iter()
        .map(|(name, text)| format!("#line 1 \"{name}\"\n{text}\n"));
    std::iter::once(brick_particles::numbers_struct())
        .chain(texts)
        .collect()
}

pub struct Pipelines {
    pub build_mesh: Pipeline,
    pub copy_mesh: Pipeline,
    pub copy_plants: Pipeline,
    pub prepare_cull: Pipeline,
    pub cull: Pipeline,
    pub finish_cull: Pipeline,
    pub find_furthest: Pipeline,
    pub mesh: MeshPipeline,
    pub cull_plants: Pipeline,
    pub plant_mesh: MeshPipeline,
    pub pick: Pipeline,
    pub update_cache: Pipeline,
    pub resolve_cache: Pipeline,
    pub find_sun: Pipeline,
    pub prepare_sun: Pipeline,
    pub trace_sun: Pipeline,
    pub trace_light: Pipeline,
    pub accumulate: Pipeline,
    pub blur: Pipeline,
    pub compose: Pipeline,
    pub upscale: Pipeline,
    pub finish: Pipeline,
    pub bloom_down: Pipeline,
    pub bloom_up: Pipeline,
    pub polish: Pipeline,
    pub motion_blur: Pipeline,
    pub show_beacon: Pipeline,
    pub find_roofs: Pipeline,
    pub fly_air: Pipeline,
    pub start_particles: Pipeline,
    pub fly_stored: Pipeline,
    pub prepare_large: Pipeline,
    pub draw_large: Pipeline,
    pub bloom_particles: Pipeline,
    pub finish_particles: Pipeline,
    pub shore_land: Pipeline,
    pub shore_rows: Pipeline,
    pub water_columns: Pipeline,
    pub pack_tops: Pipeline,
    pub find_waves: Pipeline,
    pub find_holes: Pipeline,
    pub draw_heaven: Pipeline,
    pub draw_band: Pipeline,
}

impl Pipelines {
    pub fn new(library: &Library) -> Result<Self, String> {
        Ok(Self {
            build_mesh: library.pipeline("build_mesh")?,
            copy_mesh: library.pipeline("copy_mesh")?,
            copy_plants: library.pipeline("copy_plants")?,
            prepare_cull: library.pipeline("prepare_cull")?,
            cull: library.pipeline("cull")?,
            finish_cull: library.pipeline("finish_cull")?,
            find_furthest: library.pipeline("find_furthest")?,
            mesh: library.mesh_pipeline("mesh_vertex", "mesh_fragment", Format::Rg32Uint)?,
            cull_plants: library.pipeline("cull_plants")?,
            plant_mesh: library.mesh_pipeline(
                "plant_vertex",
                "plant_fragment",
                Format::Rg32Uint,
            )?,
            pick: library.pipeline("pick")?,
            update_cache: library.pipeline("update_cache")?,
            resolve_cache: library.pipeline("resolve_cache")?,
            find_sun: library.pipeline("find_sun")?,
            prepare_sun: library.pipeline("prepare_sun")?,
            trace_sun: library.pipeline("trace_sun")?,
            trace_light: library.pipeline("trace_light")?,
            accumulate: library.pipeline("accumulate")?,
            blur: library.pipeline("blur")?.with_tiles(32),
            compose: library.pipeline("compose")?,
            upscale: library.pipeline("upscale")?,
            finish: library.pipeline("finish")?,
            bloom_down: library.pipeline("bloom_down")?,
            bloom_up: library.pipeline("bloom_up")?,
            polish: library.pipeline("polish")?,
            motion_blur: library.pipeline("motion_blur")?,
            show_beacon: library.pipeline("show_beacon")?,
            find_roofs: library.pipeline("find_roofs")?,
            fly_air: library.pipeline("fly_air")?,
            start_particles: library.pipeline("start_particles")?,
            fly_stored: library.pipeline("fly_stored")?,
            prepare_large: library.pipeline("prepare_large")?,
            draw_large: library.pipeline("draw_large")?,
            bloom_particles: library.pipeline("bloom_particles")?,
            finish_particles: library.pipeline("finish_particles")?,
            shore_land: library.pipeline("shore_land")?,
            shore_rows: library.pipeline("shore_rows")?,
            water_columns: library.pipeline("water_columns")?,
            pack_tops: library.pipeline("pack_tops")?,
            find_waves: library.pipeline("find_waves")?,
            find_holes: library.pipeline("find_holes")?,
            draw_heaven: library.pipeline("draw_heaven")?,
            draw_band: library.pipeline("draw_band")?,
        })
    }
}

/// Watches the shader sources by modification time.
pub struct Watcher {
    seen: Option<SystemTime>,
    next_poll: Instant,
}

impl Default for Watcher {
    fn default() -> Self {
        Self {
            seen: modified().ok(),
            next_poll: Instant::now(),
        }
    }
}

impl Watcher {
    /// The joined source, if a file changed since the last call. Does nothing when the source
    /// tree is missing, as on another computer.
    pub fn poll(&mut self) -> Option<String> {
        let now = Instant::now();
        if now < self.next_poll {
            return None;
        }
        self.next_poll = now + POLL_INTERVAL;
        let newest = modified().ok()?;
        if self.seen == Some(newest) {
            return None;
        }
        let mut files = FILES.map(|(_, name, _)| (name, String::new()));
        for ((_, text), (folder, name, _)) in files.iter_mut().zip(FILES) {
            // Editors may replace a file in two steps. Try again at the next poll.
            *text = fs::read_to_string(Path::new(folder).join(name)).ok()?;
        }
        self.seen = Some(newest);
        Some(join(files))
    }
}

fn modified() -> io::Result<SystemTime> {
    let mut newest = SystemTime::UNIX_EPOCH;
    for (folder, name, _) in FILES {
        newest = newest.max(fs::metadata(Path::new(folder).join(name))?.modified()?);
    }
    Ok(newest)
}
