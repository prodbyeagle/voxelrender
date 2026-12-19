mod args;
mod assets;
mod input;
mod menu;
mod player;
mod stats;
mod window;

use args::{Args, USAGE};
use assets::Assets;
use bs_core::{Config, FrameStats, Mood, Vec3, error, info, math::vec3, png};
use bs_gen::{Biome, Focus, Streamer, Terrain, WorldSettings};
use bs_gpu::{Device, Queue, Submission, Surface, Texture};
use bs_render::{Camera, Lighting, Renderer};
use bs_sys::AutoreleasePool;
use bs_ui::Ui;
use bs_world::VOXEL_METERS;
use input::{Input, key};
use menu::Action;
use player::{Body, Controls, Player};
use stats::Stats;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use window::Window;

const CONFIG_PATH: &str = "brickstorm.cfg";
/// How much faster flying is with shift.
const BOOST: f32 = 8.0;
/// How long the keys are explained at the start, and how long that takes to fade, in seconds.
const HINT_SECONDS: f32 = 12.0;
const HINT_FADE: f32 = 0.6;
/// How quickly the mood follows when entering another biome, per second.
const MOOD_SPEED: f32 = 1.0;
/// Seconds to wait for further changes before building the world anew.
const REBUILD_DELAY: f32 = 0.4;
/// Frames the GPU may still be working on when the next one starts.
const MAX_IN_FLIGHT: usize = 2;
const RADIANS_PER_POINT: f32 = 0.0025;

