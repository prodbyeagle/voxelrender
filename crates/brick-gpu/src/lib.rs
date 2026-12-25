//! A safe wrapper over the parts of Metal the engine uses.
//!
//! Methods that receive autoreleased objects expect an [`AutoreleasePool`](brick_sys::AutoreleasePool)
//! to be active, normally the one around each frame.

use brick_core::{Pod, bytes_of};
use brick_sys::ffi::{self, ClearColor, Range, Region, Size};
use brick_sys::{Id, Obj, class, msg, nsstring, sel, string_from};
use std::ptr::null_mut;

const STORAGE_MODE_SHARED: usize = 0;
const STORAGE_MODE_PRIVATE: usize = 2;
/// Only exists while a render pass draws into it.
const STORAGE_MODE_MEMORYLESS: usize = 3;
/// Shader reads and writes, and render target, which MetalFX needs.
const USAGE_ALL: usize = 7;
/// Without writes from shaders, which depth does not allow.
const USAGE_DEPTH: usize = 5;
const USAGE_TARGET: usize = 4;
const TEXTURE_2D_MULTISAMPLE: usize = 4;
const LOAD_ACTION_CLEAR: usize = 2;
const COMPARE_GREATER: usize = 4;
const PRIMITIVE_TRIANGLE: usize = 3;
const INDEX_16_BIT: usize = 0;
const LOAD_ACTION_LOAD: usize = 1;
const STORE_ACTION_NONE: usize = 0;
const STORE_ACTION_STORE: usize = 1;
const STORE_ACTION_RESOLVE: usize = 2;
const BLEND_ONE_MINUS_SOURCE_ALPHA: usize = 5;
const PRIMITIVE_TRIANGLE_STRIP: usize = 4;
/// Samples per pixel where edges are smooth. Every Apple GPU can do this many.
const SMOOTH_SAMPLES: usize = 4;
/// Edge length of the tiles that images are computed in, in pixels.
const TILE: usize = 8;
const MATH_MODE_SAFE: isize = 0;
const MATH_MODE_FAST: isize = 2;
/// Dispatches of an encoder run at the same time unless there is a barrier between them.
const DISPATCH_CONCURRENT: usize = 1;
/// Makes what earlier dispatches wrote to buffers and textures visible to later ones.
const BARRIER_ALL: usize = 3;
const STATUS_COMPLETED: usize = 4;
const STATUS_ERROR: usize = 5;
/// Apple GPUs take timestamps only where an encoder starts or ends.
const SAMPLING_AT_STAGE_BOUNDARY: usize = 0;
/// `MTLCounterErrorValue`: a timestamp that was not taken.
const NO_SAMPLE: u64 = u64::MAX;
/// Timestamps per frame. Each encoder takes two.
const SAMPLES: usize = 256;
/// Frames whose timestamps can be in use at once: recorded, running, and done but not yet read.
const SAMPLE_BUFFERS: usize = 4;

/// Values are from `MTLPixelFormat`.
#[derive(Clone, Copy, Debug, PartialEq)]
#[repr(usize)]
pub enum Format {
    R8 = 10,
    R32Uint = 53,
    R32Float = 55,
    Rg16Float = 65,
    Rgba8 = 70,
    /// From -1 to 1.
    Rgba8Snorm = 72,
    Bgra8 = 80,
    Rg32Uint = 103,
    Rgba16Float = 115,
    Rgba32Float = 125,
    /// For [`Commands::draw_meshes`]. Shaders can read it, but not write it.
    Depth32Float = 252,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Math {
    Fast,
    /// Follows IEEE rules, for comparing results with the CPU.
    Safe,
}

#[derive(Clone)]
pub struct Device(Obj);

impl Device {
    pub fn system_default() -> Option<Self> {
        unsafe { Obj::from_owned(ffi::MTLCreateSystemDefaultDevice()).map(Self) }
    }

    pub fn name(&self) -> String {
        unsafe { string_from(msg![self.0.id(), sel::name(); Id]) }
    }

    pub fn supports_raytracing(&self) -> bool {
        unsafe { msg![self.0.id(), sel::supports_raytracing(); bool] }
    }

    pub fn new_queue(&self) -> Queue {
        unsafe {
            let queue = msg![self.0.id(), sel::new_command_queue(); Id];
            Queue(Obj::from_owned(queue).expect("Metal command queue creation failed"))
        }
    }

    /// Compiles Metal Shading Language source. The error holds the compiler's messages.
    pub fn compile(&self, source: &str, math: Math) -> Result<Library, String> {
        let source = nsstring(source);
        let mut error: Id = null_mut();
        unsafe {
            let options = Obj::from_owned(msg![class(c"MTLCompileOptions"), sel::new(); Id])
                .expect("no compile options");
            let mode = match math {
                Math::Fast => MATH_MODE_FAST,
                Math::Safe => MATH_MODE_SAFE,
            };
            msg![options.id(), sel::set_math_mode(), mode => isize; ()];
            let library = msg![self.0.id(), sel::new_library_with_source(), source.id() => Id,
                options.id() => Id, &mut error => *mut Id; Id];
            match Obj::from_owned(library) {
                Some(library) => Ok(Library {
                    library,
                    device: self.clone(),
                }),
                None => Err(describe(error)),
            }
        }
    }

    /// Creates a buffer holding a copy of `values`. CPU and GPU share its memory.
    pub fn new_buffer<T: Pod>(&self, values: &[T]) -> Buffer {
        let bytes = bytes_of(values);
        // Metal rejects empty buffers.
        let bytes = if bytes.is_empty() { &[0; 16] } else { bytes };
        unsafe {
            let buffer = msg![self.0.id(), sel::new_buffer_with_bytes(), bytes.as_ptr() => *const u8,
                bytes.len() => usize, 0 => usize; Id];
            Buffer {
                obj: Obj::from_owned(buffer).expect("out of GPU memory"),
                length: bytes.len(),
            }
        }
    }

    pub fn new_zeroed_buffer(&self, length: usize) -> Buffer {
        unsafe {
            let buffer = msg![self.0.id(), sel::new_buffer_with_length(), length => usize,
                0 => usize; Id];
            Buffer {
                obj: Obj::from_owned(buffer).expect("out of GPU memory"),
                length,
            }
        }
    }

