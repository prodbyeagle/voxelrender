mod args;
mod assets;
mod editor;
mod effects;
mod flight;
mod guide;
mod icons;
mod input;
mod look;
mod map;
mod menu;
mod place;
mod player;
mod presets;
mod relief;
mod saves;
mod screens;
mod sound;
mod stats;
mod timeline;
mod waypoints;
mod window;
mod zoom;

use args::{Args, USAGE};
use assets::{Assets, Nature};
use brick_core::trace::{self, Lane};
use brick_core::{Config, FrameStats, Mood, Vec3, error, info, math::vec3, png, warn};
use brick_gen::{Biome, Focus, Streamer, Terrain, WorldSettings, stage};
use brick_gpu::{Device, Queue, Submission, Surface, Texture, Timer};
use brick_render::{Beacon, Camera, Lighting, Renderer, rings_for, sun_direction};
use brick_sys::AutoreleasePool;
use brick_ui::{Ui, gallery, theme};
use brick_world::{Material, Scale};
use editor::Editor;
use effects::{Show, Wild};
use flight::{Pace, Report};
use guide::Guide;
use input::{Input, key};
use look::{Look, walk_direction};
use map::{MapScreen, Request};
use menu::{Action, Menu};
use player::{Body, Controls, Player};
use presets::Preset;
use saves::{Place, Saves, Stay, World};
use screens::{Choice, Listed, Screen};
use sound::{Moment, Sounds};
use stats::Stats;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use waypoints::Waypoints;
use window::Window;
use zoom::Zoom;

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
/// Seconds between saves of where the player is, while they play.
const SAVE_EVERY: f32 = 60.0;
/// Seconds that macOS takes to bring a window to full screen, with room to spare.
const FULL_SCREEN_SECONDS: f32 = 4.0;
const RADIANS_PER_POINT: f32 = 0.0025;
/// Frames to wait after the world is loaded, so that its light can settle.
const WARM_UP_FRAMES: u32 = 45;
/// How long the loading screen may stand still to draw such frames, however slow the display is.
const WARM_UP_STEP: Duration = Duration::from_millis(30);
/// How long the world takes to appear after loading, in seconds.
const COVER_FADE: f32 = 0.5;
/// The highest setting for the frame rate means no limit.
const UNLIMITED_FPS: f32 = 260.0;
/// How much longer than asked for the system may sleep.
const SLEEP_MARGIN: Duration = Duration::from_micros(1800);
/// Time between looks at whether the window can be seen again.
const HIDDEN_FRAME: Duration = Duration::from_millis(16);
/// How loud the world is behind the main menu, and behind the pause menu.
const TITLE_VOLUME: f32 = 0.7;
const PAUSE_VOLUME: f32 = 0.3;
const MAP_VOLUME: f32 = 0.5;
/// Behind the main menu, the camera is this many voxels higher, and turns, in radians per second.
const TITLE_HEIGHT: i32 = 60;
const TITLE_TURN: f32 = 0.03;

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
    let saves = Saves::for_args(args)?;
    let mut config = Config::default();
    let mut world = None;
    let mut stay = Stay::default();
    if let Some(saves) = &saves {
        config = saves.settings()?;
        let last = world.insert(saves.last_world()?);
        last.apply(&mut config);
        stay = last.load_stay();
        config.time = stay.time;
    }
    for setting in &args.settings {
        config.assign(setting)?;
    }
    let device = Device::system_default().ok_or("no Metal device")?;
    info!("GPU: {}", device.name());

    let mut renderer = Renderer::new(&device)?;
    let (assets, materials, (biomes, trees)) = Assets::load();
    renderer.set_materials(&materials);
    renderer.set_effects(assets.effects())?;
    let terrain = Arc::new(Terrain::new((&config).into(), biomes, &trees));
    renderer.forget_world(terrain.settings().scale);
    let biome = match &args.biome {
        Some(name) => Some(find_biome(&terrain, name)?),
        None => None,
    };
    let is_at_home = world
        .as_ref()
        .is_some_and(|world| world.has_land(terrain.settings()));
    let place = stay.place.filter(|_| is_at_home && biome.is_none());
    let mut camera = match (args.camera, place) {
        (Some(camera), _) => camera,
        (None, Some(place)) => camera_at(&terrain, &config, place),
        (None, None) => starting_camera(&terrain, [0, 0], biome),
    };
    camera.move_by(vec3(0.0, args.above, 0.0));
    camera.fov = config.fov.to_radians();
    // `--fly` looks straight ahead, while the standing view looks a little down.
    if args.fly > 0.0 {
        camera.pitch = 0.0;
        if args.camera.is_none() {
            camera.position[1] += 700.0;
        }
    }
    if let (Some(width), Some(path)) = (args.map, &args.screenshot) {
        let mut map = MapScreen::new(&device)?;
        map.set_materials(&materials);
        return map_to_file(
            args,
            &device,
            &config,
            (map, &terrain, &camera, width),
            world.as_ref(),
            path,
        );
    }
    let focus = whole_world(&camera, &config, &terrain);
    let streamer = Streamer::new(terrain.clone(), focus);
    match &args.screenshot {
        Some(path) => {
            let scene = (&mut renderer, &streamer, &terrain, camera);
            let land = (scene, &*materials, world.as_ref());
            render_to_file(args, &device, &config, land, path)
        }
        None => {
            let land = (assets, terrain, streamer);
            let look = (renderer, materials);
            let session = Session::new(&device, config, look, land, (saves, world), camera)?;
            session.run(args)
        }
    }
}

