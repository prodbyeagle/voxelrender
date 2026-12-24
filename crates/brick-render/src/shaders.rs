//! Shader loading, with hot reload while the source tree is around.

use brick_gpu::{Device, Format, Library, Math, MeshPipeline, Pipeline};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use std::{fs, io};

/// In the order they are joined: later files use what earlier ones define.
const FILES: [(&str, &str); 15] = [
    ("common.metal", include_str!("../shaders/common.metal")),
    ("plants.metal", include_str!("../shaders/plants.metal")),
    ("tracer.metal", include_str!("../shaders/tracer.metal")),
    ("mesh.metal", include_str!("../shaders/mesh.metal")),
    (
        "plant_mesh.metal",
        include_str!("../shaders/plant_mesh.metal"),
    ),
    ("sky.metal", include_str!("../shaders/sky.metal")),
    ("cache.metal", include_str!("../shaders/cache.metal")),
    ("water.metal", include_str!("../shaders/water.metal")),
    ("sun.metal", include_str!("../shaders/sun.metal")),
    ("trace.metal", include_str!("../shaders/trace.metal")),
    ("coverage.metal", include_str!("../shaders/coverage.metal")),
    ("denoise.metal", include_str!("../shaders/denoise.metal")),
    ("upscale.metal", include_str!("../shaders/upscale.metal")),
    ("present.metal", include_str!("../shaders/present.metal")),
    ("post.metal", include_str!("../shaders/post.metal")),
];
const POLL_INTERVAL: Duration = Duration::from_millis(250);

/// Compiles the shaders built into the binary.
pub fn compile_embedded(device: &Device, math: Math) -> Result<Library, String> {
    device.compile(&join(FILES.map(|(name, text)| (name, text.into()))), math)
}

/// Joins the files into one source, keeping file names and line numbers in error messages.
fn join(files: [(&str, String); FILES.len()]) -> String {
    files
        .iter()
        .map(|(name, text)| format!("#line 1 \"{name}\"\n{text}\n"))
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
    pub shore_land: Pipeline,
    pub shore_rows: Pipeline,
    pub water_columns: Pipeline,
    pub pack_tops: Pipeline,
    pub find_waves: Pipeline,
    pub find_holes: Pipeline,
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
            shore_land: library.pipeline("shore_land")?,
            shore_rows: library.pipeline("shore_rows")?,
            water_columns: library.pipeline("water_columns")?,
            pack_tops: library.pipeline("pack_tops")?,
            find_waves: library.pipeline("find_waves")?,
            find_holes: library.pipeline("find_holes")?,
        })
    }
}

/// Watches the shader sources by modification time.
pub struct Watcher {
    directory: PathBuf,
    seen: Option<SystemTime>,
    next_poll: Instant,
}

impl Default for Watcher {
    fn default() -> Self {
        let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("shaders");
        Self {
            seen: modified(&directory).ok(),
            directory,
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
        let newest = modified(&self.directory).ok()?;
        if self.seen == Some(newest) {
            return None;
        }
        let mut files = FILES.map(|(name, _)| (name, String::new()));
        for (name, text) in &mut files {
            // Editors may replace a file in two steps. Try again at the next poll.
            *text = fs::read_to_string(self.directory.join(name)).ok()?;
        }
        self.seen = Some(newest);
        Some(join(files))
    }
}

fn modified(directory: &Path) -> io::Result<SystemTime> {
    let mut newest = SystemTime::UNIX_EPOCH;
    for (name, _) in FILES {
        newest = newest.max(fs::metadata(directory.join(name))?.modified()?);
    }
    Ok(newest)
}