    /// Creates a texture only the GPU can access.
    pub fn new_texture(&self, format: Format, width: usize, height: usize) -> Texture {
        self.texture(format, width, height, STORAGE_MODE_PRIVATE)
    }

    /// Creates an RGBA8 texture that [`Texture::read`] works on.
    pub fn new_readable_texture(&self, width: usize, height: usize) -> Texture {
        self.texture(Format::Rgba8, width, height, STORAGE_MODE_SHARED)
    }

    /// Creates an RGBA8 texture holding `pixels`, row by row.
    pub fn new_image(&self, width: usize, pixels: &[[u8; 4]]) -> Texture {
        let height = pixels.len() / width;
        assert_eq!(pixels.len(), width * height);
        let texture = self.texture(Format::Rgba8, width, height, STORAGE_MODE_SHARED);
        let region = Region {
            origin: [0; 3],
            size: [width, height, 1],
        };
        // The check above makes sure that the pixels fill the region. Metal copies them.
        unsafe {
            msg![texture.0.id(), sel::replace_region(), region => Region, 0 => usize,
                pixels.as_ptr().cast() => *const u8, width * 4 => usize; ()];
        }
        texture
    }

    /// Creates a square [`Format::Rgba8Snorm`] texture that comes with smaller versions of itself.
    /// Each of `levels` is half as wide as the last, down to a single pixel.
    pub fn new_picture(&self, levels: &[Vec<[i8; 4]>]) -> Texture {
        let width = 1 << (levels.len() - 1);
        let texture =
            self.mipmapped_texture(Format::Rgba8Snorm, width, width, STORAGE_MODE_SHARED, true);
        for (level, pixels) in levels.iter().enumerate() {
            let width = width >> level;
            assert_eq!(pixels.len(), width * width);
            let region = Region {
                origin: [0; 3],
                size: [width, width, 1],
            };
            // The checks above make sure that the pixels fill the region. Metal copies them.
            unsafe {
                msg![texture.0.id(), sel::replace_region(), region => Region, level => usize,
                    pixels.as_ptr().cast() => *const u8, width * 4 => usize; ()];
            }
        }
        texture
    }

    /// Creates a texture with several samples per pixel for [`Commands::draw_smooth`]. It takes no
    /// memory, as its contents are gone after drawing.
    pub fn new_samples(&self, format: Format, (width, height): (usize, usize)) -> Texture {
        unsafe {
            let descriptor = msg![class(c"MTLTextureDescriptor"), sel::texture_2d_descriptor(),
                format as usize => usize, width => usize, height => usize, false => bool; Id];
            msg![descriptor, sel::set_texture_type(), TEXTURE_2D_MULTISAMPLE => usize; ()];
            msg![descriptor, sel::set_sample_count(), SMOOTH_SAMPLES => usize; ()];
            msg![descriptor, sel::set_storage_mode(), STORAGE_MODE_MEMORYLESS => usize; ()];
            msg![descriptor, sel::set_usage(), USAGE_TARGET => usize; ()];
            let texture = msg![self.0.id(), sel::new_texture(), descriptor => Id; Id];
            Texture(Obj::from_owned(texture).expect("out of GPU memory"))
        }
    }

    fn texture(&self, format: Format, width: usize, height: usize, storage: usize) -> Texture {
        self.mipmapped_texture(format, width, height, storage, false)
    }

    fn mipmapped_texture(
        &self,
        format: Format,
        width: usize,
        height: usize,
        storage: usize,
        mipmapped: bool,
    ) -> Texture {
        unsafe {
            let descriptor = msg![class(c"MTLTextureDescriptor"), sel::texture_2d_descriptor(),
                format as usize => usize, width => usize, height => usize, mipmapped => bool; Id];
            msg![descriptor, sel::set_storage_mode(), storage => usize; ()];
            let usage = if format == Format::Depth32Float {
                USAGE_DEPTH
            } else {
                USAGE_ALL
            };
            msg![descriptor, sel::set_usage(), usage => usize; ()];
            let texture = msg![self.0.id(), sel::new_texture(), descriptor => Id; Id];
            Texture(Obj::from_owned(texture).expect("out of GPU memory"))
        }
    }
}

unsafe fn describe(error: Id) -> String {
    if error.is_null() {
        return "unknown Metal error".into();
    }
    unsafe { string_from(msg![error, sel::localized_description(); Id]) }
}

/// Lets a color attachment of a pipeline blend colors that are multiplied by their alpha.
unsafe fn blend_over(attachment: Id) {
    unsafe {
        msg![attachment, sel::set_blending_enabled(), true => bool; ()];
        // The source factors are one by default.
        msg![attachment, sel::set_destination_rgb_blend_factor(),
            BLEND_ONE_MINUS_SOURCE_ALPHA => usize; ()];
        msg![attachment, sel::set_destination_alpha_blend_factor(),
            BLEND_ONE_MINUS_SOURCE_ALPHA => usize; ()];
    }
}

/// How a pipeline draws triangles.
#[derive(Clone, Copy, PartialEq)]
enum Look {
    Plain,
    /// With several samples per pixel.
    Smooth,
    /// The same, and one can see through.
    Clear,
}

pub struct Library {
    library: Obj,
    device: Device,
}

impl Library {
    fn function(&self, name: &str) -> Result<Obj, String> {
        unsafe {
            let found = msg![self.library.id(), sel::new_function_with_name(),
                nsstring(name).id() => Id; Id];
            Obj::from_owned(found).ok_or_else(|| format!("no shader function `{name}`"))
        }
    }

    /// Builds a pipeline that draws shapes over an image of the given format. Colors must be
    /// multiplied by their alpha.
    pub fn draw_pipeline(
        &self,
        vertex: &str,
        fragment: &str,
        format: Format,
    ) -> Result<DrawPipeline, String> {
        let (vertex, fragment) = (self.function(vertex)?, self.function(fragment)?);
        let mut error: Id = null_mut();
        unsafe {
            let descriptor =
                Obj::from_owned(msg![class(c"MTLRenderPipelineDescriptor"), sel::new(); Id])
                    .expect("no pipeline descriptor");
            let id = descriptor.id();
            msg![id, sel::set_vertex_function(), vertex.id() => Id; ()];
            msg![id, sel::set_fragment_function(), fragment.id() => Id; ()];
            let attachments = msg![id, sel::color_attachments(); Id];
            let target = msg![attachments, sel::object_at_indexed_subscript(), 0 => usize; Id];
            msg![target, sel::set_pixel_format(), format as usize => usize; ()];
            blend_over(target);
            let pipeline = msg![self.device.0.id(), sel::new_render_pipeline(), id => Id,
                &mut error => *mut Id; Id];
            Obj::from_owned(pipeline)
                .map(DrawPipeline)
                .ok_or_else(|| describe(error))
        }
    }