/// Asks for everything around the camera at once, while nobody sees the world yet.
fn whole_world(camera: &Camera, config: &Config, terrain: &Terrain) -> Focus {
    Focus {
        position: camera.voxel(),
        velocity: [0; 3],
        at_once: true,
        rings: rings_for(config, terrain.settings().scale),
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

/// Forward along the camera's yaw, always level. `--fly` uses this so a look up or
/// down does not change the height.
fn level_forward(camera: &Camera) -> Vec3 {
    let (sin, cos) = camera.yaw.sin_cos();
    vec3(sin, 0.0, -cos)
}

/// Stands on the closest good spot, in a certain biome if there is one to choose.
fn starting_camera(terrain: &Terrain, from: [i32; 2], biome: Option<usize>) -> Camera {
    if terrain.settings().stage {
        let [x, y, z] = stage::START.map(|c| f64::from(c / terrain.settings().scale.meters()));
        return Camera {
            position: [x, y + f64::from(1.0 / terrain.settings().scale.meters()), z],
            yaw: 0.0,
            pitch: -0.05,
            fov: 1.2,
        };
    }
    let [x, z] = terrain.find_spot(from, biome).unwrap_or(from);
    let ground = terrain.height(x, z).max(0);
    Camera {
        position: [
            f64::from(x),
            f64::from(ground) + f64::from(1.0 / terrain.settings().scale.meters()),
            f64::from(z),
        ],
        yaw: 0.6,
        pitch: -0.1,
        fov: 1.2,
    }
}

/// The view from where the player was the last time.
fn camera_at(terrain: &Terrain, config: &Config, place: Place) -> Camera {
    let meters = f64::from(terrain.settings().scale.meters());
    let mut camera = Camera {
        position: place.at.map(|c| c / meters),
        yaw: place.yaw,
        pitch: place.pitch,
        fov: 1.2,
    };
    // The player may have grown, or the game may make other land now. Below is only rock.
    if terrain.settings().caves == 0.0 {
        let [x, _, z] = camera.voxel();
        let eyes = f64::from(terrain.height(x, z).max(0)) + body(config, terrain).eyes();
        camera.position[1] = camera.position[1].max(eyes);
    }
    camera
}

/// The waypoints of a world, or none.
fn waypoints_of(world: Option<&World>) -> Waypoints {
    world.map_or_else(Waypoints::default, |world| Waypoints::load(world.folder()))
}

/// How light is found, by the settings or by brute force for `--reference`.
fn lighting(is_reference: bool, config: &Config) -> Lighting {
    if is_reference {
        Lighting::Reference
    } else {
        Lighting::from_config(config)
    }
}

/// What there is to render without a window.
type Scene<'a> = (&'a mut Renderer, &'a Streamer, &'a Arc<Terrain>, Camera);

/// Renders without a window.
fn render_to_file(
    args: &Args,
    device: &Device,
    config: &Config,
    ((renderer, streamer, terrain, mut camera), materials, world): (
        Scene,
        &[Material],
        Option<&World>,
    ),
    path: &Path,
) -> Result<(), String> {
    if let Some(folder) = &args.film {
        std::fs::create_dir_all(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    }
    let start = Instant::now();
    let lighting = lighting(args.reference, config);
    while let Some(update) = streamer.wait() {
        streamer.release(renderer.apply_now(update));
    }
    info!("world loaded in {} ms", start.elapsed().as_millis());

    let queue = device.new_queue();
    let output = device.new_readable_texture(args.size.0, args.size.1);
    let mut ui = if args.menu || args.editor || args.screen.is_some() {
        Some(Ui::new(device, icons::images())?)
    } else {
        None
    };
    let presets = presets::parse(presets::INCLUDED)?;
    let mut sounds = (args.screen.as_deref() == Some("hearing")).then(Sounds::silent);
    let mut points = waypoints_of(world);
    let mut guide = (args.screen.as_deref() == Some("guide")).then(Guide::default);
    if let Some(guide) = &mut guide {
        guide.update(terrain, &camera, &mut points, 0.0);
        renderer.set_beacon(beacon(guide, terrain, &points));
    }
    let mut show = Show::new(args.effect.clone(), renderer.effects())?;
    let mut wild = Wild::default();
    let mut editor = args.editor.then(|| {
        let mut editor = Editor::new(renderer.effects().to_vec());
        if let Some(name) = &args.effect {
            editor.choose(name);
        }
        editor.open(editor::place_for(&camera, terrain), &camera, config);
        editor
    });
    let mut stats = Stats::default();
    let mut menu = Menu::default();
    menu.page = args.menu_page;
    let mut gpu = FrameStats::default();
    let mut passes: Vec<(String, FrameStats)> = Vec::new();
    let start_yaw = camera.yaw;
    let mut config = config.clone();
    let mut pace = Pace::new();
    let mut report = Report::default();
    renderer.count_holes(args.holes.then_some(4));
    for frame in 0..args.frames.unwrap_or(64).max(1) {
        let began = Instant::now();
        let _pool = AutoreleasePool::new();
        let rate = if args.holes || args.walk > 0.0 {
            flight::RATE
        } else {
            60.0
        };
        config.time = (config.time + config.time_speed / rate) % 24.0;
        let config = &config;
        let scale = terrain.settings().scale;
        if args.walk > 0.0 {
            walk(
                &mut camera,
                terrain,
                &body(config, terrain),
                start_yaw,
                (frame as f32 / rate, 1.0 / rate),
            );
        }
        let velocity = level_forward(&camera) * ((args.fly + args.walk) / scale.meters());
        stream(
            renderer,
            streamer,
            Some((&camera, velocity)),
            (config, scale),
        );
        let mut commands = if args.profile {
            queue.new_profiled_commands()
        } else {
            queue.new_commands()
        };
        let mood = mood_at(terrain, &camera, config);
        renderer.blow(1.0 / rate, config);
        wild.update(renderer, (terrain, &camera, config), 1.0 / rate);
        let mut view = camera;
        if let Some(editor) = &mut editor {
            editor.play(renderer, (config, scale), 1.0 / rate);
            view = editor.camera(camera.fov, scale);
        } else if terrain.settings().stage {
            show.update(renderer, (config, scale), 1.0 / rate);
        }
        let unused = renderer.draw(&mut commands, (config, &mood), lighting, &view, &output);
        streamer.release(unused);
        if let Some(holes) = renderer.holes() {
            report.add(frame as usize - 4, holes);
        }
        if let Some(ui) = &mut ui {
            let scale = Ui::sharp_scale(config.ui_scale);
            let size = [args.size.0, args.size.1].map(|side| side as f32 / scale);
            ui.look = screens::look(config);
            ui.begin(brick_ui::Input::default(), size, scale, 1.0);
            if let Some(sounds) = &mut sounds {
                let world = |at| renderer.voxel(at);
                sounds.update(&Moment {
                    seconds: 1.0 / 60.0,
                    config,
                    terrain,
                    camera: &camera,
                    world: &world,
                    footing: None,
                    speed: args.fly,
                    running: true,
                    volume: 1.0,
                    active: true,
                });
                sound::show_panel(ui, sounds, theme::MARGIN);
            }
            match &args.screen {
                Some(_) if sounds.is_some() => {}
                None if editor.is_some() => {
                    if let Some(editor) = &mut editor {
                        editor.show(ui, &mut config.clone(), materials, renderer);
                    }
                }
                Some(_) if guide.is_some() => {
                    if let Some(guide) = &guide {
                        guide.show(ui, terrain, &camera, &points);
                    }
                }
                Some(name) => {
                    let place = place::describe(terrain, &camera, config.time);
                    show_screen(ui, name, config, &place)?;
                }
                None => {
                    let (width, height) = (args.size.0 as u32, args.size.1 as u32);
                    let resolution = describe_resolution(width, height, config);
                    stats.show(ui, [&resolution, &describe_position(terrain, &camera)]);
                    let voxel = |at| renderer.voxel(at);
                    let mut enabled = vec![true; terrain.biomes().len()];
                    let mut world = menu::World {
                        terrain,
                        camera: &camera,
                        biomes: terrain.biomes(),
                        enabled: &mut enabled,
                        voxel: &voxel,
                        coverage: 1.0,
                        rings: &renderer.ring_states(camera.voxel()),
                        holes: renderer.holes(),
                        is_draft: world.is_some_and(|w| !w.has_land(terrain.settings())),
                        presets: [&presets, &[]],
                    };
                    menu::show(
                        ui,
                        &mut menu,
                        &mut config.clone(),
                        (&mut false, &mut sound::Debug::default()),
                        &mut world,
                    );
                }
            }
            ui.render(&mut commands, &output);
        }
        let times = commands.times().iter();
        add_steps(&mut passes, times.map(|(name, ms)| (name.as_str(), *ms)));
        let ms = commands.commit().wait()?;
        if let Some(folder) = &args.film {
            save(&output, &folder.join(format!("{frame:04}.png")))?;
        }
        gpu.push(ms);
        report.add_frame(frame as usize, began.elapsed());
        stats.push_gpu(ms);
        stats.push_frame(ms);
        camera.move_by(velocity * (1.0 / rate));
        if args.holes {
            pace.wait();
        } else if args.fly > 0.0 {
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
    if args.holes {
        report.print(&pace, &renderer.ring_states(camera.voxel()));
    }
    save(&output, path)
}

/// The light over the waypoint that the player is on the way to.
fn beacon(guide: &Guide, terrain: &Terrain, points: &Waypoints) -> Option<Beacon> {
    let (at, color) = guide.beacon(terrain, points)?;
    let color = color.map(|c| c.powf(2.2));
    Some(Beacon { at, color })
}

/// Draws the map without a window. It needs nothing of the world but how it is made.
fn map_to_file(
    args: &Args,
    device: &Device,
    config: &Config,
    (mut map, terrain, camera, width): (MapScreen, &Arc<Terrain>, &Camera, f64),
    world: Option<&World>,
    path: &Path,
) -> Result<(), String> {
    let points = &mut waypoints_of(world);
    let around = map::Around {
        terrain: terrain.clone(),
        camera: *camera,
        sun: sun_direction(config.time, config.sun_angle),
        is_creative: config.map_mode > 0.0,
    };
    map.set_world(world.map(World::folder));
    map.follow_player(&around, 0.0);
    let scale = Ui::sharp_scale(config.ui_scale);
    let size = [args.size.0, args.size.1].map(|side| side as f32 / scale);
    map.open(&around);
    map.settle(width, (size[0], size[1]), points);
    let output = device.new_readable_texture(args.size.0, args.size.1);
    let mut ui = Ui::new(device, icons::images())?;
    ui.look = screens::look(config);
    // Sizes are known after the first time.
    for _ in 0..2 {
        ui.begin(brick_ui::Input::default(), size, scale, 1.0);
        map.show(&mut ui, &around, points, theme::MARGIN);
    }
    let queue = device.new_queue();
    let mut gpu = FrameStats::default();
    for _ in 0..args.frames.unwrap_or(1).max(1) {
        let _pool = AutoreleasePool::new();
        let mut commands = queue.new_commands();
        map.draw(&mut commands, &output, &around, points);
        ui.render(&mut commands, &output);
        gpu.push(commands.commit().wait()?);
    }
    if let Some(summary) = gpu.summary() {
        info!("gpu: {summary}");
    }
    save(&output, path)
}

/// Looks around and keeps the eyes above the ground, for measuring. The same in every run.
fn walk(
    camera: &mut Camera,
    terrain: &Terrain,
    body: &Body,
    start_yaw: f32,
    (seconds, step): (f32, f32),
) {
    camera.yaw = start_yaw + 0.9 * (seconds * 0.9).sin();
    camera.pitch = -0.1 + 0.2 * (seconds * 1.7).sin();
    let [x, _, z] = camera.voxel();
    let eyes = f64::from(terrain.height(x, z).max(0)) + body.eyes();
    // Steps in the ground are smoothed out, as the player does.
    camera.position[1] += (eyes - camera.position[1]) * f64::from(1.0 - (-20.0 * step).exp());
}

/// Draws one of the screens around the game by its name.
fn show_screen(ui: &mut Ui, name: &str, config: &Config, place: &str) -> Result<(), String> {
    let settings = |page| Screen::Settings {
        page,
        from_title: false,
    };
    let mut screen = match name {
        "title" => Screen::Title,
        "pause" => Screen::Pause,
        "worlds" | "delete" => Screen::Worlds {
            picked: 1,
            is_deleting: name == "delete",
        },
        "graphics" => settings(0),
        "image" => settings(1),
        "sound" => settings(2),
        "controls" => settings(3),
        "keys" => settings(4),
        "loading" => {
            screens::show_loading(ui, Some(0.6), 1.0);
            return Ok(());
        }
        "components" => {
            gallery::Gallery::default().show(ui);
            return Ok(());
        }
        _ => return Err(format!("there is no screen `{name}`")),
    };
    let example = |(name, folder): (&str, &str)| Listed {
        name: name.into(),
        folder: folder.into(),
        is_open: false,
    };
    let worlds = [
        ("Welt 830215", "welt-830215"),
        ("Welt 311464", "welt-311464"),
        ("Welt 311464", "welt-311464-2"),
        ("Die Insel hinter dem großen Gebirge im Norden", "insel"),
    ];
    let worlds = worlds.map(example);
    screens::show(ui, &mut screen, &mut config.clone(), (place, &worlds));
    Ok(())
}

fn save(image: &Texture, path: &Path) -> Result<(), String> {
    png::write(path, image.size().0, &image.read())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    info!("saved {}", path.display());
    Ok(())
}

/// Hands at most one new ring to the renderer, so that no frame has to wait for several. Without a
/// camera to follow, the world stays where it is loaded.
fn stream(
    renderer: &mut Renderer,
    streamer: &Streamer,
    follow: Option<(&Camera, Vec3)>,
    (config, scale): (&Config, Scale),
) {
    let _span = trace::span(Lane::Main, "Welt übernehmen");
    if let Some((camera, velocity)) = follow {
        streamer.set_focus(Focus {
            position: camera.voxel(),
            velocity: velocity.to_array().map(|v| v as i32),
            at_once: false,
            rings: rings_for(config, scale),
        });
    }
    if renderer.wants_ring() {
        streamer.request();
    }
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
    /// For the debug menu: those that come with the game, and those saved by the player.
    presets: Vec<Preset>,
    own_presets: Vec<Preset>,
    terrain: Arc<Terrain>,
    streamer: Streamer,
    /// The mood around the camera, which follows the place with some delay.
    mood: Mood,
    /// Seconds until the world is built anew, after a change of its settings.
    rebuild_in: Option<f32>,
    camera: Camera,
    /// Where the eyes look, which may lag behind the camera. See `Config::camera_lag`.
    look: Look,
    /// The body on the ground. `None` while flying.
    player: Option<Player>,
    /// Whether `--reference` asks to find light by brute force.
    is_reference: bool,
    input: Input,
    /// Of the camera, in voxels per second.
    velocity: Vec3,
    in_flight: VecDeque<Submission>,
    /// Measures the steps of frames on the GPU while the timeline asks for it. `None` if the GPU
    /// cannot.
    timer: Option<Timer>,
    /// When the last frame was due, if there is a limit.
    due: Option<Instant>,
    config: Config,
    /// `None` when nothing is kept, as with most options.
    saves: Option<Saves>,
    /// The one that is played.
    world: Option<World>,
    /// Of which land the waypoints and the map are: the folder that keeps them, and its seed. There
    /// is no folder for land that is not the one of the world, such as after a change in the debug
    /// menu. `None` before any was built.
    home: Option<(Option<PathBuf>, u32)>,
    /// Seconds since the place of the player was saved.
    unsaved_for: f32,
    /// All worlds, for the menu.
    worlds: Vec<World>,
    ui: Ui,
    gallery: gallery::Gallery,
    /// What the interface looks like in which biome, and the colors it takes that from.
    materials: Vec<Material>,
    /// Size of the interface. Follows the setting, but not while the mouse is dragging it.
    ui_scale: f32,
    screen: Screen,
    /// The debug menu.
    menu_open: bool,
    /// Zooms in while R is held.
    zoom: Zoom,
    debug: Menu,
    /// All biomes, also those that the debug menu switched off, and which of them are on.
    all_biomes: Vec<Biome>,
    biomes_on: Vec<bool>,
    /// While the world around the camera is loading: frames since it is complete.
    loading: Option<u32>,
    /// When that began, for the log.
    loading_since: Instant,
    /// How much the loading screen covers the world, from 0 to 1.
    cover: f32,
    /// How far the camera has turned behind the main menu.
    title_turn: f32,
    /// For `--walk`: for how long, and which way it looked at the start.
    walked: Option<(f32, f32)>,
    /// Whether the mouse steered the camera in the last frame.
    was_captured: bool,
    arrow_repeat: Repeat,
    stats: Stats,
    map: MapScreen,
    waypoints: Waypoints,
    guide: Guide,
    /// What happens on the testing ground.
    show: Show,
    /// What is in the air.
    wild: Wild,
    editor: Editor,
    /// `None` when the game runs by itself, as for measurements.
    sounds: Option<Sounds>,
    /// Seconds that the keys will still be explained for.
    hint_left: f32,
}

impl Session {
    fn new(
        device: &Device,
        config: Config,
        (renderer, materials): (Renderer, Vec<Material>),
        (mut assets, terrain, streamer): (Assets, Arc<Terrain>, Streamer),
        (saves, world): (Option<Saves>, Option<World>),
        camera: Camera,
    ) -> Result<Self, String> {
        let surface = Surface::new(device, config.vsync > 0.0);
        let (width, height) = (config.width as u32, config.height as u32);
        let all_biomes = terrain.biomes().to_vec();
        let ui = Ui::new(device, icons::images())?;
        let mut map = MapScreen::new(device)?;
        map.set_materials(&materials);
        let editor = Editor::new(assets.effects());
        let mut session = Self {
            queue: device.new_queue(),
            window: Window::open("Brickstorm", width, height, surface.layer()),
            surface,
            renderer,
            mood: mood_at(&terrain, &camera, &config),
            look: Look::of(&camera),
            presets: assets.presets(),
            own_presets: Vec::new(),
            saves,
            world,
            home: None,
            unsaved_for: 0.0,
            worlds: Vec::new(),
            assets,
            terrain,
            streamer,
            rebuild_in: None,
            camera,
            input: Input::default(),
            player: None,
            is_reference: false,
            velocity: Vec3::default(),
            in_flight: VecDeque::new(),
            timer: Timer::new(device),
            due: None,
            ui,
            gallery: gallery::Gallery::default(),
            materials,
            ui_scale: config.ui_scale,
            screen: Screen::Title,
            menu_open: false,
            zoom: Zoom::default(),
            debug: Menu::default(),
            biomes_on: vec![true; all_biomes.len()],
            all_biomes,
            loading: Some(0),
            loading_since: Instant::now(),
            cover: 1.0,
            title_turn: 0.0,
            walked: None,
            was_captured: false,
            arrow_repeat: Repeat::default(),
            stats: Stats::default(),
            map,
            waypoints: Waypoints::default(),
            guide: Guide::default(),
            show: Show::default(),
            wild: Wild::default(),
            editor,
            sounds: None,
            hint_left: HINT_SECONDS,
            config,
            device: device.clone(),
        };
        if let Some(saves) = &session.saves {
            session.own_presets = presets::load_own(&saves.presets_path());
        }
        session.check_version();
        session.go_home();
        Ok(session)
    }

    fn run(mut self, args: &Args) -> Result<(), String> {
        self.show = Show::new(args.effect.clone(), self.renderer.effects())?;
        self.is_reference = args.reference;
        // Options that place or move the camera are about the view.
        if args.camera.is_none() && args.fly == 0.0 && args.walk == 0.0 {
            self.player = Some(self.new_player());
        }
        // Whoever asks for a certain view wants to see it right away.
        let is_automatic = args.is_automatic();
        let is_moving = args.fly > 0.0 || args.walk > 0.0;
        if is_automatic || args.camera.is_some() || args.biome.is_some() || is_moving {
            self.screen = Screen::Game;
        }
        if is_automatic {
            self.loading = None;
            self.cover = 0.0;
        } else {
            self.sounds = Some(Sounds::new());
        }
        if args.gpu_steps {
            trace::measure_gpu_steps(true);
        }
        if args.editor {
            if let Some(name) = &args.effect {
                self.editor.choose(name);
            }
            self.open_editor();
        }
        let mut running = Running {
            session: &mut self,
            args,
            frames: FrameStats::default(),
            gpu: FrameStats::default(),
            steps: Vec::new(),
            rendered: 0,
            skipped: 0,
            last_frame: None,
            start: Instant::now(),
            counts: !args.fullscreen,
            wants_full_screen: args.fullscreen,
            failed: None,
        };
        while window::pump(&mut running) && !running.is_done() {
            window::Host::frame(&mut running);
            if running.failed.is_some() {
                break;
            }
        }
        let Running {
            frames,
            gpu,
            steps,
            rendered,
            skipped,
            failed,
            ..
        } = running;
        self.map.save_explored();
        self.map.save_names(&self.waypoints);
        self.save_player();
        if let Some(e) = failed {
            return Err(e);
        }

        for submission in &self.in_flight {
            submission.wait()?;
        }
        info!("rendered {rendered} frames, skipped {skipped} while off screen");
        // With a little room, because the display does not tick to the microsecond.
        let shares = [120.0, 100.0, 60.0].map(|fps| frames.share_above(1050.0 / fps) * 100.0);
        if let (Some(frames), Some(gpu)) = (frames.summary(), gpu.summary()) {
            let (width, height, _) = self.window.pixel_size();
            info!("window: {width}x{height}");
            info!("frame: {frames}");
            info!("gpu:   {gpu}");
            info!(
                "slower than 120 FPS: {:.1} %, 100 FPS: {:.1} %, 60 FPS: {:.2} %",
                shares[0], shares[1], shares[2]
            );
        }
        for (name, stats) in &steps {
            if let Some(summary) = stats.summary() {
                info!("{name:>20}: {summary}");
            }
        }
        Ok(())
    }

    /// Whether time passes and keys steer the player.
    fn is_playing(&self) -> bool {
        self.screen == Screen::Game && self.loading.is_none()
    }

    /// Waits until the next frame is due.
    fn limit_frame_rate(&mut self) {
        let limit = self.config.max_fps;
        if limit >= UNLIMITED_FPS {
            self.due = None;
            return;
        }
        let step = Duration::from_secs_f32(1.0 / limit);
        let now = Instant::now();
        // Frames follow a schedule. Counting from when the last one really started would add up
        // every delay. Only who is far behind starts over.
        let due = self.due.map_or(now, |due| due + step);
        let due = if due + step < now { now } else { due };
        self.due = Some(due);
        // Sleeping takes longer than asked for. Wait out the rest.
        let left = due.saturating_duration_since(now);
        std::thread::sleep(left.saturating_sub(SLEEP_MARGIN));
        while Instant::now() < due {
            std::hint::spin_loop();
        }
    }

    /// Lets the sound follow what happens.
    fn update_sounds(&mut self, seconds: f32) {
        // Ears follow the camera, not the eyes: the sound does not lag behind the mouse.
        let view = self.view_looking(Look::of(&self.camera));
        let is_at_title = self.is_at_title();
        let is_playing = self.is_playing();
        let Some(sounds) = &mut self.sounds else {
            return;
        };
        if let Some(feedback) = self.ui.take_feedback() {
            sounds.answer(feedback);
        }
        let volume = match self.screen {
            Screen::Game => 1.0,
            Screen::Map => MAP_VOLUME,
            _ if is_at_title => TITLE_VOLUME,
            _ => PAUSE_VOLUME,
        };
        let scale = self.terrain.settings().scale;
        let world = |at| self.renderer.voxel(at);
        let player = self.player.as_ref().filter(|_| is_playing);
        sounds.update(&Moment {
            seconds,
            config: &self.config,
            terrain: &self.terrain,
            camera: &view,
            world: &world,
            footing: player.map(|player| player.footing(&world, scale)),
            speed: self.velocity.length() * scale.meters(),
            running: is_playing || is_at_title,
            volume: volume * (1.0 - self.cover),
            active: self.window.is_active(),
        });
    }

    /// Covers the world until everything around the camera is there.
    fn update_loading(&mut self, seconds: f32) {
        if let Some(warm) = self.loading {
            let complete = self.coverage() >= 1.0;
            let warm = if complete { warm + 1 } else { 0 };
            self.loading = (warm < WARM_UP_FRAMES).then_some(warm);
            if self.loading.is_none() {
                let ms = self.loading_since.elapsed().as_millis();
                info!("world loaded in {ms} ms");
            }
            self.cover = 1.0;
        } else {
            self.cover = (self.cover - seconds / COVER_FADE).max(0.0);
        }
    }

    /// Whether rings around the camera are missing, so that there is only the loading screen to see.
    fn is_filling(&self) -> bool {
        self.loading.is_some() && self.coverage() < 1.0
    }

    /// Takes the next ring as soon as it is built. Nobody sees the world yet, so it is copied in one
    /// go. In parts, as in [`stream`], a ring takes about 30 frames, and none of them pass while the
    /// window is hidden.
    fn fill_world(&mut self) -> Result<(), String> {
        // The GPU must not read what changes here.
        for submission in &self.in_flight {
            submission.wait()?;
        }
        self.streamer.release(self.renderer.finish_rings());
        if let Some(update) = self.streamer.poll() {
            self.streamer.release(self.renderer.apply_now(update));
        }
        let focus = whole_world(&self.camera, &self.config, &self.terrain);
        self.streamer.set_focus(focus);
        self.streamer.request();
        Ok(())
    }

    /// Draws more of the frames that light needs to settle than the display can show. The loading
    /// screen will cover them.
    fn warm_up(
        &mut self,
        lighting: Lighting,
        view: &Camera,
        target: &Texture,
    ) -> Result<(), String> {
        let start = Instant::now();
        while let Some(warm) = self.loading
            && warm < WARM_UP_FRAMES
            && start.elapsed() < WARM_UP_STEP
        {
            let mut commands = self.queue.new_commands();
            let look = (&self.config, &self.mood);
            let unused = self
                .renderer
                .draw(&mut commands, look, lighting, view, target);
            self.streamer.release(unused);
            commands.commit().wait()?;
            self.loading = Some(warm + 1);
        }
        Ok(())
    }

    /// How much of the world around the camera is loaded, from 0 to 1.
    fn coverage(&self) -> f32 {
        let levels = rings_for(&self.config, self.terrain.settings().scale);
        self.renderer.coverage(self.camera.voxel(), levels)
    }

    /// Whether keys are letters of a name.
    fn is_typing(&self) -> bool {
        match self.screen {
            Screen::Map => self.map.is_naming(),
            Screen::Editor => self.editor.is_typing(),
            _ => false,
        }
    }

    fn handle_keys(&mut self) {
        let is_typing = self.is_typing();
        if self.input.pressed(key::F) && !is_typing {
            self.window.toggle_full_screen();
        }
        if self.input.pressed(key::M) && !is_typing {
            if self.is_playing() {
                self.open_map();
            } else if self.screen == Screen::Map {
                self.go_to_screen(Screen::Game);
            }
        }
        if self.screen == Screen::Map && !is_typing {
            let keys = [key::H, key::TAB];
            self.stats.visible ^= keys.iter().any(|key| self.input.pressed(*key));
        }
        if self.is_playing() {
            if self.input.pressed(key::G) {
                self.toggle_flying();
            }
            self.stats.visible ^= self.input.pressed(key::H);
            if self.input.pressed(key::N) {
                self.mark_here();
            }
            if self.input.pressed(key::TAB) {
                self.toggle_debug_menu();
            }
        }
        // A list that is open closes first.
        if self.input.pressed(key::ESCAPE) && !self.ui.close_popup() {
            match self.screen {
                Screen::Game if self.menu_open => self.toggle_debug_menu(),
                Screen::Game => self.go_to_screen(Screen::Pause),
                Screen::Pause => self.go_to_screen(Screen::Game),
                Screen::Map => {
                    if !self.map.step_back() {
                        self.go_to_screen(Screen::Game);
                    }
                }
                Screen::Editor => {
                    if !self.editor.step_back() {
                        self.close_editor();
                    }
                }
                Screen::Settings { .. } => self.close_settings(),
                Screen::Components => self.go_to_screen(Screen::Game),
                Screen::Worlds {
                    picked,
                    is_deleting: true,
                } => {
                    self.screen = Screen::Worlds {
                        picked,
                        is_deleting: false,
                    };
                }
                Screen::Worlds { .. } => self.go_to_screen(Screen::Title),
                Screen::Title => {}
            }
        }
        // Pause when the player switches to another app.
        let captured = self.window.is_captured();
        if self.screen == Screen::Game && !self.menu_open && self.was_captured && !captured {
            self.go_to_screen(Screen::Pause);
        }
        self.was_captured = self.window.is_captured();
        self.window.captures_clicks = self.screen == Screen::Game && !self.menu_open;
    }

    fn toggle_debug_menu(&mut self) {
        self.menu_open = !self.menu_open;
        self.ui.forget_focus();
        self.capture_mouse(!self.menu_open);
        if !self.menu_open {
            self.save_settings();
        }
    }

    fn capture_mouse(&mut self, captured: bool) {
        self.window.set_captured(captured);
        self.was_captured = captured;
    }

    /// What the map shows of the game.
    fn around(&self) -> map::Around {
        map::Around {
            terrain: self.terrain.clone(),
            camera: self.camera,
            sun: sun_direction(self.config.time, self.config.sun_angle),
            is_creative: self.config.map_mode > 0.0,
        }
    }

    fn open_map(&mut self) {
        self.go_to_screen(Screen::Map);
        let around = self.around();
        self.map.open(&around);
    }

    /// Makes a waypoint where the player is.
    fn open_editor(&mut self) {
        // Only the effect that is being changed is shown.
        self.show.restart();
        let origin = editor::place_for(&self.camera, &self.terrain);
        self.editor.open(origin, &self.camera, &self.config);
        self.go_to_screen(Screen::Editor);
    }

    fn close_editor(&mut self) {
        let camera = self.editor.close(&mut self.renderer, &mut self.config);
        self.camera = camera.unwrap_or(self.camera);
        self.go_to_screen(Screen::Game);
    }

    fn mark_here(&mut self) {
        let at = self.around().player();
        let point = waypoints::suggest(&self.terrain, at, self.waypoints.all());
        self.guide.tell(format!("Wegpunkt: {}", point.name));
        self.waypoints.add(point);
        self.waypoints.save();
        if let Some(sounds) = &mut self.sounds {
            sounds.answer(brick_ui::Feedback::Pressed);
        }
    }

    fn go_to_screen(&mut self, screen: Screen) {
        if self.screen == Screen::Map && screen != Screen::Map {
            self.map.close();
        }
        if screen != Screen::Game {
            self.save_player();
        }
        self.screen = screen;
        self.menu_open = false;
        self.ui.forget_focus();
        self.capture_mouse(screen == Screen::Game);
    }

    fn close_settings(&mut self) {
        self.save_settings();
        self.go_to_screen(if self.is_at_title() {
            Screen::Title
        } else {
            Screen::Pause
        });
    }

    fn save_settings(&self) {
        if let Some(saves) = &self.saves
            && let Err(e) = saves.save_settings(&self.config)
        {
            error!("settings not saved: {e}");
        }
    }

    /// Continues with what is kept of this land. Only that of the world has a place for it. Other
    /// land is to try out, and what happens there must not end up in the world.
    fn go_home(&mut self) {
        let settings = self.terrain.settings();
        let is_whole = !self.biomes_on.contains(&false);
        let world = self.world.as_ref();
        let folder = world
            .filter(|world| is_whole && world.has_land(settings))
            .map(|world| world.folder().to_path_buf());
        let home = Some((folder.clone(), settings.seed));
        if self.home == home {
            return;
        }
        self.home = home;
        let folder = folder.as_deref();
        let is_map_kept = self.map.set_world(folder);
        self.waypoints = folder.map_or_else(Waypoints::default, Waypoints::load);
        if folder.is_some() && !(is_map_kept && self.waypoints.are_kept()) {
            let text = "Karte oder Wegpunkte sind nicht lesbar. Neues wird nicht gespeichert.";
            self.guide.tell(text.into());
        }
    }

    fn is_at_home(&self) -> bool {
        matches!(self.home, Some((Some(_), _)))
    }

    /// Whether this is other land than that of the world.
    fn is_draft(&self) -> bool {
        self.world.is_some() && !self.is_at_home()
    }

    fn save_player(&mut self) {
        self.unsaved_for = 0.0;
        let Some(world) = self.world.as_ref().filter(|_| self.is_at_home()) else {
            return;
        };
        let meters = f64::from(self.terrain.settings().scale.meters());
        world.save_stay(&Stay {
            place: Some(Place {
                at: self.camera.position.map(|c| c * meters),
                yaw: self.camera.yaw,
                pitch: self.camera.pitch,
            }),
            time: self.config.time,
        });
    }

    /// Warns if the world was made by another version of the game.
    fn check_version(&mut self) {
        if let Some(world) = &self.world
            && world.version != saves::VERSION
        {
            let (name, made, now) = (&world.name, &world.version, saves::VERSION);
            warn!("{name} was made with version {made}. In {now}, its land may be different");
            let text = format!("{name} ist aus Version {made}. Das Land kann jetzt anders sein.");
            self.guide.tell(text);
        }
    }

    /// Leaves the world, and goes on in another one, where the player was the last time.
    fn open_world(&mut self, mut world: World) -> Result<(), String> {
        self.save_player();
        self.map.save_explored();
        self.home = None;
        world.apply(&mut self.config);
        let stay = world.load_stay();
        self.config.time = stay.time;
        self.biomes_on.fill(true);
        self.world = Some(world);
        self.check_version();
        self.build_world(None)?;
        let camera = match stay.place {
            Some(place) => camera_at(&self.terrain, &self.config, place),
            None => starting_camera(&self.terrain, [0, 0], None),
        };
        self.arrive(camera);
        // Now it is the one that was played last.
        self.save_player();
        Ok(())
    }

    /// Shows the list of worlds, with the one that is played picked.
    fn list_worlds(&mut self) {
        self.worlds = self.saves.as_ref().map_or(Vec::new(), |saves| {
            saves.worlds().unwrap_or_else(|e| {
                error!("no list of worlds: {e}");
                Vec::new()
            })
        });
        let is_played = |world: &World| self.is_played(world);
        let picked = self.worlds.iter().position(is_played).unwrap_or(0);
        self.go_to_screen(Screen::Worlds {
            picked,
            is_deleting: false,
        });
    }

    fn is_played(&self, world: &World) -> bool {
        let played = self.world.as_ref().map(World::folder);
        played == Some(world.folder())
    }

    /// Deletes a world with everything in it. If it is the one that is played, the game goes on in
    /// the last one before it.
    fn delete_world(&mut self, world: World) -> Result<(), String> {
        let is_played = self.is_played(&world);
        if is_played {
            // Nothing is left to be saved there.
            self.map.set_world(None);
            self.waypoints = Waypoints::default();
            self.home = None;
            self.world = None;
        }
        if let Err(e) = world.delete() {
            error!("the world was not deleted: {e}");
        }
        if is_played && let Some(saves) = &self.saves {
            let next = saves.last_world()?;
            self.open_world(next)?;
        }
        self.list_worlds();
        Ok(())
    }

    /// Does what the player chose on one of the screens around the game.
    fn choose(&mut self, choice: Choice) -> Result<(), String> {
        match choice {
            Choice::Play => self.go_to_screen(Screen::Game),
            Choice::NewWorld => {
                self.new_world()?;
                self.go_to_screen(Screen::Game);
            }
            Choice::OpenWorlds => self.list_worlds(),
            Choice::PlayWorld(i) => {
                let world = self.worlds.swap_remove(i);
                self.open_world(world)?;
                self.go_to_screen(Screen::Game);
            }
            Choice::DeleteWorld(i) => {
                let world = self.worlds.swap_remove(i);
                self.delete_world(world)?;
            }
            Choice::OpenSettings => {
                let from_title = self.screen == Screen::Title;
                self.go_to_screen(Screen::Settings {
                    page: 0,
                    from_title,
                });
            }
            Choice::CloseSettings => self.close_settings(),
            Choice::ToggleFullScreen => self.window.toggle_full_screen(),
            Choice::GoToTitle => self.go_to_screen(Screen::Title),
            Choice::Quit => self.window.close(),
        }
        Ok(())
    }

    /// Makes a world with another seed, from the land that the settings ask for.
    fn new_world(&mut self) -> Result<(), String> {
        let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let time = time.map_or(0, |t| t.as_millis());
        let seed = (time % 1_000_000) as f32;
        if let Some(saves) = &self.saves {
            let land = Config {
                seed,
                ..self.config.clone()
            };
            match saves.create(&land) {
                Ok(world) => self.open_world(world)?,
                Err(e) => {
                    error!("no new world: {e}");
                    self.guide
                        .tell("Die neue Welt lässt sich nicht speichern.".into());
                }
            }
            return Ok(());
        }
        self.config.seed = seed;
        self.build_world(None)?;
        self.go_to([0, 0], None);
        Ok(())
    }

    /// Whether the main menu is open, or the settings that were opened from there.
    fn is_at_title(&self) -> bool {
        match self.screen {
            Screen::Title | Screen::Worlds { .. } => true,
            Screen::Settings { from_title, .. } => from_title,
            _ => false,
        }
    }

    /// What to show the world from: the eyes, which may lag behind the camera.
    fn view(&self) -> Camera {
        if self.screen == Screen::Editor {
            let scale = self.terrain.settings().scale;
            return self.editor.camera(self.camera.fov, scale);
        }
        self.view_looking(self.look)
    }

    /// The same, for a view that points at `looking`. Behind the main menu, that is a slow look
    /// around.
    fn view_looking(&self, looking: Look) -> Camera {
        let mut view = self.camera;
        view.yaw = looking.yaw;
        view.pitch = looking.pitch;
        if self.is_at_title() {
            let [x, y, z] = view.voxel();
            // Not into a ceiling, or the leaves of a tree.
            let is_free = |up: &i32| matches!(self.renderer.voxel([x, y + up, z]), None | Some(0));
            let free = (1..=TITLE_HEIGHT).take_while(is_free).count();
            view.move_by(vec3(0.0, free.saturating_sub(4) as f32, 0.0));
            view.yaw += self.title_turn;
            view.pitch = -0.12;
        }
        view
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
        let pixels_per_point = Ui::sharp_scale(scale * self.ui_scale);
        let pressed =
            |plus, minus| i32::from(input.pressed(plus)) - i32::from(input.pressed(minus));
        let events = if self.menu_open || self.screen != Screen::Game {
            let (x, y) = input.cursor;
            brick_ui::Input {
                cursor: [x, y].map(|c| c as f32 * scale / pixels_per_point),
                pressed: mouse_down,
                reset_pressed: input.buttons & 2 != 0,
                scroll: input.scroll as f32,
                move_focus: pressed(key::DOWN, key::UP),
                change: pressed(key::RIGHT, key::LEFT) + self.arrow_repeat.advance(input, seconds),
                reset: input.pressed(key::R) && !self.is_typing(),
                activate: input.pressed(key::RETURN) && !self.is_typing(),
            }
        } else {
            brick_ui::Input::default()
        };
        let size = [width, height].map(|side| side as f32 / pixels_per_point);
        let cursor = events.cursor;
        self.ui.look = screens::look(&self.config);
        self.ui.density = scale;
        self.ui.begin(events, size, pixels_per_point, seconds);

        let around = self.around();
        let points = &mut self.waypoints;
        let mut request = self.map.update(
            &self.input,
            ((size[0], size[1]), cursor),
            &around,
            points,
            seconds,
        );
        if self.screen == Screen::Map {
            let mut top = theme::MARGIN;
            if self.stats.visible {
                let [land, tiles] = self.map.describe();
                self.stats.show(&mut self.ui, [&land, &tiles]);
                top = self.ui.last_area().bottom() + theme::WIDE_GAP;
            }
            request = request.or(self.map.show(&mut self.ui, &around, points, top));
        }
        match request {
            Some(Request::Close) => self.go_to_screen(Screen::Game),
            Some(Request::Travel(at)) => self.travel_to(at),
            Some(Request::SetCreative(is_creative)) => {
                self.config.map_mode = f32::from(is_creative);
                self.save_settings();
            }
            None => {}
        }

        let progress = (self.screen == Screen::Game).then(|| match self.loading {
            Some(_) => self.coverage(),
            None => 1.0,
        });
        screens::show_loading(&mut self.ui, progress, self.cover);
        // No other screen shows it.
        let place = if matches!(self.screen, Screen::Title | Screen::Pause) {
            place::describe(&self.terrain, &self.camera, self.config.time)
        } else {
            String::new()
        };
        let worlds = self.worlds.iter().map(|world| Listed {
            name: world.name.clone(),
            folder: (world.folder().file_name())
                .map_or_else(String::new, |name| name.to_string_lossy().into()),
            is_open: self.is_at_home() && self.is_played(world),
        });
        let worlds: Vec<_> = worlds.collect();
        let seen = (&*place, &*worlds);
        if let Some(choice) = screens::show(&mut self.ui, &mut self.screen, &mut self.config, seen)
        {
            self.choose(choice)?;
        }
        self.surface.set_vsync(self.config.vsync > 0.0);
        if self.screen == Screen::Editor {
            self.editor.update(&self.input, cursor);
            let request = self.editor.show(
                &mut self.ui,
                &mut self.config,
                &self.materials,
                &self.renderer,
            );
            if request == Some(editor::Request::Save) {
                let result = self.assets.save_effect(self.editor.effect());
                self.editor.saved(result);
            }
        }
        if self.screen == Screen::Components {
            self.gallery.show(&mut self.ui);
        }
        if self.screen != Screen::Game || self.loading.is_some() {
            return Ok(());
        }

        let overlays = !self.debug.hide_overlays;
        let mut top = theme::MARGIN;
        if self.stats.visible && overlays {
            let resolution = describe_resolution(width, height, &self.config);
            let position = describe_position(&self.terrain, &self.camera);
            self.stats.show(&mut self.ui, [&resolution, &position]);
            top = self.ui.last_area().bottom() + theme::WIDE_GAP;
        }
        if let Some(sounds) = self.sounds.as_mut().filter(|_| overlays) {
            sound::show_panel(&mut self.ui, sounds, top);
        }
        // Whoever opens the menu has understood.
        if self.menu_open {
            self.hint_left = self.hint_left.min(HINT_FADE);
        }
        self.hint_left -= seconds;
        if overlays {
            let view = self.view();
            self.guide
                .show(&mut self.ui, &self.terrain, &view, &self.waypoints);
        }
        if self.hint_left > 0.0 && overlays {
            let opacity = (self.hint_left / HINT_FADE).min(1.0);
            stats::show_hints(&mut self.ui, opacity);
        }
        if self.menu_open {
            let mut flying = self.player.is_none();
            let is_draft = self.is_draft();
            let coverage = self.coverage();
            let mut silent = sound::Debug::default();
            let sound = self.sounds.as_mut().map_or(&mut silent, |s| &mut s.debug);
            let renderer = &self.renderer;
            let voxel = |at| renderer.voxel(at);
            let mut world = menu::World {
                terrain: &self.terrain,
                camera: &self.camera,
                biomes: &self.all_biomes,
                enabled: &mut self.biomes_on,
                voxel: &voxel,
                coverage,
                rings: &renderer.ring_states(self.camera.voxel()),
                holes: renderer.holes(),
                is_draft,
                presets: [&self.presets, &self.own_presets],
            };
            let action = menu::show(
                &mut self.ui,
                &mut self.debug,
                &mut self.config,
                (&mut flying, sound),
                &mut world,
            );
            if flying != self.player.is_none() {
                self.toggle_flying();
            }
            match action {
                Some(Action::GoToStart) => self.go_to([0, 0], None),
                Some(Action::GoToBiome(biome)) => {
                    // The world may not have been built anew with it yet.
                    let name = &self.all_biomes[biome].name;
                    let found = self.terrain.biomes().iter().position(|b| b.name == *name);
                    if let Some(biome) = found {
                        let [x, _, z] = self.camera.voxel();
                        self.go_to([x, z], Some(biome));
                    }
                }
                Some(Action::Rise(meters)) => {
                    let voxels = meters / self.terrain.settings().scale.meters();
                    self.place_at(self.camera.position[1] + f64::from(voxels));
                }
                Some(Action::Land) => {
                    let [x, _, z] = self.camera.voxel();
                    let scale = self.terrain.settings().scale;
                    let ground = self.terrain.height(x, z).max(0);
                    self.place_at(f64::from(ground) + f64::from(1.0 / scale.meters()));
                }
                Some(Action::NewWorld) => {
                    self.new_world()?;
                }
                Some(Action::OpenEditor) => self.open_editor(),
                Some(Action::ShowComponents) => self.go_to_screen(Screen::Components),
                Some(Action::ResetSettings) => self.reset_settings(),
                Some(Action::RestoreLand) => {
                    self.biomes_on.fill(true);
                    if let Some(world) = &self.world {
                        world.apply(&mut self.config);
                    }
                }
                Some(Action::ApplyPreset(i)) => {
                    let mut presets = self.presets.iter().chain(&self.own_presets);
                    if let Some(preset) = presets.nth(i) {
                        preset.apply(&mut self.config);
                    }
                }
                Some(Action::SavePreset) => {
                    if let Some(saves) = &self.saves {
                        let path = saves.presets_path();
                        if let Err(e) = presets::save_own(&path, &self.config) {
                            error!("the preset was not saved: {e}");
                        }
                        self.own_presets = presets::load_own(&path);
                    } else {
                        warn!("the preset was not saved: with options, nothing is kept");
                    }
                }
                None => {}
            }
        }
        Ok(())
    }

    fn toggle_flying(&mut self) {
        self.player = match self.player {
            Some(_) => None,
            None => Some(self.new_player()),
        };
    }

    /// The player with the eyes where the camera is.
    fn new_player(&self) -> Player {
        Player::with_eyes_at(self.camera.position, body(&self.config, &self.terrain))
    }

    /// Moves the camera up or down to a height in voxels, and the player with it.
    fn place_at(&mut self, y: f64) {
        self.camera.position[1] = y;
        self.velocity = Vec3::default();
        if self.player.is_some() {
            self.player = Some(self.new_player());
        }
    }

    /// Moves to a good spot close to a place, or to the closest one in a biome.
    fn go_to(&mut self, from: [i32; 2], biome: Option<usize>) {
        let camera = starting_camera(&self.terrain, from, biome);
        self.arrive(camera);
    }

    /// Moves to a place that was chosen on the map, in meters.
    fn travel_to(&mut self, at: [f64; 2]) {
        let scale = self.terrain.settings().scale;
        let from = at.map(|c| (c / f64::from(scale.meters())).floor() as i32);
        let [x, z] = self.terrain.find_spot_near(from).unwrap_or(from);
        let ground = self.terrain.height(x, z).max(0);
        let position = [
            f64::from(x) + 0.5,
            f64::from(ground) + f64::from(1.0 / scale.meters()),
            f64::from(z) + 0.5,
        ];
        self.map.close_at_once();
        self.go_to_screen(Screen::Game);
        self.arrive(Camera {
            position,
            pitch: -0.1,
            ..self.camera
        });
    }

    /// Continues from another place, once the world is loaded there.
    fn arrive(&mut self, camera: Camera) {
        self.camera = Camera {
            fov: self.camera.fov,
            ..camera
        };
        self.look = Look::of(&self.camera);
        self.velocity = Vec3::default();
        self.wild.forget();
        // Or the world would never load there.
        self.debug.frozen = false;
        self.mood = mood_at(&self.terrain, &self.camera, &self.config);
        if self.coverage() < 1.0 {
            self.loading = Some(0);
            self.loading_since = Instant::now();
            self.cover = 1.0;
        }
        if self.player.is_some() {
            self.player = Some(self.new_player());
        }
    }

    /// Builds the world anew from the settings, and from other biomes and trees if there are any.
    /// Biomes switched off in the debug menu stay off.
    fn build_world(&mut self, nature: Option<Nature>) -> Result<(), String> {
        // Before this land is gone.
        self.save_player();
        let was_draft = self.is_draft() && self.home.is_some();
        let mut trees = self.terrain.trees().to_vec();
        if let Some((biomes, kinds)) = nature {
            trees = kinds;
            let is_off = |name: &str| {
                let mut all = self.all_biomes.iter().zip(&self.biomes_on);
                all.any(|(biome, on)| !on && biome.name == name)
            };
            self.biomes_on = biomes.iter().map(|biome| !is_off(&biome.name)).collect();
            self.all_biomes = biomes;
        }
        let old = self.terrain.settings().scale;
        let was_stage = self.terrain.settings().stage;
        let biomes = self.enabled_biomes();
        let settings = WorldSettings::from(&self.config);
        self.terrain = Arc::new(Terrain::new(settings, biomes, &trees));
        self.debug.forget_map();
        self.debug.frozen = false;
        self.guide.forget_land();
        self.go_home();
        let scale = self.terrain.settings().scale;
        self.rebuild_in = None;
        self.renderer.forget_world(scale);
        self.show.restart();
        // Stay at the same place, however many voxels away that is now.
        let ratio = f64::from(old.parts()) / f64::from(scale.parts());
        self.camera.position = self.camera.position.map(|p| p * ratio);
        // The ground may be somewhere else now.
        let [x, y, z] = self.camera.voxel();
        let ground = self.terrain.height(x, z).max(0) + scale.size(10);
        if y < ground || self.player.is_some() {
            self.camera.position[1] = f64::from(ground);
        }
        if self.player.is_some() {
            self.player = Some(self.new_player());
        }
        if was_stage != self.terrain.settings().stage {
            self.go_to([0, 0], None);
        }
        let focus = whole_world(&self.camera, &self.config, &self.terrain);
        self.streamer = Streamer::new(self.terrain.clone(), focus);
        // Back from other land, the player is where they left their world.
        if was_draft
            && self.is_at_home()
            && let Some(place) = self
                .world
                .as_mut()
                .and_then(|world| world.load_stay().place)
        {
            self.arrive(camera_at(&self.terrain, &self.config, place));
        }
        Ok(())
    }

    /// The biomes that the debug menu leaves on. All of them, if none is.
    fn enabled_biomes(&self) -> Vec<Biome> {
        let on = self.all_biomes.iter().zip(&self.biomes_on);
        let biomes: Vec<Biome> = on.filter(|(_, on)| **on).map(|(b, _)| b.clone()).collect();
        if biomes.is_empty() {
            self.all_biomes.clone()
        } else {
            biomes
        }
    }

    /// Whether biomes were switched on or off since the world was built.
    fn biomes_changed(&self) -> bool {
        let on = self.all_biomes.iter().zip(&self.biomes_on);
        let wanted = on.filter(|(_, on)| **on).map(|(b, _)| &b.name);
        let built = self.terrain.biomes().iter().map(|b| &b.name);
        self.biomes_on.contains(&true) && wanted.ne(built)
    }

    /// Applies changed files and settings, and lets the mood follow the camera.
    fn update_world(&mut self, seconds: f32) -> Result<(), String> {
        let changes = self.assets.poll();
        if let Some(materials) = changes.materials {
            self.renderer.set_materials(&materials);
            self.map.set_materials(&materials);
            self.materials = materials;
        }
        if let Some(effects) = changes.effects {
            let effects = self.editor.take_files(effects);
            // What runs belongs to the effects from before.
            self.renderer.clear_particles();
            self.show.restart();
            self.wild.forget();
            if let Err(e) = self.renderer.set_effects(effects) {
                error!("particles were not applied: {e}");
            }
        }
        if let Some(presets) = changes.presets {
            self.presets = presets;
        }
        if changes.nature.is_some() {
            self.build_world(changes.nature)?;
        }
        let wanted = WorldSettings::from(&self.config);
        if wanted == *self.terrain.settings() && !self.biomes_changed() {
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

    /// Resets what the menu shows. The window and the land stay.
    fn reset_settings(&mut self) {
        let Config {
            width,
            height,
            stage,
            ..
        } = self.config;
        let mut config = Config {
            width,
            height,
            stage,
            ..Config::default()
        };
        saves::copy_land(&self.config, &mut config);
        self.config = config;
    }

    /// Does the same as `--walk` does without a window.
    fn walk(&mut self, seconds: f32, speed: f32) {
        let (at, yaw) = self.walked.get_or_insert((0.0, self.camera.yaw));
        *at += seconds;
        let body = body(&self.config, &self.terrain);
        walk(&mut self.camera, &self.terrain, &body, *yaw, (*at, seconds));
        let voxel = self.terrain.settings().scale.meters();
        self.velocity = level_forward(&self.camera) * (speed / voxel);
        self.camera.move_by(self.velocity * seconds.min(0.1));
    }

    /// Moves the camera. `forced` is a speed to fly forward at, whatever the keys say.
    fn steer(&mut self, seconds: f32, forced: f32) {
        if self.is_at_title() {
            self.title_turn += seconds * TITLE_TURN;
        }
        if !self.is_playing() {
            self.velocity = Vec3::default();
            return;
        }
        if self.window.is_captured() {
            let (x, y) = self.input.mouse_delta;
            let speed = RADIANS_PER_POINT * self.config.mouse_speed * self.zoom.mouse_speed();
            let up = if self.config.mouse_inverted > 0.0 {
                1.0
            } else {
                -1.0
            };
            self.camera.turn(x as f32 * speed, y as f32 * speed * up);
        }
        let axis = |positive, negative| {
            f32::from(self.input.held(positive)) - f32::from(self.input.held(negative))
        };
        if let Some(player) = &mut self.player {
            // Looking up or down does not change the speed.
            let (ahead, aside) = (axis(key::W, key::S), axis(key::D, key::A));
            let walk = walk_direction(self.camera.yaw, ahead, aside);
            let controls = Controls {
                walk: [f64::from(walk.x), f64::from(walk.z)],
                jump: self.input.held(key::SPACE),
                // Nobody sprints backwards.
                sprint: self.input.held(key::SHIFT) && ahead > 0.0,
                sneak: self.input.held(key::C),
            };
            player.set_body(body(&self.config, &self.terrain));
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
        let voxel = self.terrain.settings().scale.meters();
        let wanted = direction.normalized() * (self.config.speed * boost / voxel)
            + level_forward(&self.camera) * (forced / voxel);
        // Pick up speed and slow down over about a tenth of a second.
        let share = 1.0 - (-seconds * 14.0).exp();
        self.velocity += (wanted - self.velocity) * share;
        // After a stall, do not leap ahead.
        self.camera.move_by(self.velocity * seconds.min(0.1));
    }

    /// Leads the way to a waypoint, and remembers where the player went for the map.
    fn guide_player(&mut self, seconds: f32) {
        // The testing ground is no land that anybody explores.
        if self.is_playing() && !self.terrain.settings().stage {
            let around = self.around();
            self.map.follow_player(&around, seconds);
            self.unsaved_for += seconds;
            if self.unsaved_for > SAVE_EVERY {
                self.save_player();
            }
            let points = &mut self.waypoints;
            if self
                .guide
                .update(&self.terrain, &self.camera, points, seconds)
            {
                points.save();
                if let Some(sounds) = &mut self.sounds {
                    sounds.celebrate();
                }
            }
        }
        let beacon = beacon(&self.guide, &self.terrain, &self.waypoints);
        self.renderer.set_beacon(beacon);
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
        // Asked before the interface, which may start to load another place without covering this one
        // until the next frame.
        let is_filling = self.is_filling();
        self.build_interface((width, height), scale as f32, seconds)?;
        self.update_world(seconds)?;
        self.guide_player(seconds);
        let is_zooming = self.screen == Screen::Game && !self.menu_open && self.input.held(key::R);
        self.zoom.update(is_zooming, self.input.scroll, seconds);
        self.camera.fov = self.zoom.fov(self.config.fov.to_radians());
        if !matches!(self.screen, Screen::Pause | Screen::Map) {
            self.renderer.blow(seconds, &self.config);
            let settings = self.terrain.settings();
            let view = (&self.config, settings.scale);
            if self.is_filling() {
                // Sources would only be forgotten again.
            } else if self.screen == Screen::Editor {
                self.editor.play(&mut self.renderer, view, seconds);
            } else if settings.stage {
                self.show.update(&mut self.renderer, view, seconds);
            }
        }
        // The editor says what is in the air while it is open.
        if self.screen != Screen::Editor {
            let place = (&*self.terrain, &self.camera, &self.config);
            self.wild.update(&mut self.renderer, place, seconds);
        }

        // Nobody sees the world behind the map, so the GPU has all of its time for that. Nor behind
        // the loading screen.
        let is_hidden = is_filling || self.map.covers_all();
        if !is_hidden {
            let follow = (!self.debug.frozen).then_some((&self.camera, self.velocity));
            stream(
                &mut self.renderer,
                &self.streamer,
                follow,
                (&self.config, self.terrain.settings().scale),
            );
        }
        self.look
            .follow(&self.camera, seconds, self.config.camera_lag);
        let view = self.view();
        let lighting = lighting(self.is_reference, &self.config);
        if !is_hidden && !self.is_filling() {
            self.warm_up(lighting, &view, &drawable.texture())?;
        }
        let mut commands = match &mut self.timer {
            Some(timer) if trace::measures_gpu_steps() => self.queue.new_timed_commands(timer),
            _ => self.queue.new_commands(),
        };
        let target = drawable.texture();
        if !is_hidden {
            let unused = self.renderer.draw(
                &mut commands,
                (&self.config, &self.mood),
                lighting,
                &view,
                &target,
            );
            self.streamer.release(unused);
        }
        let around = self.around();
        self.map
            .draw(&mut commands, &target, &around, &self.waypoints);
        commands.step("Oberfläche");
        self.ui.render(&mut commands, &target);
        commands.present(drawable);
        self.in_flight.push_back(commands.commit());

        if self.input.pressed(key::P) && !self.is_typing() {
            let image = self
                .device
                .new_readable_texture(width as usize, height as usize);
            let mut commands = self.queue.new_commands();
            let unused = self.renderer.draw(
                &mut commands,
                (&self.config, &self.mood),
                lighting,
                &view,
                &image,
            );
            self.streamer.release(unused);
            self.map
                .draw(&mut commands, &image, &around, &self.waypoints);
            commands.commit().wait()?;
            if let Err(e) = screenshot_path().and_then(|path| save(&image, &path)) {
                error!("screenshot failed: {e}");
            }
        }
        Ok(true)
    }
}

/// The main loop of a [`Session`], and what it counts.
struct Running<'a> {
    session: &'a mut Session,
    args: &'a Args,
    /// Kept only for --frames runs, like `gpu` and `steps`.
    frames: FrameStats,
    gpu: FrameStats,
    steps: Vec<(String, FrameStats)>,
    rendered: u64,
    skipped: u64,
    last_frame: Option<Instant>,
    start: Instant,
    /// In full screen, frames count once the window and the world are in place.
    counts: bool,
    /// macOS may ignore the request while the window is still opening.
    wants_full_screen: bool,
    /// Why no more frames can be made.
    failed: Option<String>,
}

impl Running<'_> {
    /// Whether `--frames` has all its frames.
    fn is_done(&self) -> bool {
        let made = self.rendered + self.skipped;
        self.args.frames.is_some_and(|n| made >= n)
    }

    fn make_frame(&mut self) -> Result<(), String> {
        let args = self.args;
        let session = &mut *self.session;
        while let Some(result) = session.in_flight.front().and_then(Submission::poll) {
            let done = session.in_flight.pop_front().expect("just polled");
            let ms = result?;
            session.stats.push_gpu(ms);
            trace::record_ms(Lane::Gpu, "GPU", ms);
            record_steps(&done, ms);
            if args.frames.is_some() && self.counts {
                self.gpu.push(ms);
                add_steps(&mut self.steps, done.steps().iter().map(|s| (s.name, s.ms)));
            }
        }
        if args.soak {
            let t = (self.rendered + self.skipped) as f64 * 0.05;
            let size = (700.0 + 300.0 * t.sin(), 500.0 + 200.0 * (t * 1.3).cos());
            session.window.set_content_size(size.0, size.1);
        }

        if self.wants_full_screen && self.start.elapsed().as_secs_f32() > 1.0 {
            self.wants_full_screen = false;
            session.window.toggle_full_screen();
        }
        session.handle_keys();
        if !args.is_automatic() || args.walk > 0.0 {
            session.limit_frame_rate();
        }
        // The renderer relies on this limit.
        if session.in_flight.len() >= MAX_IN_FLIGHT
            && let Some(oldest) = session.in_flight.front()
        {
            oldest.wait()?;
        }

        let now = Instant::now();
        let elapsed = self.last_frame.map(|last| now - last);
        self.last_frame = Some(now);
        self.counts |=
            self.start.elapsed().as_secs_f32() > FULL_SCREEN_SECONDS && session.coverage() >= 1.0;
        if let Some(elapsed) = elapsed {
            let seconds = elapsed.as_secs_f32();
            session.update_loading(seconds);
            if session.is_playing() && session.config.time_speed > 0.0 {
                let time = session.config.time + session.config.time_speed * seconds;
                session.config.time = time % 24.0;
            }
            if args.walk > 0.0 {
                session.walk(seconds, args.walk);
            } else {
                session.steer(seconds, args.fly);
            }
        }
        // Also while the window is hidden.
        if session.is_filling() {
            session.fill_world()?;
        }
        // The same goes for sounds, or the last ones would go on forever.
        let seconds = elapsed.unwrap_or(HIDDEN_FRAME).as_secs_f32();
        session.update_sounds(seconds);
        if session.draw(elapsed.unwrap_or_default().as_secs_f32())? {
            self.rendered += u64::from(self.counts);
            if let Some(elapsed) = elapsed {
                let ms = elapsed.as_secs_f64() * 1000.0;
                session.stats.push_frame(ms);
                if args.frames.is_some() && self.counts {
                    self.frames.push(ms);
                }
            }
        } else {
            self.skipped += 1;
            self.last_frame = None;
            std::thread::sleep(HIDDEN_FRAME);
        }
        Ok(())
    }
}

impl window::Host for Running<'_> {
    fn events(&mut self) -> (&mut Window, &mut Input) {
        (&mut self.session.window, &mut self.session.input)
    }

    fn frame(&mut self) {
        if self.failed.is_some() || self.is_done() {
            return;
        }
        let _pool = AutoreleasePool::new();
        self.failed = self.make_frame().err();
        self.session.input.end_frame();
    }
}

/// Puts the steps of a finished frame on the timeline, within the span of the whole frame, which
/// took `ms` on the GPU and ended about now.
fn record_steps(done: &Submission, ms: f64) {
    let end = Instant::now();
    let start = end - Duration::from_secs_f64(ms.max(0.0) / 1000.0);
    for step in done.steps() {
        let begins = start + Duration::from_secs_f64(step.start_ms.max(0.0) / 1000.0);
        trace::record(trace::Span {
            lane: Lane::GpuSteps,
            name: step.name,
            level: None,
            start: begins,
            end: begins + Duration::from_secs_f64(step.ms.max(0.0) / 1000.0),
        });
    }
}

/// Adds the GPU times of a frame's steps to `known`. What ran several times counts as one step.
fn add_steps<'a>(
    known: &mut Vec<(String, FrameStats)>,
    steps: impl Iterator<Item = (&'a str, f64)>,
) {
    let mut frame: Vec<(&str, f64)> = Vec::new();
    for (name, ms) in steps {
        match frame.iter_mut().find(|(other, _)| *other == name) {
            Some((_, sum)) => *sum += ms,
            None => frame.push((name, ms)),
        }
    }
    for (name, ms) in frame {
        let place = known.iter().position(|(other, _)| other == name);
        let i = place.unwrap_or_else(|| {
            known.push((name.into(), FrameStats::default()));
            known.len() - 1
        });
        known[i].1.push(ms);
    }
}

/// The player's body according to the settings.
fn body(config: &Config, terrain: &Terrain) -> Body {
    Body::new(
        config.player_height,
        config.player_pace,
        config.player_jump,
        config.player_gravity,
        terrain.settings().scale,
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
    let [x, y, z] = camera
        .position
        .map(|p| p * f64::from(terrain.settings().scale.meters()));
    format!("{biome}   x {x:.0}  z {z:.0}  Höhe {y:.0} m")
}

/// A new file on the desktop.
fn screenshot_path() -> Result<PathBuf, String> {
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    let seconds = time.map_or(0, |t| t.as_secs());
    Ok(saves::home()?.join(format!("Desktop/brickstorm-{seconds}.png")))
}