fn main() -> ExitCode {
    let args = match Args::parse(std::env::args().skip(1)) {
        Ok(args) => args,
        Err(e) => {
            eprintln!("{e}\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            error!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &Args) -> Result<(), String> {
    let _pool = AutoreleasePool::new();
    let mut config = Config::load(Path::new(CONFIG_PATH))?;
    for setting in &args.settings {
        config.assign(setting)?;
    }
    let device = Device::system_default().ok_or("no Metal device")?;
    let raytracing = device.supports_raytracing();
    info!("GPU: {} (ray tracing: {raytracing})", device.name());

    let mut renderer = Renderer::new(&device)?;
    let (assets, materials, biomes) = Assets::load();
    renderer.set_materials(&materials);
    let terrain = Arc::new(Terrain::new(world_settings(&config), biomes));
    let biome = match &args.biome {
        Some(name) => Some(find_biome(&terrain, name)?),
        None => None,
    };
    let mut camera = args
        .camera
        .unwrap_or_else(|| starting_camera(&terrain, [0, 0], biome));
    camera.move_by(vec3(0.0, args.above, 0.0));
    camera.fov = config.fov.to_radians();
    let focus = Focus {
        position: camera.voxel(),
        velocity: [0; 3],
    };
    let streamer = Streamer::new(terrain.clone(), focus);
    match &args.screenshot {
        Some(path) => {
            let scene = (&mut renderer, &streamer, &*terrain, camera);
            render_to_file(args, &device, &config, scene, path)
        }
        None => {
            let world = (assets, terrain, streamer);
            Session::new(&device, config, renderer, world, camera)?.run(args)
        }
    }
}

/// The part of the settings that decides what the world is like.
fn world_settings(config: &Config) -> WorldSettings {
    WorldSettings {
        seed: config.seed as u32,
        mountains: config.mountains,
        hills: config.hills,
        caves: config.caves,
        trees: config.trees,
        biome_size: config.biome_size,
    }
}

/// Finds a biome by the start of its name, in any case.
fn find_biome(terrain: &Terrain, name: &str) -> Result<usize, String> {
    let name = name.to_lowercase();
    let found = terrain
        .biomes()
        .iter()
        .position(|biome| biome.name.to_lowercase().starts_with(&name));
    found.ok_or_else(|| format!("there is no biome `{name}`"))
}

/// The mood of a place, as far as the settings allow.
fn mood_at(terrain: &Terrain, camera: &Camera, config: &Config) -> Mood {
    let [x, _, z] = camera.voxel();
    Mood::default().towards(&terrain.mood_at(x, z), config.mood)
}

/// Stands on the closest good spot, in a certain biome if there is one to choose.
fn starting_camera(terrain: &Terrain, from: [i32; 2], biome: Option<usize>) -> Camera {
    let [x, z] = terrain.find_spot(from, biome).unwrap_or(from);
    let ground = terrain.height(x, z).max(0);
    Camera {
        position: [
            f64::from(x),
            f64::from(ground) + f64::from(1.0 / VOXEL_METERS),
            f64::from(z),
        ],
        yaw: 0.6,
        pitch: -0.1,
        fov: 1.2,
    }
}

/// Renders without a window.
fn render_to_file(
    args: &Args,
    device: &Device,
    config: &Config,
    (renderer, streamer, terrain, mut camera): (&mut Renderer, &Streamer, &Terrain, Camera),
    path: &Path,
) -> Result<(), String> {
    let start = Instant::now();
    let lighting = if args.reference {
        Lighting::Reference
    } else {
        Lighting::from_config(config)
    };
    while let Some(update) = streamer.wait() {
        streamer.release(renderer.apply_now(update));
    }
    info!("world loaded in {} ms", start.elapsed().as_millis());

    let queue = device.new_queue();
    let output = device.new_readable_texture(args.size.0, args.size.1);
    let mut ui = if args.menu {
        Some(Ui::new(device)?)
    } else {
        None
    };
    let mut stats = Stats::default();
    let mut gpu = FrameStats::default();
    let mut passes: Vec<(String, FrameStats)> = Vec::new();
    for _ in 0..args.frames.unwrap_or(64).max(1) {
        let _pool = AutoreleasePool::new();
        let velocity = camera.forward() * (args.fly / VOXEL_METERS);
        stream(renderer, streamer, &camera, velocity);
        let mut commands = if args.profile {
            queue.new_profiled_commands()
        } else {
            queue.new_commands()
        };
        let mood = mood_at(terrain, &camera, config);
        let unused = renderer.draw(&mut commands, (config, &mood), lighting, &camera, &output);
        streamer.release(unused);
        if let Some(ui) = &mut ui {
            let size = (args.size.0 as f32, args.size.1 as f32);
            ui.begin(bs_ui::Input::default(), config.ui_scale, 1.0);
            let size = (size.0 / config.ui_scale, size.1 / config.ui_scale);
            let resolution = describe_resolution(args.size.0 as u32, args.size.1 as u32, config);
            stats.show(ui, [&resolution, &describe_position(terrain, &camera)]);
            menu::show(ui, &mut config.clone(), &mut false, terrain.biomes(), size);
            ui.render(&mut commands, &output);
        }
        for (i, (name, ms)) in commands.times().iter().enumerate() {
            if i == passes.len() {
                passes.push((name.clone(), FrameStats::default()));
            }
            passes[i].1.push(*ms);
        }
        let ms = commands.commit().wait()?;
        gpu.push(ms);
        stats.push_gpu(ms);
        stats.push_frame(ms);
        camera.move_by(velocity * (1.0 / 60.0));
        if args.fly > 0.0 {
            // Keep to real time, or the world could not keep up.
            std::thread::sleep(Duration::from_secs_f32(1.0 / 60.0));
        }
    }
    for (name, stats) in &passes {
        if let Some(summary) = stats.summary() {
            info!("{name:>15}: {summary}");
        }
    }
    if let (Some(summary), false) = (gpu.summary(), args.profile) {
        info!("gpu: {summary}");
    }
    save(&output, path)
}

fn save(image: &Texture, path: &Path) -> Result<(), String> {
    png::write(path, image.size().0, &image.read())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    info!("saved {}", path.display());
    Ok(())
}

/// Hands at most one new ring to the renderer, so that no frame has to wait for several.
fn stream(renderer: &mut Renderer, streamer: &Streamer, camera: &Camera, velocity: Vec3) {
    streamer.set_focus(Focus {
        position: camera.voxel(),
        velocity: velocity.to_array().map(|v| v as i32),
    });
    if renderer.has_room()
        && let Some(update) = streamer.poll()
    {
        renderer.apply(update);
    }
}

/// The interactive window and everything it needs from frame to frame.
struct Session {
    device: Device,
    queue: Queue,
    surface: Surface,
    window: Window,
    renderer: Renderer,
    assets: Assets,
    terrain: Arc<Terrain>,
    streamer: Streamer,
    /// The mood around the camera, which follows the place with some delay.
    mood: Mood,
    /// Seconds until the world is built anew, after a change of its settings.
    rebuild_in: Option<f32>,
    camera: Camera,
    /// The body on the ground. `None` while flying.
    player: Option<Player>,
    input: Input,
    /// Of the camera, in voxels per second.
    velocity: Vec3,
    in_flight: VecDeque<Submission>,
    config: Config,
    ui: Ui,
    /// Size of the interface. Follows the setting, but not while the mouse is dragging it.
    ui_scale: f32,
    menu_open: bool,
    arrow_repeat: Repeat,
    stats: Stats,
    /// Seconds that the keys will still be explained for.
    hint_left: f32,
}

impl Session {
    fn new(
        device: &Device,
        config: Config,
        renderer: Renderer,
        (assets, terrain, streamer): (Assets, Arc<Terrain>, Streamer),
        camera: Camera,
    ) -> Result<Self, String> {
        let surface = Surface::new(device, config.vsync > 0.0);
        let (width, height) = (config.width as u32, config.height as u32);
        Ok(Self {
            queue: device.new_queue(),
            window: Window::open("Brickstorm", width, height, surface.layer()),
            surface,
            renderer,
            mood: mood_at(&terrain, &camera, &config),
            assets,
            terrain,
            streamer,
            rebuild_in: None,
            camera,
            input: Input::default(),
            player: None,
            velocity: Vec3::default(),
            in_flight: VecDeque::new(),
            ui: Ui::new(device)?,
            ui_scale: config.ui_scale,
            config,
            menu_open: false,
            arrow_repeat: Repeat::default(),
            stats: Stats::default(),
            hint_left: HINT_SECONDS,
            device: device.clone(),
        })
    }

    fn run(mut self, args: &Args) -> Result<(), String> {
        // Options that place or move the camera are about the view.
        if args.camera.is_none() && args.fly == 0.0 {
            self.player = Some(Player::with_eyes_at(
                self.camera.position,
                body(&self.config),
            ));
        }
        info!("WASD to walk, space to jump, shift to sprint, C to sneak, G to fly");
        info!(
            "click to look around, Esc to let go or quit, F for full screen, H for overlay, P for screenshot, Tab for settings"
        );
        // Kept only for --frames runs.
        let (mut frames, mut gpu) = (FrameStats::default(), FrameStats::default());
        let (mut rendered, mut skipped) = (0u64, 0u64);
        let mut last_frame: Option<Instant> = None;

        loop {
            let _pool = AutoreleasePool::new();
            let done = args.frames.is_some_and(|n| rendered + skipped >= n);
            if !self.window.pump(&mut self.input) || done {
                break;
            }
            while let Some(result) = self.in_flight.front().and_then(Submission::poll) {
                self.in_flight.pop_front();
                let ms = result?;
                self.stats.push_gpu(ms);
                if args.frames.is_some() {
                    gpu.push(ms);
                }
            }
            if args.soak {
                let t = (rendered + skipped) as f64 * 0.05;
                let size = (700.0 + 300.0 * t.sin(), 500.0 + 200.0 * (t * 1.3).cos());
                self.window.set_content_size(size.0, size.1);
            }

            self.handle_keys();
            // The renderer relies on this limit.
            if self.in_flight.len() >= MAX_IN_FLIGHT
                && let Some(oldest) = self.in_flight.front()
            {
                oldest.wait()?;
            }

            let now = Instant::now();
            let elapsed = last_frame.map(|last| now - last);
            last_frame = Some(now);
            if let Some(elapsed) = elapsed {
                let seconds = elapsed.as_secs_f32();
                if self.config.time_speed > 0.0 {
                    let time = self.config.time + self.config.time_speed * seconds;
                    self.config.time = time % 24.0;
                }
                self.steer(seconds, args.fly);
            }
            if self.draw(elapsed.unwrap_or_default().as_secs_f32())? {
                rendered += 1;
                if let Some(elapsed) = elapsed {
                    let ms = elapsed.as_secs_f64() * 1000.0;
                    self.stats.push_frame(ms);
                    if args.frames.is_some() {
                        frames.push(ms);
                    }
                }
            } else {
                skipped += 1;
                last_frame = None;
                std::thread::sleep(Duration::from_millis(16));
            }
        }

        for submission in &self.in_flight {
            submission.wait()?;
        }
        info!("rendered {rendered} frames, skipped {skipped} while off screen");
        if let (Some(frames), Some(gpu)) = (frames.summary(), gpu.summary()) {
            info!("frame: {frames}");
            info!("gpu:   {gpu}");
        }
        Ok(())
    }

    fn handle_keys(&mut self) {
        if self.input.pressed(key::F) {
            self.window.toggle_full_screen();
        }
        if self.input.pressed(key::G) {
            self.toggle_flying();
        }
        self.stats.visible ^= self.input.pressed(key::H);
        let escape = self.input.pressed(key::ESCAPE);
        if self.input.pressed(key::TAB) || escape && self.menu_open {
            self.menu_open = !self.menu_open;
            self.window.captures_clicks = !self.menu_open;
            self.window.set_captured(false);
            if !self.menu_open
                && let Err(e) = self.config.save(Path::new(CONFIG_PATH))
            {
                error!("settings not saved: {e}");
            }
        } else if escape {
            if self.window.is_captured() {
                self.window.set_captured(false);
            } else {
                self.window.close();
            }
        }
    }

    /// Builds the interface for this frame, which may change settings. `scale` is the number of
    /// pixels per point.
    fn build_interface(
        &mut self,
        (width, height): (u32, u32),
        scale: f32,
        seconds: f32,
    ) -> Result<(), String> {
        let input = &self.input;
        let mouse_down = input.buttons & 1 != 0;
        if !mouse_down {
            self.ui_scale = self.config.ui_scale;
        }
        let pressed =
            |plus, minus| i32::from(input.pressed(plus)) - i32::from(input.pressed(minus));
        let events = if self.menu_open {
            let (x, y) = input.cursor;
            bs_ui::Input {
                cursor: [x as f32 / self.ui_scale, y as f32 / self.ui_scale],
                pressed: mouse_down,
                reset_pressed: input.buttons & 2 != 0,
                scroll: input.scroll as f32,
                move_focus: pressed(key::DOWN, key::UP),
                change: pressed(key::RIGHT, key::LEFT) + self.arrow_repeat.advance(input, seconds),
                reset: input.pressed(key::R),
            }
        } else {
            bs_ui::Input::default()
        };
        let pixels_per_point = scale * self.ui_scale;
        let size = (
            width as f32 / pixels_per_point,
            height as f32 / pixels_per_point,
        );
        self.ui.begin(events, pixels_per_point, seconds);

        if self.stats.visible {
            let resolution = describe_resolution(width, height, &self.config);
            let position = describe_position(&self.terrain, &self.camera);
            self.stats.show(&mut self.ui, [&resolution, &position]);
        }
        // Whoever looks around or opens the menu has understood.
        if self.menu_open || self.window.is_captured() {
            self.hint_left = self.hint_left.min(HINT_FADE);
        }
        self.hint_left -= seconds;
        if self.hint_left > 0.0 {
            let opacity = (self.hint_left / HINT_FADE).min(1.0);
            stats::show_hints(&mut self.ui, size, opacity);
        }
        if self.menu_open {
            let mut flying = self.player.is_none();
            let action = menu::show(
                &mut self.ui,
                &mut self.config,
                &mut flying,
                self.terrain.biomes(),
                size,
            );
            if flying != self.player.is_none() {
                self.toggle_flying();
            }
            match action {
                Some(Action::GoToStart) => self.go_to([0, 0], None),
                Some(Action::GoToBiome(biome)) => {
                    let [x, _, z] = self.camera.voxel();
                    self.go_to([x, z], Some(biome));
                }
                Some(Action::NewWorld) => {
                    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
                    let time = time.map_or(0, |t| t.as_millis());
                    self.config.seed = (time % 1_000_000) as f32;
                    self.build_world(None)?;
                    self.go_to([0, 0], None);
                }
                Some(Action::ResetSettings) => self.reset_settings(),
                None => {}
            }
            self.surface.set_vsync(self.config.vsync > 0.0);
        }
        Ok(())
    }

    fn toggle_flying(&mut self) {
        self.player = match self.player {
            Some(_) => None,
            None => Some(Player::with_eyes_at(
                self.camera.position,
                body(&self.config),
            )),
        };
    }

    /// Moves to a good spot close to a place, or to the closest one in a biome.
    fn go_to(&mut self, from: [i32; 2], biome: Option<usize>) {
        let fov = self.camera.fov;
        self.camera = starting_camera(&self.terrain, from, biome);
        self.camera.fov = fov;
        self.velocity = Vec3::default();
        self.mood = mood_at(&self.terrain, &self.camera, &self.config);
        if self.player.is_some() {
            self.player = Some(Player::with_eyes_at(
                self.camera.position,
                body(&self.config),
            ));
        }
    }

    /// Builds the world anew from the settings, and from other biomes if there are any.
    fn build_world(&mut self, biomes: Option<Vec<Biome>>) -> Result<(), String> {
        let biomes = biomes.unwrap_or_else(|| self.terrain.biomes().to_vec());
        self.terrain = Arc::new(Terrain::new(world_settings(&self.config), biomes));
        self.rebuild_in = None;
        self.renderer.forget_world();
        // The ground may be somewhere else now.
        let [x, y, z] = self.camera.voxel();
        let ground = self.terrain.height(x, z).max(0) + 20;
        if y < ground || self.player.is_some() {
            self.camera.position[1] = f64::from(ground);
        }
        if self.player.is_some() {
            self.player = Some(Player::with_eyes_at(
                self.camera.position,
                body(&self.config),
            ));
        }
        let focus = Focus {
            position: self.camera.voxel(),
            velocity: [0; 3],
        };
        self.streamer = Streamer::new(self.terrain.clone(), focus);
        Ok(())
    }

    /// Applies changed files and settings, and lets the mood follow the camera.
    fn update_world(&mut self, seconds: f32) -> Result<(), String> {
        let changes = self.assets.poll();
        if let Some(materials) = changes.materials {
            self.renderer.set_materials(&materials);
        }
        if changes.biomes.is_some() {
            self.build_world(changes.biomes)?;
        }
        if world_settings(&self.config) == *self.terrain.settings() {
            self.rebuild_in = None;
        } else {
            // Wait until the slider is let go.
            let dragging = self.input.buttons & 1 != 0;
            let left = self.rebuild_in.unwrap_or(REBUILD_DELAY) - seconds;
            self.rebuild_in = Some(if dragging { REBUILD_DELAY } else { left });
            if left <= 0.0 && !dragging {
                self.build_world(None)?;
            }
        }
        let goal = mood_at(&self.terrain, &self.camera, &self.config);
        let share = 1.0 - (-MOOD_SPEED * seconds).exp();
        self.mood = self.mood.towards(&goal, share);
        Ok(())
    }

    /// Resets what the menu shows. The window and the world stay.
    fn reset_settings(&mut self) {
        let Config {
            width,
            height,
            seed,
            ..
        } = self.config;
        self.config = Config {
            width,
            height,
            seed,
            ..Config::default()
        };
    }

    /// Moves the camera. `forced` is a speed to fly forward at, whatever the keys say.
    fn steer(&mut self, seconds: f32, forced: f32) {
        if self.window.is_captured() {
            let (x, y) = self.input.mouse_delta;
            let turn = |delta: f64| delta as f32 * RADIANS_PER_POINT;
            self.camera.turn(turn(x), -turn(y));
        }
        let axis = |positive, negative| {
            f32::from(self.input.held(positive)) - f32::from(self.input.held(negative))
        };
        if let Some(player) = &mut self.player {
            // Looking up or down does not change the speed.
            let (sin, cos) = self.camera.yaw.sin_cos();
            let (ahead, aside) = (axis(key::W, key::S), axis(key::D, key::A));
            let walk = vec3(sin * ahead + cos * aside, 0.0, sin * aside - cos * ahead);
            let walk = walk.normalized();
            let controls = Controls {
                walk: [f64::from(walk.x), f64::from(walk.z)],
                jump: self.input.held(key::SPACE),
                // Nobody sprints backwards.
                sprint: self.input.held(key::SHIFT) && ahead > 0.0,
                sneak: self.input.held(key::C),
            };
            player.set_body(body(&self.config));
            let world = |at| self.renderer.voxel(at);
            player.update(&world, controls, f64::from(seconds));
            self.camera.position = player.eyes();
            let [x, y, z] = player.velocity().map(|v| v as f32);
            self.velocity = vec3(x, y, z);
            return;
        }
        let direction = self.camera.forward() * axis(key::W, key::S)
            + self.camera.right() * axis(key::D, key::A)
            + vec3(0.0, 1.0, 0.0) * axis(key::SPACE, key::C);
        let boost = if self.input.held(key::SHIFT) {
            BOOST
        } else {
            1.0
        };
        let wanted = direction.normalized() * (self.config.speed * boost / VOXEL_METERS)
            + self.camera.forward() * (forced / VOXEL_METERS);
        // Pick up speed and slow down over about a tenth of a second.
        let share = 1.0 - (-seconds * 14.0).exp();
        self.velocity += (wanted - self.velocity) * share;
        // After a stall, do not leap ahead.
        self.camera.move_by(self.velocity * seconds.min(0.1));
    }

    /// Renders to the window. Returns false if it is not visible. `seconds` is the time passed
    /// since the last frame.
    fn draw(&mut self, seconds: f32) -> Result<bool, String> {
        self.renderer.reload_shaders();
        let (width, height, scale) = self.window.pixel_size();
        self.surface.resize(width, height, scale);

        if !self.window.is_on_screen() {
            return Ok(false);
        }
        let Some(drawable) = self.surface.next_drawable() else {
            return Ok(false);
        };
        self.build_interface((width, height), scale as f32, seconds)?;
        self.update_world(seconds)?;
        self.camera.fov = self.config.fov.to_radians();

        stream(
            &mut self.renderer,
            &self.streamer,
            &self.camera,
            self.velocity,
        );
        let lighting = Lighting::from_config(&self.config);
        let mut commands = self.queue.new_commands();
        let target = drawable.texture();
        let unused = self.renderer.draw(
            &mut commands,
            (&self.config, &self.mood),
            lighting,
            &self.camera,
            &target,
        );
        self.streamer.release(unused);
        self.ui.render(&mut commands, &target);
        commands.present(drawable);
        self.in_flight.push_back(commands.commit());

        if self.input.pressed(key::P) {
            let image = self
                .device
                .new_readable_texture(width as usize, height as usize);
            let mut commands = self.queue.new_commands();
            let unused = self.renderer.draw(
                &mut commands,
                (&self.config, &self.mood),
                lighting,
                &self.camera,
                &image,
            );
            self.streamer.release(unused);
            commands.commit().wait()?;
            if let Err(e) = save(&image, &screenshot_path()) {
                error!("screenshot failed: {e}");
            }
        }
        Ok(true)
    }
}

/// The player's body according to the settings.
fn body(config: &Config) -> Body {
    Body::new(
        config.player_height,
        config.player_pace,
        config.player_jump,
        config.player_gravity,
    )
}

/// Repeats an arrow key that is held.
#[derive(Default)]
struct Repeat {
    /// Seconds until the next step.
    wait: f32,
}

impl Repeat {
    const DELAY: f32 = 0.35;
    const INTERVAL: f32 = 0.03;

    /// Returns the direction if it is time for another step, and otherwise 0.
    fn advance(&mut self, input: &Input, seconds: f32) -> i32 {
        let direction = i32::from(input.held(key::RIGHT)) - i32::from(input.held(key::LEFT));
        if direction == 0 || input.pressed(key::RIGHT) || input.pressed(key::LEFT) {
            self.wait = Self::DELAY;
            return 0;
        }
        self.wait -= seconds;
        if self.wait > 0.0 {
            return 0;
        }
        self.wait = Self::INTERVAL;
        direction
    }
}

fn describe_resolution(width: u32, height: u32, config: &Config) -> String {
    let scale = config.render_scale * 100.0;
    format!("{width} × {height} Pixel, {scale:.0} % berechnet")
}

fn describe_position(terrain: &Terrain, camera: &Camera) -> String {
    let [x, _, z] = camera.voxel();
    let biome = &terrain.biome_at(x, z).name;
    let [x, y, z] = camera.position.map(|p| p * f64::from(VOXEL_METERS));
    format!("{biome}   x {x:.0}  z {z:.0}  Höhe {y:.0} m")
}

fn screenshot_path() -> PathBuf {
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let seconds = time.map_or(0, |t| t.as_secs());
    format!("screenshot-{seconds}.png").into()
}