    /// Builds a pipeline that draws triangles into an image of the given format. The closest one
    /// wins. Depth is 1 at the viewer and 0 infinitely far away.
    pub fn mesh_pipeline(
        &self,
        vertex: &str,
        fragment: &str,
        format: Format,
    ) -> Result<MeshPipeline, String> {
        self.any_mesh_pipeline(vertex, fragment, format, Look::Plain)
    }

    /// The same for [`Commands::draw_smooth`]. If it is `clear`, colors are multiplied by their
    /// alpha and lie over what was drawn before, and do not hide what comes after.
    pub fn smooth_pipeline(
        &self,
        vertex: &str,
        fragment: &str,
        format: Format,
        clear: bool,
    ) -> Result<MeshPipeline, String> {
        let look = if clear { Look::Clear } else { Look::Smooth };
        self.any_mesh_pipeline(vertex, fragment, format, look)
    }

    fn any_mesh_pipeline(
        &self,
        vertex: &str,
        fragment: &str,
        format: Format,
        look: Look,
    ) -> Result<MeshPipeline, String> {
        let (vertex, fragment) = (self.function(vertex)?, self.function(fragment)?);
        let mut error: Id = null_mut();
        unsafe {
            let descriptor =
                Obj::from_owned(msg![class(c"MTLRenderPipelineDescriptor"), sel::new(); Id])
                    .expect("no pipeline descriptor");
            let id = descriptor.id();
            msg![id, sel::set_vertex_function(), vertex.id() => Id; ()];
            msg![id, sel::set_fragment_function(), fragment.id() => Id; ()];
            let attachments = msg![id, sel::color_attachments(); Id];
            let target = msg![attachments, sel::object_at_indexed_subscript(), 0 => usize; Id];
            msg![target, sel::set_pixel_format(), format as usize => usize; ()];
            if look != Look::Plain {
                msg![id, sel::set_raster_sample_count(), SMOOTH_SAMPLES => usize; ()];
            }
            if look == Look::Clear {
                blend_over(target);
            }
            msg![id, sel::set_depth_attachment_format(),
                Format::Depth32Float as usize => usize; ()];
            let pipeline = msg![self.device.0.id(), sel::new_render_pipeline(), id => Id,
                &mut error => *mut Id; Id];
            let pipeline = Obj::from_owned(pipeline).ok_or_else(|| describe(error))?;
            let descriptor =
                Obj::from_owned(msg![class(c"MTLDepthStencilDescriptor"), sel::new(); Id])
                    .expect("no depth descriptor");
            let writes = look != Look::Clear;
            msg![descriptor.id(), sel::set_depth_compare(), COMPARE_GREATER => usize; ()];
            msg![descriptor.id(), sel::set_depth_write(), writes => bool; ()];
            let depth = msg![self.device.0.id(), sel::new_depth_stencil_state(),
                descriptor.id() => Id; Id];
            let depth = Obj::from_owned(depth).expect("no depth state");
            Ok(MeshPipeline { pipeline, depth })
        }
    }

    /// Builds the pipeline for one `kernel` function.
    pub fn pipeline(&self, function: &str) -> Result<Pipeline, String> {
        let mut error: Id = null_mut();
        let found = self.function(function)?;
        unsafe {
            let pipeline = msg![self.device.0.id(), sel::new_compute_pipeline(),
                found.id() => Id, &mut error => *mut Id; Id];
            let pipeline = Obj::from_owned(pipeline)
                .ok_or_else(|| format!("`{function}`: {}", describe(error)))?;
            let threads = msg![pipeline.id(), sel::max_threads_per_group(); usize];
            Ok(Pipeline {
                name: function.into(),
                pipeline,
                threads,
                tile: TILE,
            })
        }
    }
}

pub struct Pipeline {
    name: String,
    pipeline: Obj,
    /// Most threads that one group may have.
    threads: usize,
    /// Edge length of the tiles of pixels that groups work on.
    tile: usize,
}

impl Pipeline {
    /// Uses larger tiles than usual, for kernels whose threads share their work. Older GPUs allow
    /// fewer threads for the same kernel, and get the largest tiles that fit, halving each time.
    pub fn with_tiles(mut self, largest: usize) -> Self {
        self.tile = largest;
        while self.tile > 1 && self.tile * self.tile > self.threads {
            self.tile /= 2;
        }
        self
    }
}

/// Draws triangles. See [`Library::mesh_pipeline`].
pub struct MeshPipeline {
    pipeline: Obj,
    depth: Obj,
}

/// Triangles to draw. How many is in a buffer, so that the GPU can decide it.
pub struct MeshDraw<'a> {
    pub pipeline: &'a MeshPipeline,
    /// For both shaders, at consecutive indices from 0. The constants follow.
    pub buffers: &'a [&'a Buffer],
    /// 16 bits for each corner of a triangle.
    pub indices: &'a Buffer,
    /// Holds an `MTLDrawIndexedPrimitivesIndirectArguments`, this many bytes from its start.
    pub arguments: (&'a Buffer, usize),
}

/// Draws shapes over an image. See [`Library::draw_pipeline`].
pub struct DrawPipeline(Obj);

pub struct Buffer {
    obj: Obj,
    length: usize,
}

impl Buffer {
    pub fn byte_length(&self) -> usize {
        self.length
    }

    /// Overwrites part of the contents, starting at the `offset`th value. The GPU must not be
    /// using that part.
    pub fn write<T: Pod>(&self, offset: usize, values: &[T]) {
        let end = (offset + values.len()) * size_of::<T>();
        assert!(end <= self.length, "write past the end of a buffer");
        unsafe {
            let contents = msg![self.obj.id(), sel::contents(); *mut T];
            std::ptr::copy_nonoverlapping(values.as_ptr(), contents.add(offset), values.len());
        }
    }

    /// Reads the `index`th value. The GPU must not be writing it.
    pub fn read_at<T: Pod>(&self, index: usize) -> T {
        assert!(
            (index + 1) * size_of::<T>() <= self.length,
            "read past the end of a buffer"
        );
        unsafe {
            let contents = msg![self.obj.id(), sel::contents(); *const T];
            contents.add(index).read()
        }
    }

    /// Copies the contents out. The GPU must be done writing them.
    pub fn read<T: Pod>(&self) -> Vec<T> {
        let mut values = Vec::with_capacity(self.length / size_of::<T>());
        unsafe {
            let contents = msg![self.obj.id(), sel::contents(); *const T];
            std::ptr::copy_nonoverlapping(contents, values.as_mut_ptr(), values.capacity());
            values.set_len(self.length / size_of::<T>());
        }
        values
    }
}

#[derive(Clone)]
pub struct Texture(Obj);

impl Texture {
    pub fn size(&self) -> (usize, usize) {
        unsafe {
            (
                msg![self.0.id(), sel::texture_width(); usize],
                msg![self.0.id(), sel::texture_height(); usize],
            )
        }
    }

    /// The `MTLPixelFormat`. May be one that [`Format`] does not list.
    pub fn format(&self) -> usize {
        unsafe { msg![self.0.id(), sel::pixel_format(); usize] }
    }

    /// Copies the pixels out, row by row. Only for textures from
    /// [`Device::new_readable_texture`], and the GPU must be done writing them.
    pub fn read(&self) -> Vec<[u8; 4]> {
        let (width, height) = self.size();
        let mut pixels = vec![[0u8; 4]; width * height];
        let region = Region {
            origin: [0; 3],
            size: [width, height, 1],
        };
        unsafe {
            msg![self.0.id(), sel::get_bytes(), pixels.as_mut_ptr() => *mut [u8; 4],
                width * 4 => usize, region => Region, 0 => usize; ()];
        }
        pixels
    }
}

pub struct Queue(Obj);

impl Queue {
    pub fn new_commands(&self) -> Commands {
        unsafe {
            let buffer = msg![self.0.id(), sel::command_buffer(); Id];
            Commands {
                buffer: Obj::retain(buffer).expect("Metal command buffer creation failed"),
                encoder: None,
                profile: None,
                timing: None,
            }
        }
    }

    /// Like [`Queue::new_commands`], but runs every dispatch on its own and measures it. Slow.
    pub fn new_profiled_commands(&self) -> Commands {
        Commands {
            profile: Some((Queue(self.0.clone()), Vec::new())),
            ..self.new_commands()
        }
    }

    /// Like [`Queue::new_commands`], but measures the time of each step that
    /// [`Commands::step`] begins, for [`Submission::steps`]. Each step waits until the one before
    /// it has finished, so the frame takes longer than without measuring: work of two steps no
    /// longer runs at the same time.
    pub fn new_timed_commands(&self, timer: &mut Timer) -> Commands {
        let samples = timer.buffers[timer.next].clone();
        timer.next = (timer.next + 1) % timer.buffers.len();
        let event = unsafe { Obj::from_owned(msg![timer.device.id(), sel::new_event(); Id]) };
        Commands {
            timing: Some(Timing {
                samples,
                event: event.expect("Metal event creation failed"),
                device: timer.device.clone(),
                origin: timer.origin,
                steps: Vec::new(),
            }),
            ..self.new_commands()
        }
    }
}

/// A command buffer that is still being recorded.
pub struct Commands {
    buffer: Obj,
    /// Takes dispatches. Consecutive ones share it, as starting a new one takes time.
    encoder: Option<Obj>,
    profile: Option<(Queue, Vec<(String, f64)>)>,
    timing: Option<Timing>,
}

impl Commands {
    /// Begins a named step: what is recorded from here on counts towards it. Only timed commands
    /// measure it, the others ignore it.
    pub fn step(&mut self, name: &'static str) {
        if self.timing.is_none() {
            return;
        }
        self.end_dispatches();
        let Some(timing) = &mut self.timing else {
            return;
        };
        let at = timing.steps.last().map_or(0, |(_, taken)| taken.end);
        let value = timing.steps.len() as u64 + 1;
        unsafe {
            let (buffer, event) = (self.buffer.id(), timing.event.id());
            msg![buffer, sel::encode_signal_event(), event => Id, value => u64; ()];
            msg![buffer, sel::encode_wait_for_event(), event => Id, value => u64; ()];
        }
        timing.steps.push((name, at..at));
    }

    /// Lets a render pass write timestamps where it starts and ends, if the commands are timed.
    fn time_render_pass(&mut self, pass: Id) {
        if let Some(timing) = &mut self.timing
            && let Some(first) = timing.take()
        {
            unsafe {
                let attachment = sample_into(pass, &timing.samples);
                msg![attachment, sel::set_start_of_vertex_sample_index(), first => usize; ()];
                msg![attachment, sel::set_end_of_fragment_sample_index(), first + 1 => usize; ()];
            }
        }
    }

    /// Runs a pipeline once per pixel of a `size` grid. Buffers, then `constants`, are bound at
    /// consecutive buffer indices from 0; textures at texture indices from 0.
    ///
    /// Starts after everything recorded before it has finished.
    pub fn dispatch<T: Pod>(
        &mut self,
        pipeline: &Pipeline,
        size: (usize, usize),
        buffers: &[&Buffer],
        textures: &[&Texture],
        constants: &T,
    ) {
        self.barrier();
        self.dispatch_alongside(pipeline, size, buffers, textures, constants);
    }

    /// Like [`Commands::dispatch`], but runs at the same time as the dispatch before it, which keeps
    /// the GPU busier. Neither may write what the other one uses.
    pub fn dispatch_alongside<T: Pod>(
        &mut self,
        pipeline: &Pipeline,
        size: (usize, usize),
        buffers: &[&Buffer],
        textures: &[&Texture],
        constants: &T,
    ) {
        // Threads of a group run in step. Compact tiles of pixels do similar work, so that few of
        // them have to wait for others.
        let group = match size {
            (_, 1) => [pipeline.threads, 1, 1],
            _ => [
                pipeline.tile,
                pipeline.tile.min(pipeline.threads / pipeline.tile),
                1,
            ],
        };
        let encoder = self.bind(pipeline, buffers, textures, constants);
        unsafe {
            msg![encoder, sel::dispatch_threads(), [size.0, size.1, 1] => [usize; 3],
                group => [usize; 3]; ()];
        }
        self.measure(&pipeline.name);
    }

    /// Like [`Commands::dispatch_alongside`], but the GPU decides how many groups of `group` threads
    /// there are. `arguments` holds their number along each axis, this many bytes from its start.
    pub fn dispatch_indirect<T: Pod>(
        &mut self,
        pipeline: &Pipeline,
        arguments: (&Buffer, usize),
        group: usize,
        buffers: &[&Buffer],
        textures: &[&Texture],
        constants: &T,
    ) {
        assert!(group <= pipeline.threads, "too many threads in a group");
        let encoder = self.bind(pipeline, buffers, textures, constants);
        unsafe {
            msg![encoder, sel::dispatch_indirect(), arguments.0.obj.id() => Id,
                arguments.1 => usize, [group, 1, 1] => [usize; 3]; ()];
        }
        self.measure(&pipeline.name);
    }

    /// Lets later dispatches see what earlier ones wrote. Only needed for those that run alongside.
    pub fn barrier(&mut self) {
        if let Some(encoder) = &self.encoder {
            unsafe { msg![encoder.id(), sel::memory_barrier(), BARRIER_ALL => usize; ()] };
        }
    }

    /// Prepares a dispatch, and returns the encoder that takes it.
    fn bind<T: Pod>(
        &mut self,
        pipeline: &Pipeline,
        buffers: &[&Buffer],
        textures: &[&Texture],
        constants: &T,
    ) -> Id {
        let bytes = bytes_of(std::slice::from_ref(constants));
        assert!(bytes.len() <= 4096, "Metal limits inline constants to 4 KB");
        unsafe {
            let encoder = self.encoder.get_or_insert_with(|| {
                let sample = self.timing.as_mut().and_then(|timing| {
                    let first = timing.take()?;
                    Some((&timing.samples, first))
                });
                let encoder = match sample {
                    Some((samples, first)) => {
                        let class = class(c"MTLComputePassDescriptor");
                        let pass = msg![class, sel::compute_pass_descriptor(); Id];
                        msg![pass, sel::set_dispatch_type(), DISPATCH_CONCURRENT => usize; ()];
                        let attachment = sample_into(pass, samples);
                        msg![attachment, sel::set_start_of_encoder_sample_index(),
                            first => usize; ()];
                        msg![attachment, sel::set_end_of_encoder_sample_index(),
                            first + 1 => usize; ()];
                        msg![self.buffer.id(), sel::compute_command_encoder_with_descriptor(),
                            pass => Id; Id]
                    }
                    None => msg![self.buffer.id(), sel::compute_command_encoder(),
                        DISPATCH_CONCURRENT => usize; Id],
                };
                Obj::retain(encoder).expect("no compute encoder")
            });
            let encoder = encoder.id();
            msg![encoder, sel::set_pipeline(), pipeline.pipeline.id() => Id; ()];
            for (i, buffer) in buffers.iter().enumerate() {
                msg![encoder, sel::set_buffer(), buffer.obj.id() => Id, 0 => usize, i => usize; ()];
            }
            msg![encoder, sel::set_bytes(), bytes.as_ptr() => *const u8, bytes.len() => usize,
                buffers.len() => usize; ()];
            for (i, texture) in textures.iter().enumerate() {
                msg![encoder, sel::set_texture(), texture.0.id() => Id, i => usize; ()];
            }
            encoder
        }
    }

    /// Draws triangles over `color` and `depth`. If `clear` is given, both start empty, with that
    /// color.
    pub fn draw_meshes<T: Pod>(
        &mut self,
        name: &str,
        (color, depth): (&Texture, &Texture),
        clear: Option<[f64; 4]>,
        draws: &[MeshDraw],
        constants: &T,
    ) {
        self.end_dispatches();
        unsafe {
            let pass = msg![class(c"MTLRenderPassDescriptor"), sel::render_pass_descriptor(); Id];
            let attachments = msg![pass, sel::color_attachments(); Id];
            let first = msg![attachments, sel::object_at_indexed_subscript(), 0 => usize; Id];
            let load = if clear.is_some() {
                LOAD_ACTION_CLEAR
            } else {
                LOAD_ACTION_LOAD
            };
            let second = msg![pass, sel::depth_attachment(); Id];
            for (attachment, texture) in [(first, color), (second, depth)] {
                msg![attachment, sel::set_attachment_texture(), texture.0.id() => Id; ()];
                msg![attachment, sel::set_load_action(), load => usize; ()];
                msg![attachment, sel::set_store_action(), STORE_ACTION_STORE => usize; ()];
            }
            if let Some(clear) = clear {
                msg![first, sel::set_clear_color(), ClearColor(clear) => ClearColor; ()];
                msg![second, sel::set_clear_depth(), 0.0 => f64; ()];
            }
            self.encode_meshes(pass, draws, constants);
        }
        self.measure(name);
    }

    /// Draws triangles with several samples per pixel, whose average replaces what is in `target`.
    /// `samples` are a color and a depth from [`Device::new_samples`] of the same size, and
    /// pipelines come from [`Library::smooth_pipeline`].
    pub fn draw_smooth<T: Pod>(
        &mut self,
        name: &str,
        samples: (&Texture, &Texture),
        target: &Texture,
        draws: &[MeshDraw],
        constants: &T,
    ) {
        self.end_dispatches();
        unsafe {
            let pass = msg![class(c"MTLRenderPassDescriptor"), sel::render_pass_descriptor(); Id];
            let attachments = msg![pass, sel::color_attachments(); Id];
            let color = msg![attachments, sel::object_at_indexed_subscript(), 0 => usize; Id];
            let depth = msg![pass, sel::depth_attachment(); Id];
            for (attachment, texture) in [(color, samples.0), (depth, samples.1)] {
                msg![attachment, sel::set_attachment_texture(), texture.0.id() => Id; ()];
                msg![attachment, sel::set_load_action(), LOAD_ACTION_CLEAR => usize; ()];
            }
            msg![color, sel::set_resolve_texture(), target.0.id() => Id; ()];
            msg![color, sel::set_store_action(), STORE_ACTION_RESOLVE => usize; ()];
            msg![depth, sel::set_store_action(), STORE_ACTION_NONE => usize; ()];
            msg![color, sel::set_clear_color(), ClearColor([0.0; 4]) => ClearColor; ()];
            msg![depth, sel::set_clear_depth(), 0.0 => f64; ()];
            self.encode_meshes(pass, draws, constants);
        }
        self.measure(name);
    }

    /// Records a render pass that draws triangles.
    ///
    /// # Safety
    /// `pass` must be an `MTLRenderPassDescriptor` whose attachments fit the pipelines of `draws`.
    unsafe fn encode_meshes<T: Pod>(&mut self, pass: Id, draws: &[MeshDraw], constants: &T) {
        let bytes = bytes_of(std::slice::from_ref(constants));
        assert!(bytes.len() <= 4096, "Metal limits inline constants to 4 KB");
        self.time_render_pass(pass);
        unsafe {
            let encoder = msg![self.buffer.id(), sel::render_command_encoder(), pass => Id; Id];
            for draw in draws {
                msg![encoder, sel::set_render_pipeline(), draw.pipeline.pipeline.id() => Id; ()];
                msg![encoder, sel::set_depth_stencil_state(), draw.pipeline.depth.id() => Id; ()];
                for (i, buffer) in draw.buffers.iter().enumerate() {
                    let id = buffer.obj.id();
                    msg![encoder, sel::set_vertex_buffer(), id => Id, 0 => usize, i => usize; ()];
                    msg![encoder, sel::set_fragment_buffer(), id => Id, 0 => usize, i => usize; ()];
                }
                let index = draw.buffers.len();
                msg![encoder, sel::set_vertex_bytes(), bytes.as_ptr() => *const u8,
                    bytes.len() => usize, index => usize; ()];
                msg![encoder, sel::set_fragment_bytes(), bytes.as_ptr() => *const u8,
                    bytes.len() => usize, index => usize; ()];
                msg![encoder, sel::draw_indexed_indirect(), PRIMITIVE_TRIANGLE => usize,
                    INDEX_16_BIT => usize, draw.indices.obj.id() => Id, 0 => usize,
                    draw.arguments.0.obj.id() => Id, draw.arguments.1 => usize; ()];
            }
            msg![encoder, sel::end_encoding(); ()];
        }
    }

    /// Must come before anything that is not a dispatch.
    fn end_dispatches(&mut self) {
        if let Some(encoder) = self.encoder.take() {
            unsafe { msg![encoder.id(), sel::end_encoding(); ()] }
        }
    }

    /// Draws one rectangle (a strip of four vertices) per instance over `target`. The vertex
    /// shader gets `instances` at buffer index 0 and `constants` at 1, the fragment shader
    /// `texture` at index 0.
    pub fn draw<I: Pod, T: Pod>(
        &mut self,
        pipeline: &DrawPipeline,
        target: &Texture,
        instances: &[I],
        texture: &Texture,
        constants: &T,
        device: &Device,
    ) {
        if instances.is_empty() {
            return;
        }
        self.end_dispatches();
        let buffer = device.new_buffer(instances);
        let bytes = bytes_of(std::slice::from_ref(constants));
        unsafe {
            let pass = msg![class(c"MTLRenderPassDescriptor"), sel::render_pass_descriptor(); Id];
            let attachments = msg![pass, sel::color_attachments(); Id];
            let color = msg![attachments, sel::object_at_indexed_subscript(), 0 => usize; Id];
            msg![color, sel::set_attachment_texture(), target.0.id() => Id; ()];
            msg![color, sel::set_load_action(), LOAD_ACTION_LOAD => usize; ()];
            msg![color, sel::set_store_action(), STORE_ACTION_STORE => usize; ()];
            self.time_render_pass(pass);
            let encoder = msg![self.buffer.id(), sel::render_command_encoder(), pass => Id; Id];
            msg![encoder, sel::set_render_pipeline(), pipeline.0.id() => Id; ()];
            msg![encoder, sel::set_vertex_buffer(), buffer.obj.id() => Id, 0 => usize,
                0 => usize; ()];
            msg![encoder, sel::set_vertex_bytes(), bytes.as_ptr() => *const u8,
                bytes.len() => usize, 1 => usize; ()];
            msg![encoder, sel::set_fragment_buffer(), buffer.obj.id() => Id, 0 => usize,
                0 => usize; ()];
            msg![encoder, sel::set_fragment_texture(), texture.0.id() => Id, 0 => usize; ()];
            msg![encoder, sel::draw_primitives(), PRIMITIVE_TRIANGLE_STRIP => usize, 0 => usize,
                4 => usize, instances.len() => usize; ()];
            msg![encoder, sel::end_encoding(); ()];
        }
        self.measure("draw");
    }

    /// When profiling, runs what was recorded since the last call and notes the time it took.
    fn measure(&mut self, name: &str) {
        if self.profile.is_some() {
            self.end_dispatches();
        }
        if let Some((queue, times)) = &mut self.profile {
            let next = queue.new_commands().buffer;
            let done = std::mem::replace(&mut self.buffer, next);
            unsafe { msg![done.id(), sel::commit(); ()] };
            let done = Submission {
                buffer: done,
                timing: None,
            };
            let ms = done.wait().unwrap_or(f64::NAN);
            times.push((name.into(), ms));
        }
    }

    /// GPU time of every dispatch so far, in milliseconds. Empty unless profiled.
    pub fn times(&self) -> &[(String, f64)] {
        self.profile.as_ref().map_or(&[], |(_, times)| times)
    }

    /// Shows the drawable once these commands have finished.
    pub fn present(&mut self, drawable: Drawable) {
        self.end_dispatches();
        unsafe { msg![self.buffer.id(), sel::present_drawable(), drawable.0.id() => Id; ()] }
    }

    pub fn commit(mut self) -> Submission {
        self.end_dispatches();
        unsafe { msg![self.buffer.id(), sel::commit(); ()] };
        Submission {
            buffer: self.buffer,
            timing: self.timing,
        }
    }
}

/// MetalFX temporal upscaling: turns a series of small, slightly shifted images into a large,
/// smooth one.
pub struct Upscaler(Obj);

/// What the upscaler needs to know about a frame.
pub struct UpscalerInput<'a> {
    /// Linear color, [`Format::Rgba16Float`].
    pub color: &'a Texture,
    /// [`Format::R32Float`], 1 near the camera and 0 infinitely far away.
    pub depth: &'a Texture,
    /// [`Format::Rg16Float`]: where each pixel was in the last frame, relative to where it is.
    pub motion: &'a Texture,
    /// [`Format::R8`]: 1 where the past says nothing about a pixel, as something moves there.
    pub reactive: &'a Texture,
    /// How far this frame is shifted, in pixels.
    pub jitter: [f32; 2],
    /// Whether to forget all past frames.
    pub reset: bool,
}

impl Upscaler {
    /// Returns `None` if the GPU or the sizes are not supported.
    pub fn new(device: &Device, input: (usize, usize), output: (usize, usize)) -> Option<Self> {
        unsafe {
            let class = class(c"MTLFXTemporalScalerDescriptor");
            if !msg![class, sel::supports_device(), device.0.id() => Id; bool] {
                return None;
            }
            let descriptor = Obj::from_owned(msg![class, sel::new(); Id])?;
            let id = descriptor.id();
            msg![id, sel::set_color_texture_format(), Format::Rgba16Float as usize => usize; ()];
            msg![id, sel::set_depth_texture_format(), Format::R32Float as usize => usize; ()];
            msg![id, sel::set_motion_texture_format(), Format::Rg16Float as usize => usize; ()];
            msg![id, sel::set_output_texture_format(), Format::Rgba16Float as usize => usize; ()];
            msg![id, sel::set_reactive_mask_texture_enabled(), true => bool; ()];
            msg![id, sel::set_reactive_mask_texture_format(), Format::R8 as usize => usize; ()];
            msg![id, sel::set_input_width(), input.0 => usize; ()];
            msg![id, sel::set_input_height(), input.1 => usize; ()];
            msg![id, sel::set_output_width(), output.0 => usize; ()];
            msg![id, sel::set_output_height(), output.1 => usize; ()];
            msg![id, sel::set_auto_exposure_enabled(), true => bool; ()];
            let scaler = msg![id, sel::new_temporal_scaler(), device.0.id() => Id; Id];
            let scaler = Obj::from_owned(scaler)?;
            msg![scaler.id(), sel::set_depth_reversed(), true => bool; ()];
            Some(Self(scaler))
        }
    }

    /// Records the upscaling. `output` must be [`Format::Rgba16Float`].
    pub fn encode(&self, commands: &mut Commands, input: &UpscalerInput, output: &Texture) {
        commands.end_dispatches();
        let id = self.0.id();
        unsafe {
            msg![id, sel::set_color_texture(), input.color.0.id() => Id; ()];
            msg![id, sel::set_depth_texture(), input.depth.0.id() => Id; ()];
            msg![id, sel::set_motion_texture(), input.motion.0.id() => Id; ()];
            msg![id, sel::set_reactive_mask_texture(), input.reactive.0.id() => Id; ()];
            msg![id, sel::set_output_texture(), output.0.id() => Id; ()];
            // MetalFX wants the way back to the unshifted image.
            msg![id, sel::set_jitter_offset_x(), -input.jitter[0] => f32; ()];
            msg![id, sel::set_jitter_offset_y(), -input.jitter[1] => f32; ()];
            msg![id, sel::set_reset(), input.reset => bool; ()];
            msg![id, sel::encode_to_command_buffer(), commands.buffer.id() => Id; ()];
        }
        commands.measure("metalfx");
    }
}

/// Commands the GPU has been given.
pub struct Submission {
    buffer: Obj,
    timing: Option<Timing>,
}

/// How long one named step of a frame took on the GPU.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Step {
    pub name: &'static str,
    /// When it started, in milliseconds after the first step of its frame started.
    pub start_ms: f64,
    pub ms: f64,
}

impl Submission {
    /// `None` while running, then the GPU time in milliseconds or Metal's error message.
    pub fn poll(&self) -> Option<Result<f64, String>> {
        let id = self.buffer.id();
        unsafe {
            match msg![id, sel::status(); usize] {
                STATUS_COMPLETED => {
                    let start = msg![id, sel::gpu_start_time(); f64];
                    let end = msg![id, sel::gpu_end_time(); f64];
                    Some(Ok((end - start) * 1000.0))
                }
                STATUS_ERROR => Some(Err(describe(msg![id, sel::error(); Id]))),
                _ => None,
            }
        }
    }

    /// Blocks until the GPU is done.
    pub fn wait(&self) -> Result<f64, String> {
        unsafe { msg![self.buffer.id(), sel::wait_until_completed(); ()] };
        self.poll()
            .expect("command buffer still running after waiting for it")
    }

    /// The steps of timed commands, in the order they ran. Empty for other commands, and while the
    /// GPU is still at work. A step without an encoder of its own, such as MetalFX, is left out.
    pub fn steps(&self) -> Vec<Step> {
        match (&self.timing, self.poll()) {
            (Some(timing), Some(Ok(_))) => timing.steps(),
            _ => Vec::new(),
        }
    }
}

/// Measures how long the steps of a frame take on the GPU, from timestamps that it writes where an
/// encoder starts and ends. See [`Queue::new_timed_commands`].
pub struct Timer {
    device: Obj,
    buffers: Vec<Obj>,
    next: usize,
    /// A CPU and a GPU timestamp taken together. With a later pair, they turn GPU ticks into
    /// nanoseconds.
    origin: (u64, u64),
}

impl Timer {
    /// `None` if the GPU cannot take timestamps between encoders.
    pub fn new(device: &Device) -> Option<Self> {
        let id = device.0.id();
        unsafe {
            if !msg![id, sel::supports_counter_sampling(), SAMPLING_AT_STAGE_BOUNDARY => usize; bool]
            {
                return None;
            }
            let sets = msg![id, sel::counter_sets(); Id];
            if sets.is_null() {
                return None;
            }
            let count = msg![sets, sel::count(); usize];
            let set = (0..count)
                .map(|i| msg![sets, sel::object_at_indexed_subscript(), i => usize; Id])
                .find(|&set| string_from(msg![set, sel::name(); Id]) == "timestamp")?;
            let mut buffers = Vec::new();
            for _ in 0..SAMPLE_BUFFERS {
                let class = class(c"MTLCounterSampleBufferDescriptor");
                let descriptor = Obj::from_owned(msg![class, sel::new(); Id])?;
                let d = descriptor.id();
                msg![d, sel::set_counter_set(), set => Id; ()];
                msg![d, sel::set_storage_mode(), STORAGE_MODE_SHARED => usize; ()];
                msg![d, sel::set_sample_count(), SAMPLES => usize; ()];
                let mut error: Id = null_mut();
                let buffer = msg![id, sel::new_counter_sample_buffer(), d => Id,
                    &mut error => *mut Id; Id];
                buffers.push(Obj::from_owned(buffer)?);
            }
            Some(Self {
                device: device.0.clone(),
                buffers,
                next: 0,
                origin: timestamps(&device.0),
            })
        }
    }
}

/// A CPU and a GPU timestamp, taken at the same moment.
fn timestamps(device: &Obj) -> (u64, u64) {
    let (mut cpu, mut gpu) = (0u64, 0u64);
    unsafe {
        msg![device.id(), sel::sample_timestamps(), &mut cpu => *mut u64,
            &mut gpu => *mut u64; ()];
    }
    (cpu, gpu)
}

/// Where the timestamps of one frame go.
struct Timing {
    samples: Obj,
    /// Lets each step wait for the one before it, so that neither counts the time of the other.
    event: Obj,
    device: Obj,
    origin: (u64, u64),
    /// Each step with the timestamps its encoders took, two for each.
    steps: Vec<(&'static str, std::ops::Range<usize>)>,
}

impl Timing {
    /// The first of the two timestamps for the next encoder, if a step has begun and there is room.
    fn take(&mut self) -> Option<usize> {
        let (_, taken) = self.steps.last_mut()?;
        if taken.end + 2 > SAMPLES {
            return None;
        }
        taken.end += 2;
        Some(taken.end - 2)
    }

    fn steps(&self) -> Vec<Step> {
        let used = self.steps.last().map_or(0, |(_, taken)| taken.end);
        if used == 0 {
            return Vec::new();
        }
        let samples: Vec<u64> = unsafe {
            let range = Range {
                location: 0,
                length: used,
            };
            let data = msg![self.samples.id(), sel::resolve_counter_range(), range => Range; Id];
            if data.is_null() {
                return Vec::new();
            }
            let length = msg![data, sel::data_length(); usize] / size_of::<u64>();
            let bytes = msg![data, sel::bytes(); *const u64];
            std::slice::from_raw_parts(bytes, length.min(used)).to_vec()
        };
        let (cpu, gpu) = timestamps(&self.device);
        let (cpu_then, gpu_then) = self.origin;
        let ns_per_tick = match (cpu.checked_sub(cpu_then), gpu.checked_sub(gpu_then)) {
            (Some(cpu), Some(gpu)) if cpu > 0 && gpu > 0 => cpu as f64 / gpu as f64,
            _ => 1.0,
        };
        let ms = |ticks: u64| ticks as f64 * ns_per_tick / 1e6;
        let is_taken = |sample: &u64| *sample != NO_SAMPLE && *sample != 0;
        let Some(first) = samples.iter().copied().filter(is_taken).min() else {
            return Vec::new();
        };
        self.steps
            .iter()
            .filter_map(|(name, taken)| {
                let taken = samples.get(taken.clone())?;
                let start = taken.iter().step_by(2).copied().filter(is_taken).min()?;
                let end = taken
                    .iter()
                    .skip(1)
                    .step_by(2)
                    .copied()
                    .filter(is_taken)
                    .max()?;
                (end >= start).then(|| Step {
                    name,
                    start_ms: ms(start - first),
                    ms: ms(end - start),
                })
            })
            .collect()
    }
}

/// Lets the encoder that `pass` describes write timestamps into `samples`. Returns where to say
/// which ones.
unsafe fn sample_into(pass: Id, samples: &Obj) -> Id {
    unsafe {
        let attachments = msg![pass, sel::sample_buffer_attachments(); Id];
        let attachment = msg![attachments, sel::object_at_indexed_subscript(), 0 => usize; Id];
        msg![attachment, sel::set_sample_buffer(), samples.id() => Id; ()];
        attachment
    }
}

/// A `CAMetalLayer`: the swapchain behind a window.
pub struct Surface {
    layer: Obj,
    size: (u32, u32),
    scale: f64,
}

impl Surface {
    pub fn new(device: &Device, vsync: bool) -> Self {
        unsafe {
            let layer = Obj::from_owned(msg![class(c"CAMetalLayer"), sel::new(); Id])
                .expect("CAMetalLayer creation failed");
            msg![layer.id(), sel::set_device(), device.0.id() => Id; ()];
            msg![layer.id(), sel::set_pixel_format(), Format::Bgra8 as usize => usize; ()];
            // Compute shaders write straight to the drawable.
            msg![layer.id(), sel::set_framebuffer_only(), false => bool; ()];
            msg![layer.id(), sel::set_display_sync_enabled(), vsync => bool; ()];
            Self {
                layer,
                size: (0, 0),
                scale: 0.0,
            }
        }
    }

    pub fn set_vsync(&self, vsync: bool) {
        unsafe { msg![self.layer.id(), sel::set_display_sync_enabled(), vsync => bool; ()] }
    }

    /// The layer, for attaching to a view.
    pub fn layer(&self) -> &Obj {
        &self.layer
    }

    /// Sets the size in pixels. Returns whether anything changed.
    pub fn resize(&mut self, width: u32, height: u32, scale: f64) -> bool {
        if (width, height) == self.size && scale == self.scale || width == 0 || height == 0 {
            return false;
        }
        (self.size, self.scale) = ((width, height), scale);
        let size = Size {
            width: width.into(),
            height: height.into(),
        };
        unsafe {
            msg![self.layer.id(), sel::set_contents_scale(), scale => f64; ()];
            msg![self.layer.id(), sel::set_drawable_size(), size => Size; ()];
        }
        true
    }

    /// Waits for a free drawable. `None` means Metal timed out and the frame should be skipped.
    pub fn next_drawable(&self) -> Option<Drawable> {
        unsafe { Obj::retain(msg![self.layer.id(), sel::next_drawable(); Id]).map(Drawable) }
    }
}

pub struct Drawable(Obj);

impl Drawable {
    pub fn texture(&self) -> Texture {
        unsafe { Texture(Obj::retain(msg![self.0.id(), sel::texture(); Id]).expect("no texture")) }
    }
}
