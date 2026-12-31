//! Checks the GPU tracer against the CPU, and the fast lighting against brute force.

use brick_core::{Config, Mood, Pod, Vec3, math::vec3};
use brick_gen::{Builder, Focus, Terrain, WorldSettings};
use brick_gpu::{Device, Math, Queue, Texture};
use brick_particles::{AIR_BOXES, AIR_COUNT, Air, Drift, Effect};
use brick_render::{Camera, Holes, Lighting, Renderer, RingView, Rings, compile_embedded};
use brick_sys::AutoreleasePool;
use brick_world::{BRICK_SIZE, Cell, Hit, RING_CELLS, RING_LEVELS, RingUpdate, World, trace};
use brick_world::{Scale, WATER_SIDE, WaterTexel, cell_index, materials, measure_empty_space};
use std::{collections::HashMap, sync::Arc};

const RAYS: usize = 20_000;

#[repr(C)]
#[derive(Clone, Copy)]
struct Ray {
    origin: [f32; 3],
    direction: [f32; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct ProbeHit {
    t: f32,
    material: u32,
    face: u32,
    level: u32,
    voxel: [i32; 3],
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Probe {
    rings: [RingView; RING_LEVELS],
    coarsen: [f32; 4],
}

unsafe impl Pod for Ray {}
unsafe impl Pod for ProbeHit {}
unsafe impl Pod for Probe {}

/// Xorshift, returning values in 0..1.
fn random(state: &mut u32) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 17;
    *state ^= *state << 5;
    (*state >> 8) as f32 / (1 << 24) as f32
}

#[test]
fn gpu_and_cpu_tracers_agree() {
    let _pool = AutoreleasePool::new();
    let device = Device::system_default().expect("no Metal device");
    let focus = [40, 120, -60];
    let (mut world, mut rings) = (World::default(), Rings::new(&device));
    let mut builder = Builder::new(Arc::new(Terrain::with_seed(1)), 8);
    let viewer = Focus {
        position: focus,
        velocity: [0; 3],
        at_once: false,
        rings: RING_LEVELS,
    };
    while let Some(update) = builder.advance(viewer) {
        world.apply(&update);
        rings.apply(update);
        builder.release(rings.retire_all());
    }

    let mut seed = 0x1234_5678;
    let mut point = |size: f32, height: f32| {
        let mut next = || random(&mut seed) * 2.0 - 1.0;
        vec3(next() * size, next() * size * height, next() * size)
    };
    // Some rays start far from the center, in coarse rings.
    let rays: Vec<Ray> = (0..RAYS)
        .map(|i| Ray {
            origin: point([100.0, 900.0, 20_000.0][i % 3], 0.4).to_array(),
            direction: point(1.0, 1.0).normalized().to_array(),
        })
        .collect();
    let library = compile_embedded(&device, Math::Safe).unwrap();
    let pipeline = library.pipeline("probe").unwrap();
    let ray_buffer = device.new_buffer(&rays);

    for coarsen in [0.0, 50.0] {
        let hits = device.new_zeroed_buffer(RAYS * size_of::<ProbeHit>());
        let buffers = [&rings.cells, &rings.bricks, &ray_buffer, &hits];
        let constants = Probe {
            rings: rings.views(focus, RING_LEVELS),
            coarsen: [coarsen; 4],
        };
        let mut commands = device.new_queue().new_commands();
        commands.dispatch(&pipeline, (RAYS, 1), &buffers, &[], &constants);
        commands.commit().wait().unwrap();

        let (mut hit_count, mut different) = (0, 0);
        for (ray, gpu) in rays.iter().zip(hits.read::<ProbeHit>()) {
            let [origin, direction] = [ray.origin, ray.direction].map(|[x, y, z]| Vec3 { x, y, z });
            let gpu = (gpu.material != 0).then_some(Hit {
                t: gpu.t,
                level: gpu.level,
                voxel: gpu.voxel,
                material: gpu.material as u16,
                face: gpu.face,
            });
            let cpu = trace(&world, focus, origin, direction, coarsen);
            hit_count += usize::from(cpu.is_some());
            let same = match (cpu, gpu) {
                (Some(cpu), Some(gpu)) => {
                    let close = (cpu.t - gpu.t).abs() <= 1e-3 * cpu.t.max(1.0);
                    close && Hit { t: 0.0, ..cpu } == Hit { t: 0.0, ..gpu }
                }
                _ => cpu == gpu,
            };
            different += usize::from(!same);
        }
        println!("coarsen {coarsen}: {hit_count} hits, {different} differ");
        assert!(hit_count > RAYS / 4, "{hit_count} hits test little");
        // The two skip empty space in different steps. Where a ray grazes an edge, rounding may
        // then decide differently.
        assert!(different <= RAYS / 2000, "{different} rays differ");
    }
}

/// The rasterizer must find the same surfaces as rays, without gaps between rectangles.
#[test]
fn rectangles_show_what_rays_hit() {
    let _pool = AutoreleasePool::new();
    let scene = bare_forest();
    // A color for each side of voxels.
    let config = Config {
        debug_view: 3.0,
        haze: 0.0,
        fog: 0.0,
        ..native()
    };
    let image = scene.render(&config, Lighting::Simple, std::iter::once(scene.camera));

    let (width, height) = scene.output.size();
    let mut sides: [Vec<[u8; 4]>; 6] = Default::default();
    for (color, hit) in image.iter().zip(scene.hits()) {
        if let Some(hit) = hit {
            sides[hit.face as usize].push(*color);
        }
    }
    let seen: usize = sides.iter().map(Vec::len).sum();
    let mut wrong = 0;
    for colors in sides.iter_mut().filter(|colors| !colors.is_empty()) {
        // Most of them are right, and all of those look the same.
        colors.sort_unstable();
        let usual = colors[colors.len() / 2];
        let differs = |c: &&[u8; 4]| (0..3).any(|i| c[i].abs_diff(usual[i]) > 12);
        wrong += colors.iter().filter(differs).count();
    }
    let share = wrong as f64 / seen as f64 * 100.0;
    println!("{seen} pixels, {share:.2} % show something else");
    assert!(seen > width * height / 2, "{seen} pixels test little");
    assert!(share < 0.5, "{share} % of pixels show something else");
}

/// Where one level of detail takes over from the next, both draw the same water. The finer one has to
/// be in front everywhere, or pieces of both show in turns.
#[test]
fn levels_meet_in_one_line() {
    let _pool = AutoreleasePool::new();
    let camera = Camera {
        position: [1600.3, 500.3, 2240.3],
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.7,
        fov: 1.2,
    };
    let scene = scene_at(Arc::new(Terrain::with_seed(1)), camera);
    // A color for each level.
    let config = Config {
        debug_view: 2.0,
        haze: 0.0,
        fog: 0.0,
        water_off: 1.0,
        ..native()
    };
    let image = scene.render(&config, Lighting::Simple, std::iter::once(scene.camera));
    let (width, height) = scene.output.size();
    let differs = |a: [u8; 4], b: [u8; 4]| (0..3).any(|i| a[i].abs_diff(b[i]) > 60);
    // There is only open water to the right.
    let columns = width * 3 / 4..width;
    let changes = columns
        .clone()
        .flat_map(|x| (1..height).map(move |y| x + y * width))
        .filter(|&i| differs(image[i], image[i - width]))
        .count() as f64
        / columns.len() as f64;
    println!("{changes:.2} changes in each column");
    assert!(
        (1.0..5.0).contains(&changes),
        "{changes} changes in each column"
    );
}

/// A world with a camera in it, and an image to render to.
struct Scene {
    device: Device,
    queue: Queue,
    rings: Vec<RingUpdate>,
    camera: Camera,
    output: Texture,
}

impl Scene {
    fn new(rings: Vec<RingUpdate>, camera: Camera) -> Self {
        let device = Device::system_default().expect("no Metal device");
        Self {
            rings,
            queue: device.new_queue(),
            camera,
            output: device.new_readable_texture(640, 360),
            device,
        }
    }

    /// A renderer that has all of the world.
    fn renderer(&self) -> Renderer {
        let mut renderer = Renderer::new(&self.device).unwrap();
        for ring in &self.rings {
            renderer.apply_now(ring.clone());
        }
        renderer
    }

    /// Renders one frame and waits for it.
    fn frame(&self, renderer: &mut Renderer, config: &Config, lighting: Lighting, camera: &Camera) {
        let mut commands = self.queue.new_commands();
        let look = (config, &Mood::default());
        renderer.draw(&mut commands, look, lighting, camera, &self.output);
        commands.commit().wait().unwrap();
    }

    /// Renders one frame per camera and returns the last image.
    fn render(
        &self,
        config: &Config,
        lighting: Lighting,
        cameras: impl Iterator<Item = Camera>,
    ) -> Vec<[u8; 4]> {
        let mut renderer = self.renderer();
        for camera in cameras {
            let _pool = AutoreleasePool::new();
            self.frame(&mut renderer, config, lighting, &camera);
        }
        self.output.read()
    }

    /// What rays hit in each pixel, up to where the renderer shows coarser voxels.
    fn hits(&self) -> impl Iterator<Item = Option<Hit>> {
        let mut world = World::default();
        for ring in &self.rings {
            world.apply(ring);
        }
        let camera = self.camera;
        let (width, height) = self.output.size();
        let base = camera.voxel();
        let origin: [f32; 3] =
            std::array::from_fn(|a| (camera.position[a] - f64::from(base[a])) as f32);
        let origin = vec3(origin[0], origin[1], origin[2]);
        let (forward, right) = (camera.forward(), camera.right());
        let half = (camera.fov * 0.5).tan();
        let up = right.cross(forward) * half;
        let right = right * (half * width as f32 / height as f32);
        (0..width * height).map(move |i| {
            let spot = |i: usize, size: usize| (i as f32 + 0.5) / size as f32 * 2.0 - 1.0;
            let aside = spot(i % width, width);
            let above = -spot(i / width, height);
            let direction = (forward + right * aside + up * above).normalized();
            trace(&world, base, origin, direction, 0.0).filter(|hit| hit.t < 300.0)
        })
    }

    fn render_resting(&self, lighting: Lighting, frames: usize) -> Vec<[u8; 4]> {
        let cameras = std::iter::repeat_n(self.camera, frames);
        self.render(&native(), lighting, cameras)
    }
}

/// Settings that trace every pixel of the output, without upscaling.
fn native() -> Config {
    Config {
        render_scale: 1.0,
        antialiasing: 0.0,
        bloom: 0.0,
        ..Config::default()
    }
}

/// Mean absolute difference per channel, out of 255.
fn difference(a: &[[u8; 4]], b: &[[u8; 4]]) -> f64 {
    let pairs = a.as_flattened().iter().zip(b.as_flattened());
    pairs.map(|(a, b)| a.abs_diff(*b) as f64).sum::<f64>() / (a.len() * 3) as f64
}

fn meadow() -> Scene {
    outdoors(20.0, -2.0, -0.25)
}

/// A world of forest only, and a good spot in it. In a world with all biomes, every change to them
/// would move the forest that tests look at, and with it numbers that are about the renderer. Those
/// can be twice as high in one forest as in another, so the limits belong to these seeds.
fn forest(seed: u32, plants: f32) -> (Arc<Terrain>, [i32; 2]) {
    let (mut biomes, trees) = brick_gen::included();
    biomes.retain(|biome| biome.name == "Wald");
    let mut settings = WorldSettings {
        seed,
        plants,
        ..WorldSettings::default()
    };
    // The land of these forests has cliffs, whatever new worlds have.
    settings.shape.cliffs = 1.0;
    let terrain = Terrain::new(settings, biomes, &trees);
    let spot = terrain.find_spot([0, 0], None).unwrap();
    (Arc::new(terrain), spot)
}

/// A forest, seen from some height above the ground. Angles are in radians.
fn outdoors(above: f64, yaw: f32, pitch: f32) -> Scene {
    outdoors_in(4, above, yaw, pitch)
}

/// The same in the forest of another seed.
fn outdoors_in(seed: u32, above: f64, yaw: f32, pitch: f32) -> Scene {
    let (terrain, [x, z]) = forest(seed, 1.0);
    let height = f64::from(terrain.height(x, z)) + above;
    let position = [f64::from(x), height, f64::from(z)];
    let camera = Camera {
        position,
        yaw,
        pitch,
        fov: 1.2,
    };
    scene_at(terrain, camera)
}

/// A forest without plants, from above.
fn bare_forest() -> Scene {
    let (terrain, [x, z]) = forest(2, 0.0);
    let camera = Camera {
        position: [x, terrain.height(x, z) + 25, z].map(|p| f64::from(p) + 0.3),
        yaw: 0.6,
        pitch: -0.5,
        fov: 1.0,
    };
    scene_at(terrain, camera)
}

/// A lake in a cherry grove, with the camera 15 voxels above its surface.
fn lake(pitch: f32) -> Scene {
    let camera = Camera {
        position: [-5280.0, 15.0, 4160.0],
        yaw: std::f32::consts::FRAC_PI_2,
        pitch,
        fov: 1.2,
    };
    scene_at(Arc::new(Terrain::with_seed(1)), camera)
}

fn scene_at(terrain: Arc<Terrain>, camera: Camera) -> Scene {
    let focus = Focus {
        position: camera.voxel(),
        velocity: [0; 3],
        at_once: false,
        rings: RING_LEVELS,
    };
    let mut builder = Builder::new(terrain, 8);
    // Only the last version of each ring matters.
    let mut rings: Vec<Option<RingUpdate>> = vec![None; RING_LEVELS];
    while let Some(mut update) = builder.advance(focus) {
        let level = update.level;
        if let Some(old) = rings[level].take() {
            update.bricks.splice(0..0, old.bricks);
        }
        rings[level] = Some(update);
    }
    Scene::new(rings.into_iter().flatten().collect(), camera)
}

#[test]
fn outdoor_light_matches_brute_force() {
    let _pool = AutoreleasePool::new();
    let scene = meadow();
    let truth = scene.render_resting(Lighting::Reference, 400);
    let error = difference(&scene.render_resting(Lighting::Path, 60), &truth);
    let average = truth
        .as_flattened()
        .iter()
        .map(|c| f64::from(*c))
        .sum::<f64>()
        / truth.as_flattened().len() as f64;
    println!("outdoors: {error:.2}, average brightness {average:.0}");
    // All black or all sky would be easy to match.
    assert!((60.0..180.0).contains(&average));
    assert!(error < 7.5, "the light is off by {error}");
}

/// A wrong sign in the motion or the shift of a frame would blur the image.
#[test]
fn upscaling_beats_stretching() {
    let _pool = AutoreleasePool::new();
    let scene = meadow();
    let small = |antialiasing| Config {
        render_scale: 0.6,
        bloom: 0.0,
        antialiasing,
        ..Config::default()
    };
    for speed in [0.0, 0.4] {
        let path = || {
            (0..60).rev().map(|i| {
                let mut camera = scene.camera;
                camera.move_by(vec3(i as f32 * speed, 0.0, i as f32 * -speed));
                camera.turn(i as f32 * speed * 0.004, 0.0);
                camera
            })
        };
        let truth = scene.render(&native(), Lighting::Path, path());
        let [stretched, own] = [0.0, 2.0].map(|antialiasing| {
            difference(
                &scene.render(&small(antialiasing), Lighting::Path, path()),
                &truth,
            )
        });
        println!("speed {speed}: stretched {stretched:.2}, own {own:.2}");
        // In motion, calm edges matter more than sharp ones. See `images_do_not_flicker`.
        let goal = if speed == 0.0 {
            stretched * 0.9
        } else {
            stretched * 1.22
        };
        assert!(own < goal, "{own} vs {goal}");
    }
}

/// A closed room lit by one glowing brick: hard to render, as few paths find the light.
fn dark_room() -> Scene {
    const N: usize = RING_CELLS;
    let mut cells = vec![Cell::EMPTY; N.pow(3)];
    for (x, y, z) in (0..8).flat_map(|x| (0..6).flat_map(move |y| (0..8).map(move |z| (x, y, z)))) {
        let wall = [x, z].iter().any(|c| [0, 7].contains(c)) || [0, 5].contains(&y);
        let material = match (x, y, z) {
            (5, 4, 2) => materials::CRYSTAL,
            (3, 1, 2) => materials::WOOD,
            _ if wall => materials::STONE,
            _ => materials::AIR,
        };
        cells[cell_index([x + N / 2, y + N / 2, z + N / 2])] = Cell::uniform(material);
    }
    measure_empty_space(&mut cells);
    let ring = RingUpdate {
        level: 0,
        origin: [-((N * BRICK_SIZE / 2) as i32); 3],
        filled: [[0; 3], [N as i32; 3]],
        cells: cells.into(),
        water: vec![WaterTexel::default(); WATER_SIDE * WATER_SIDE],
        bricks: Vec::new(),
        bricks_in_layers: vec![0; N],
        freed: Vec::new(),
    };
    let camera = Camera {
        position: [32.0, 26.0, 52.0],
        yaw: 0.0,
        pitch: -0.1,
        fov: 1.2,
    };
    Scene::new(vec![ring], camera)
}

#[test]
fn caves_are_smooth_in_motion() {
    let _pool = AutoreleasePool::new();
    let scene = dark_room();
    let path = (0..60).rev().map(|i| {
        let back = i as f32;
        let mut camera = scene.camera;
        camera.move_by(vec3(back * 0.2, back * 0.1, back * -0.3));
        camera.turn(back * 0.012, 0.0);
        camera
    });
    let truth = scene.render_resting(Lighting::Reference, 4000);
    let brute_force = difference(&scene.render_resting(Lighting::Reference, 60), &truth);
    let moving = difference(&scene.render(&native(), Lighting::Path, path), &truth);
    println!("moving {moving:.2}, brute force with as many frames at rest {brute_force:.2}");
    assert!(moving < 9.0, "the light is off by {moving}");
    assert!(moving < brute_force, "the cache does not help");
}

/// Share of pixels that visibly change between images that should be the same, in percent. The
/// camera steps back and forth by `sway`, and every image is compared with the last one from the
/// same place.
fn flicker(scene: &Scene, config: &Config, sway: Vec3, hours: f32) -> f64 {
    const FRAMES: usize = 24;
    let mut renderer = scene.renderer();
    let mut images = Vec::new();
    for frame in 0..120 + FRAMES {
        let _pool = AutoreleasePool::new();
        // Time passes by this many hours in each frame.
        let config = &Config {
            time: config.time + hours * frame as f32,
            ..config.clone()
        };
        let mut camera = scene.camera;
        camera.move_by(sway * (frame % 2) as f32);
        scene.frame(
            &mut renderer,
            config,
            Lighting::from_config(config),
            &camera,
        );
        if frame >= 120 {
            images.push(scene.output.read());
        }
    }
    let pairs = images.iter().zip(&images[2..]);
    let changed = pairs.map(|(a, b)| clearly_different(a, b, 6));
    changed.sum::<f64>() / (FRAMES - 2) as f64
}

#[test]
fn images_do_not_flicker() {
    let _pool = AutoreleasePool::new();
    let near = meadow();
    let far = outdoors(500.0, 0.3, -0.2);
    let lake = lake(-0.2);
    for (name, scene, time) in [
        ("near by day", &near, 9.2),
        ("near at night", &near, 23.0),
        ("lake by day", &lake, 9.2),
        ("far by day", &far, 9.2),
        ("far at night", &far, 23.0),
    ] {
        let config = Config {
            time,
            ..Config::default()
        };
        let resting = flicker(scene, &config, Vec3::default(), 0.0);
        let moving = flicker(scene, &config, vec3(0.2, 0.0, -0.15), 0.0);
        println!("{name}: resting {resting:.2} %, moving {moving:.2} %");
        assert!(resting < 0.2, "{resting} % of pixels flicker at rest");
        // Forests with thick patches of flowers take up to 4.0 %.
        assert!(moving < 4.5, "{moving} % of pixels flicker in motion");
    }
}

/// While the camera rests and the sun moves with the time of day, light must not boil.
#[test]
fn light_holds_still_while_time_passes() {
    let _pool = AutoreleasePool::new();
    let near = meadow();
    let far = outdoors(500.0, 0.3, -0.2);
    let lake = lake(-0.2);
    // Days of 10 minutes and of 2, at 60 frames per second.
    for (name, scene) in [("near", &near), ("far", &far), ("lake", &lake)] {
        for speed in [0.04, 0.2] {
            let config = Config {
                time: 9.2,
                ..Config::default()
            };
            let passing = flicker(scene, &config, Vec3::default(), speed / 60.0);
            println!("{name}, {speed} hours per second: {passing:.2} %");
            assert!(
                passing < 0.6,
                "{passing} % of pixels flicker as time passes"
            );
        }
    }
}

/// Switches to another view while the camera rests. Every pixel must follow.
#[test]
fn changed_settings_show_everywhere() {
    let _pool = AutoreleasePool::new();
    let meadow = meadow();
    // Most of what lights this one from noon is out of view.
    let hollow = outdoors_in(1, 20.0, -2.0, -0.25);
    let show = |scene: &Scene, changes: &[(usize, f32, f32)]| {
        let mut renderer = scene.renderer();
        for (frames, debug_view, time) in changes {
            let config = Config {
                debug_view: *debug_view,
                time: *time,
                ..Config::default()
            };
            for _ in 0..*frames {
                let _pool = AutoreleasePool::new();
                scene.frame(&mut renderer, &config, Lighting::Path, &scene.camera);
            }
        }
        scene.output.read()
    };
    // Through the light view to levels of detail, and from noon to evening.
    for (name, scene, before, after) in [
        ("view", &meadow, (100, 1.0, 9.2), (60, 2.0, 9.2)),
        ("time", &meadow, (100, 0.0, 12.0), (200, 0.0, 17.5)),
        ("time, seed 1", &hollow, (100, 0.0, 12.0), (200, 0.0, 17.5)),
    ] {
        let switched = show(scene, &[before, after]);
        let direct = show(scene, &[(160, after.1, after.2)]);
        let share = clearly_different(&switched, &direct, 24);
        println!("{name}: {share:.2} % of pixels are stuck");
        // Forests take up to 0.66 % for the time.
        assert!(share < 0.7, "{share} % of pixels did not follow the {name}");
    }
    // The same evening, dragged there on the slider of the menu, a step per frame.
    let mut drag = vec![(100, 0.0, 12.0)];
    drag.extend((1..110).map(|step| (1, 0.0, 12.0 + 0.05 * step as f32)));
    drag.push((200, 0.0, 17.5));
    let share = clearly_different(
        &show(&hollow, &drag),
        &show(&hollow, &[(160, 0.0, 17.5)]),
        24,
    );
    println!("time in steps: {share:.2} % of pixels are stuck");
    assert!(share < 0.7, "{share} % of pixels did not follow the steps");
}

/// Trees that pass in front of the sky must not leave anything behind there.
#[test]
fn moving_past_trees_leaves_no_trails() {
    let _pool = AutoreleasePool::new();
    let scene = outdoors(20.0, -2.0, 0.15);
    let path = |frames: usize| {
        (0..frames).rev().map(|i| {
            let back = i as f32;
            let mut camera = scene.camera;
            camera.move_by(vec3(back * 0.8, 0.0, back * -0.5));
            camera.turn(back * 0.012, 0.0);
            camera
        })
    };
    let config = Config {
        bloom: 0.0,
        // Their edges look different at another resolution, which is not what this is about.
        clouds: 0.0,
        ..Config::default()
    };
    let moved = scene.render(&config, Lighting::Path, path(40));
    let exact = Config {
        clouds: 0.0,
        ..native()
    };
    let truth = scene.render(&exact, Lighting::Path, path(40));
    // Only look at pixels deep inside the sky, which is smooth and blue.
    let width = scene.output.size().0;
    let is_sky = |i: usize| {
        let [r, g, b, _] = truth[i];
        let next = truth[(i + 1).min(truth.len() - 1)];
        b > g && g > r && (0..3).all(|c| truth[i][c].abs_diff(next[c]) < 4)
    };
    let (mut sky, mut sum, mut visible) = (0, 0, 0);
    for i in width * 3..truth.len() - width * 3 {
        let around = [0, 1, 2, 3]
            .into_iter()
            .flat_map(|d| [i - d, i + d, i - d * width, i + d * width]);
        if around.into_iter().all(is_sky) {
            let error = (0..3)
                .map(|c| moved[i][c].abs_diff(truth[i][c]))
                .max()
                .unwrap_or(0);
            sky += 1;
            sum += usize::from(error);
            visible += usize::from(error > 5);
        }
    }
    assert!(sky > 10_000, "there is hardly any sky to look at: {sky}");
    let share = visible as f64 / sky as f64 * 100.0;
    println!(
        "trails: {:.2} on average, {share:.2} % of the sky visibly",
        sum as f64 / sky as f64
    );
    assert!(share < 0.3, "{share} % of the sky shows trails");
}

/// Water stands still until the wind blows, and then moves with it.
#[test]
fn wind_moves_water() {
    let _pool = AutoreleasePool::new();
    let scene = lake(-0.5);
    // Mean difference between images that are half a second apart.
    let movement = |wind: f32| {
        let config = Config { wind, ..native() };
        let mut renderer = scene.renderer();
        let images = [60, 30].map(|frames| {
            for _ in 0..frames {
                let _pool = AutoreleasePool::new();
                renderer.blow(1.0 / 60.0, &config);
                scene.frame(&mut renderer, &config, Lighting::Path, &scene.camera);
            }
            scene.output.read()
        });
        difference(&images[0], &images[1])
    };
    let [calm, breeze, storm] = [0.0, 3.0, 20.0].map(movement);
    println!("water moves by {calm:.2}, {breeze:.2} and {storm:.2}");
    // Light that still settles makes a small difference, too.
    assert!(calm < 2.0, "water moves by {calm} without wind");
    assert!(breeze > calm * 3.0, "a breeze moves it only by {breeze}");
    assert!(storm > breeze, "a storm moves it less than a breeze");
}

/// Share of pixels that clearly differ, in percent.
fn clearly_different(a: &[[u8; 4]], b: &[[u8; 4]], by: u8) -> f64 {
    let change = |a: &[u8; 4], b: &[u8; 4]| (0..3).map(|i| a[i].abs_diff(b[i])).max();
    let pairs = a.iter().zip(b);
    let count = pairs.filter(|(a, b)| change(a, b) > Some(by)).count();
    count as f64 / a.len() as f64 * 100.0
}

/// Shadows are made of whole sides of voxels, like colors: no side is lit in one part and dark in
/// another, also where the edges of shadows are soft.
#[test]
fn shadows_follow_the_voxels() {
    let (share, soft) = uneven_sides(Lighting::Simple);
    assert!(soft > 50, "only {soft} sides are at the edge of a shadow");
    assert!(share < 1.0, "{share} % of pixels differ from their voxel");
}

/// Light from other surfaces, and with it dark corners, is made of whole sides of voxels, too. Sides
/// whose middle is hidden are the exception.
#[test]
fn bounced_light_follows_the_voxels() {
    let (share, _) = uneven_sides(Lighting::Path);
    assert!(share < 2.0, "{share} % of pixels differ from their voxel");
}

/// The share of pixels, in percent, whose light differs from that of most of their side of a voxel,
/// and how many sides are half lit.
fn uneven_sides(lighting: Lighting) -> (f64, usize) {
    let _pool = AutoreleasePool::new();
    let scene = bare_forest();
    // Only light, without anything that changes with the distance or from pixel to pixel.
    let config = Config {
        debug_view: 1.0,
        clouds: 0.0,
        haze: 0.0,
        fog: 0.0,
        ..native()
    };
    let cameras = std::iter::repeat_n(scene.camera, 200);
    let image = scene.render(&config, lighting, cameras);
    let mut sides: HashMap<_, Vec<u8>> = HashMap::new();
    for (color, hit) in image.iter().zip(scene.hits()) {
        if let Some(hit) = hit {
            let side = (hit.level, hit.voxel, hit.face);
            sides.entry(side).or_default().push(color[1]);
        }
    }
    let (mut seen, mut uneven, mut soft) = (0, 0, 0);
    let brightest = image.iter().map(|c| c[1]).max().unwrap_or(0);
    let darkest = image.iter().map(|c| c[1]).min().unwrap_or(0);
    for side in sides.values_mut().filter(|side| side.len() >= 4) {
        side.sort_unstable();
        let usual = side[side.len() / 2];
        seen += side.len();
        // Rays and rectangles may disagree about pixels on the very edge.
        uneven += side.iter().filter(|c| c.abs_diff(usual) > 3).count();
        soft += usize::from(usual > darkest + 60 && usual < brightest - 30);
    }
    let share = uneven as f64 / seen as f64 * 100.0;
    println!("{seen} pixels, {share:.2} % differ from their voxel, {soft} sides are half lit");
    assert!(seen > 50_000, "{seen} pixels test little");
    (share, soft)
}

/// Flying sideways, by less than a pixel per frame, must not drag shadows along.
#[test]
fn shadows_stay_on_the_ground() {
    let _pool = AutoreleasePool::new();
    let scene = outdoors(470.0, 0.6, -0.6);
    let config = Config {
        clouds: 0.0,
        ..native()
    };
    let path = |frames: usize| {
        (0..frames).rev().map(|i| {
            let mut camera = scene.camera;
            camera.move_by(camera.right() * (i as f32 * -0.5));
            camera
        })
    };
    let moved = scene.render(&config, Lighting::Simple, path(160));
    let fresh = scene.render(&config, Lighting::Simple, path(1).cycle().take(60));
    let share = clearly_different(&moved, &fresh, 24);
    println!("{share:.2} % of pixels are lit in another way after moving");
    assert!(share < 1.0, "{share} % of pixels are lit in another way");
}

/// Shadows only move with the sun, also where the wind moves plants.
#[test]
fn shadows_do_not_crawl() {
    let _pool = AutoreleasePool::new();
    let scene = meadow();
    // Shows light without colors, so that swaying plants look like the ground behind them.
    let config = Config {
        debug_view: 1.0,
        clouds: 0.0,
        wind: 5.0,
        ..native()
    };
    let mut renderer = scene.renderer();
    let mut images = Vec::new();
    for frame in 0..220 {
        let _pool = AutoreleasePool::new();
        renderer.blow(1.0 / 120.0, &config);
        scene.frame(&mut renderer, &config, Lighting::Path, &scene.camera);
        if frame >= 200 {
            images.push(scene.output.read());
        }
    }
    let shares = images
        .windows(2)
        .map(|w| clearly_different(&w[0], &w[1], 8));
    let share = shares.sum::<f64>() / (images.len() - 1) as f64;
    println!("{share:.3} % of pixels are lit in another way in every frame");
    assert!(share < 0.2, "{share} % of pixels crawl");
}

/// While the sun sets, shadows have wide and soft edges. They must look the same as if the sun had
/// always been there, without dots.
#[test]
fn evening_shadows_are_smooth() {
    let _pool = AutoreleasePool::new();
    let scene = outdoors(20.0, -2.0, -0.4);
    let at = |time: f32| Config {
        time,
        debug_view: 1.0,
        clouds: 0.0,
        ..native()
    };
    let show = |frames: usize, speed: f32| {
        let mut renderer = scene.renderer();
        for left in (0..frames).rev() {
            let _pool = AutoreleasePool::new();
            let config = at(17.5 - left as f32 * speed);
            scene.frame(&mut renderer, &config, Lighting::Simple, &scene.camera);
        }
        scene.output.read()
    };
    let still = show(300, 0.0);
    // Pixels that differ from both neighbors in the same way, in percent.
    let dots = |image: &[[u8; 4]]| {
        let width = scene.output.size().0;
        let light = |i: usize| i32::from(image[i][1]);
        let is_dot = |i: &usize| {
            let (before, after) = (light(i - 1) - light(*i), light(i + 1) - light(*i));
            before.abs().min(after.abs()) > 10 && before.signum() == after.signum()
        };
        (width..image.len() - width).filter(is_dot).count() as f64 / image.len() as f64 * 100.0
    };
    // Hours per second, at 120 frames per second. The game starts with 0.1.
    for speed in [0.02, 0.1, 0.3] {
        let moving = show(300, speed / 120.0);
        let share = clearly_different(&still, &moving, 24);
        let (rests, moves) = (dots(&still), dots(&moving));
        println!(
            "{speed} hours per second: {share:.2} % of pixels lag behind, dots: {rests:.2} % still, {moves:.2} % moving"
        );
        assert!(share < 1.5, "{share} % of pixels lag behind");
        assert!(
            moves < rests + 0.15,
            "{moves} % of pixels are dots, not {rests} %"
        );
    }
}

/// A forest seen at the finest level of detail as far as in a large window. That takes a narrow view,
/// as the image of a test is small.
fn narrow_forest() -> (Arc<Terrain>, Camera) {
    let (terrain, [x, z]) = forest(4, 1.0);
    let camera = Camera {
        position: [x, terrain.height(x, z) + 160, z].map(f64::from),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.2,
        fov: 0.5,
    };
    (terrain, camera)
}

/// Pixels in a million.
fn ppm(count: u32, holes: &Holes) -> f64 {
    f64::from(count) / f64::from(holes.looked.max(1)) * 1e6
}

/// A camera that flies faster than rings follow gets close to their edge. The next level then has to
/// stand in for what they do not reach.
#[test]
fn a_ring_left_behind_leaves_no_hole() {
    let _pool = AutoreleasePool::new();
    let (terrain, camera) = narrow_forest();
    let mut scene = scene_at(terrain, camera);
    let mut renderer = Renderer::new(&scene.device).unwrap();
    for ring in scene.rings.drain(..) {
        renderer.apply_now(ring);
    }
    renderer.count_holes(Some(1));
    let mut coarser = Vec::new();
    for cells in [0.0, 24.0, 40.0, 60.0] {
        let mut camera = camera;
        camera.move_by(vec3(cells * BRICK_SIZE as f32, 0.0, 0.0));
        for _ in 0..6 {
            scene.frame(&mut renderer, &native(), Lighting::Simple, &camera);
        }
        let holes = renderer.holes().expect("holes are counted");
        println!("{cells} cells ahead: {holes:?}");
        // Single leaves are at other places in every level. That alone takes up to 87, depending on
        // the forest. One column of cells without rectangles takes 150 from where the camera starts.
        assert!(ppm(holes.missing, &holes) < 120.0, "{holes:?}");
        assert!(ppm(holes.cracks, &holes) < 50.0, "{holes:?}");
        coarser.push(holes.coarser);
    }
    // Otherwise, nothing was left out, and this test shows nothing.
    assert!(coarser[0] == 0 && coarser[3] > 1000, "{coarser:?}");
}

/// Level ground of a single material up to the middle of a ring.
fn slab(level: usize, material: u16) -> RingUpdate {
    const N: usize = RING_CELLS;
    let ground = |i: usize| {
        let is_ground = i / N % N < N / 2;
        Cell::uniform(if is_ground { material } else { materials::AIR })
    };
    let mut cells: Vec<Cell> = (0..N.pow(3)).map(ground).collect();
    measure_empty_space(&mut cells);
    RingUpdate {
        level,
        origin: [-(((N * BRICK_SIZE / 2) as i32) << level); 3],
        filled: [[0; 3], [N as i32; 3]],
        cells: cells.into(),
        water: vec![WaterTexel::default(); WATER_SIDE * WATER_SIDE],
        bricks: Vec::new(),
        bricks_in_layers: vec![0; N],
        freed: Vec::new(),
    }
}

/// Rings are filled as boxes. While one is not complete, nobody should see that.
#[test]
fn incomplete_rings_look_round() {
    const SIDE: usize = 1600;
    let _pool = AutoreleasePool::new();
    let mut fine = slab(0, materials::STONE);
    let (low, high) = (RING_CELLS as i32 / 2 - 20, RING_CELLS as i32 / 2 + 20);
    fine.filled = [[low, 0, low], [high, RING_CELLS as i32, high]];
    let camera = Camera {
        position: [0.0, 250.0, 0.0],
        yaw: 0.0,
        pitch: -1.57,
        fov: 1.2,
    };
    let mut scene = Scene::new(vec![fine, slab(1, materials::WOOD)], camera);
    scene.output = scene.device.new_readable_texture(SIDE, SIDE);
    let mut renderer = scene.renderer();
    renderer.count_holes(Some(1));
    let config = Config {
        debug_view: 4.0,
        ..native()
    };
    for _ in 0..6 {
        scene.frame(&mut renderer, &config, Lighting::Simple, &camera);
    }
    let holes = renderer.holes().expect("holes are counted");
    assert_eq!((holes.missing, holes.cracks), (0, 0), "{holes:?}");

    let image = scene.output.read();
    // Stone is gray, and wood is not.
    let is_fine = |i: &usize| image[*i][0].abs_diff(image[*i][2]) < 20;
    let across = (0..SIDE).map(|x| x + SIDE / 2 * SIDE).filter(is_fine);
    let diagonal = (0..SIDE).map(|x| x * (SIDE + 1)).filter(is_fine);
    let (across, diagonal) = (across.count() as f64, diagonal.count() as f64 * 2f64.sqrt());
    println!("{across} pixels across, {diagonal:.0} along the diagonal");
    // As wide as the box, which is 320 of the 342 voxels in view.
    assert!((1400.0..1600.0).contains(&across), "{across}");
    // A square would have 1.41.
    let ratio = diagonal / across;
    assert!((0.9..1.1).contains(&ratio), "{ratio}");
}

/// Flies at 30 m/s for two seconds, with rings arriving like in the game: each takes a few frames to
/// build, and many more to copy. Counts frames instead of time, so that every run is the same.
#[test]
fn flying_fast_shows_no_holes() {
    const FRAMES: usize = 240;
    /// Frames it takes to build a ring.
    const BUILDING: usize = 6;
    let _pool = AutoreleasePool::new();
    let (terrain, mut camera) = narrow_forest();
    let speed = 30.0 / terrain.settings().scale.meters();
    let mut focus = Focus {
        position: camera.voxel(),
        velocity: [0; 3],
        at_once: true,
        rings: 5,
    };
    let device = Device::system_default().expect("no Metal device");
    let queue = device.new_queue();
    let output = device.new_readable_texture(640, 360);
    let mut renderer = Renderer::new(&device).unwrap();
    let mut builder = Builder::new(terrain, 8);
    while let Some(update) = builder.advance(focus) {
        builder.release(renderer.apply_now(update));
    }
    renderer.count_holes(Some(1));
    focus.at_once = false;
    focus.velocity = [speed as i32, 0, 0];

    let config = Config {
        view: 6.0,
        ..native()
    };
    let mut building: Option<(usize, Option<RingUpdate>)> = None;
    let (mut arrived, mut frames) = (0, 0);
    let mut sums = [0.0; 3];
    for frame in 0..FRAMES {
        let _pool = AutoreleasePool::new();
        focus.position = camera.voxel();
        if building.is_none() && renderer.wants_ring() {
            building = Some((frame + BUILDING, builder.advance(focus)));
        }
        if let Some((_, update)) = building.take_if(|(due, _)| *due <= frame && renderer.has_room())
            && let Some(update) = update
        {
            renderer.apply(update);
            arrived += 1;
        }
        let mut commands = queue.new_commands();
        let look = (&config, &Mood::default());
        builder.release(renderer.draw(&mut commands, look, Lighting::Simple, &camera, &output));
        commands.commit().wait().unwrap();
        if let Some(holes) = renderer.holes() {
            let shares = [holes.missing, holes.cracks, holes.coarser].map(|n| ppm(n, &holes));
            assert!(shares[0] < 300.0, "frame {frame}: {holes:?}");
            (0..3).for_each(|i| sums[i] += shares[i]);
            frames += 1;
        }
        camera.move_by(vec3(speed / 120.0, 0.0, 0.0));
    }
    let [missing, cracks, coarser] = sums.map(|sum| sum / f64::from(frames));
    println!(
        "{arrived} rings, ppm: missing {missing:.1}, cracks {cracks:.1}, coarser {coarser:.0}"
    );
    assert!(arrived > 6, "only {arrived} rings arrived");
    assert!(missing < 20.0, "{missing} ppm of the image miss land");
    assert!(cracks < 20.0, "{cracks} ppm of the image are cracks");
    assert!(coarser < 1000.0, "rings are late: {coarser} ppm too coarse");
}

/// Traveling somewhere else replaces rings that no frame has shown yet, and one that is only copied
/// in part. Every ring must still have its rectangles once, and nothing of the place before.
#[test]
fn loading_another_place_in_the_middle_leaves_nothing_behind() {
    let _pool = AutoreleasePool::new();
    let (terrain, camera) = narrow_forest();
    let device = Device::system_default().expect("no Metal device");
    let queue = device.new_queue();
    let output = device.new_readable_texture(640, 360);
    let here = Focus {
        position: camera.voxel(),
        velocity: [0; 3],
        at_once: true,
        rings: 5,
    };
    let [x, y, z] = here.position;
    let elsewhere = Focus {
        position: [x + 100_000, y, z],
        ..here
    };
    let draw = |renderer: &mut Renderer| {
        let mut commands = queue.new_commands();
        let look = (&native(), &Mood::default());
        let unused = renderer.draw(&mut commands, look, Lighting::Simple, &camera, &output);
        commands.commit().wait().unwrap();
        unused
    };
    let load = |renderer: &mut Renderer, builder: &mut Builder, focus| {
        while let Some(update) = builder.advance(focus) {
            builder.release(renderer.apply_now(update));
        }
    };

    let mut fresh = Renderer::new(&device).unwrap();
    load(&mut fresh, &mut Builder::new(terrain.clone(), 8), here);
    draw(&mut fresh);

    let mut renderer = Renderer::new(&device).unwrap();
    let mut builder = Builder::new(terrain, 8);
    load(&mut renderer, &mut builder, elsewhere);
    let update = builder.advance(here).expect("everything is far away");
    builder.release(renderer.finish_rings());
    renderer.apply(update);
    for _ in 0..12 {
        builder.release(draw(&mut renderer));
    }
    assert!(!renderer.has_room(), "the ring is there already");
    load(&mut renderer, &mut builder, here);
    draw(&mut renderer);

    let states = [&fresh, &renderer].map(|renderer| renderer.ring_states(here.position));
    assert_eq!(states[0].len(), 5);
    assert!(states[0].iter().all(|state| state.used_room > 0.0));
    assert_eq!(states[0], states[1]);
}

/// Cubes that are easy to recognize, and fall straight down.
fn confetti() -> Effect {
    let text = "[a]\nfall = 0.5 2\nwidth = 5\ncolor = #ff00ff\nglow = 30\nsmooth = 1";
    Effect::parse("confetti", text).unwrap()
}

/// Where all particles of an effect with one layer are, relative to the eye, in meters.
fn places(device: &Device, effect: &Effect, drift: &Drift, eye: [f64; 3]) -> Vec<[f32; 4]> {
    let pipeline = compile_embedded(device, Math::Fast)
        .and_then(|library| library.pipeline("probe_air"))
        .unwrap();
    let places = device.new_zeroed_buffer(AIR_COUNT * AIR_BOXES * 16);
    let air = Air::new(&effect.layers[0], drift, eye);
    let mut commands = device.new_queue().new_commands();
    commands.dispatch(&pipeline, (AIR_COUNT, AIR_BOXES), &[&places], &[], &air);
    commands.commit().wait().unwrap();
    places.read()
}

/// Particles belong to the world, and never jump: not when the camera moves, not when the wind changes,
/// and also not far away and after hours.
#[test]
fn particles_in_the_air_never_jump() {
    let _pool = AutoreleasePool::new();
    let device = Device::system_default().expect("no Metal device");
    let effect = confetti();
    let eye = [100_003.7, 12.0, -80_211.3];
    let step = [0.05, 0.01, -0.08];
    let moved: [f64; 3] = std::array::from_fn(|a| eye[a] + step[a]);
    let mut drift = Drift::default();
    drift.advance(20_000.0, [3.0, 1.0]);
    let before = places(&device, &effect, &drift, eye);
    let walked = places(&device, &effect, &drift, moved);
    drift.advance(1.0 / 60.0, [30.0, 10.0]);
    let later = places(&device, &effect, &drift, eye);
    for i in 0..before.len() {
        // What leaves its box on one side comes back on the other.
        let side = 19.2 * (1 << (i / AIR_COUNT)) as f32;
        let change = |after: &[[f32; 4]], a: usize| {
            let change = after[i][a] - before[i][a];
            change - (change / side).round() * side
        };
        // Numbers are exact to about the size of a box in 2²³.
        let exact = 0.0004 * side;
        for (a, step) in step.into_iter().enumerate() {
            let error = change(&walked, a) + step as f32;
            assert!(error.abs() < exact, "{i} was dragged along by {error} m");
        }
        let [x, y, z] = [0, 1, 2].map(|a| change(&later, a));
        assert!(
            (x - 0.5).abs() < exact && (z - 1.0 / 6.0).abs() < exact,
            "{x} {z}"
        );
        let fastest = -2.0 / 60.0 - exact..-0.5 / 60.0 + exact;
        assert!(fastest.contains(&y), "{i} fell by {y} m");
    }
}

/// Every particle covers the pixel that it is in, unless something is in front of it.
#[test]
fn particles_show_where_they_are() {
    let _pool = AutoreleasePool::new();
    let scene = meadow();
    let config = Config {
        clouds: 0.0,
        ..native()
    };
    let effect = confetti();
    let camera = scene.camera;
    let meters = f64::from(Scale::default().meters());
    let eye = camera.position.map(|voxels| voxels * meters);
    let places = places(&scene.device, &effect, &Drift::default(), eye);

    let mut renderer = scene.renderer();
    renderer.set_effects(vec![effect]).unwrap();
    renderer.set_air(0, 1.0);
    scene.frame(&mut renderer, &config, Lighting::Simple, &camera);
    let image = scene.output.read();
    let is_particle = |i: usize| {
        let [r, g, b, _] = image[i];
        r > 200 && b > 200 && g < 150
    };

    let (width, height) = scene.output.size();
    let forward = camera.forward();
    let half = (camera.fov * 0.5).tan();
    let focus = height as f32 * 0.5 / half;
    // How far one can see in every pixel along the view, in meters.
    let mut seen = vec![f32::INFINITY; width * height];
    for (i, hit) in scene.hits().enumerate() {
        if let Some(hit) = hit {
            let aside = (i % width) as f32 + 0.5 - width as f32 * 0.5;
            let above = (i / width) as f32 + 0.5 - height as f32 * 0.5;
            let slant = (1.0 + (aside.hypot(above) / focus).powi(2)).sqrt();
            seen[i] = hit.t * meters as f32 / slant;
        }
    }
    let right = camera.right();
    let up = right.cross(forward);
    let (mut shown, mut hidden, mut wrong) = (0, 0, 0);
    let mut possible = vec![false; width * height];
    for (i, &[x, y, z, _]) in places.iter().enumerate() {
        let at = vec3(x, y, z);
        let depth = at.dot(forward);
        let spot = [
            width as f32 * 0.5 + at.dot(right) / depth * focus,
            height as f32 * 0.5 - at.dot(up) / depth * focus,
        ];
        let is_in_view =
            spot[0] >= 0.0 && spot[1] >= 0.0 && spot[0] < width as f32 && spot[1] < height as f32;
        let larger = (1 << (i / AIR_COUNT)) as f32;
        // The diagonal of the cube, and a pixel for rounding.
        let reach = 0.0434 * larger / (depth - 0.0434 * larger) * focus + 1.5;
        if depth < 0.3 || reach < 0.0 {
            continue;
        }
        for y in
            (spot[1] - reach).max(0.0) as usize..((spot[1] + reach).max(0.0) as usize).min(height)
        {
            for x in (spot[0] - reach).max(0.0) as usize
                ..((spot[0] + reach).max(0.0) as usize).min(width)
            {
                possible[x + y * width] |= depth - 0.05 * larger < seen[x + y * width];
            }
        }
        // Further away, some leave their place to those of the next box.
        let is_certain = i < AIR_COUNT && at.length() < 7.0;
        if !is_certain || !is_in_view {
            continue;
        }
        let pixel = spot[0] as usize + spot[1] as usize * width;
        // Plants are not in the way of these rays, so only those far in front of everything count.
        if depth + 1.0 < seen[pixel] && depth < 3.0 {
            shown += 1;
            wrong += usize::from(!is_particle(pixel));
        } else if depth > seen[pixel] + 0.1 {
            hidden += 1;
        }
    }
    let lost = (0..width * height)
        .filter(|&i| is_particle(i) && !possible[i])
        .count();
    println!("{shown} shown, {hidden} hidden, {wrong} missing, {lost} pixels where none is");
    assert!(
        shown > 100 && hidden > 100,
        "{shown} and {hidden} test little"
    );
    assert!(wrong <= shown / 50, "{wrong} of {shown} do not show");
    assert_eq!(lost, 0, "pixels show particles that are not there");
}

/// Without particles, the image is what it would be without the whole system.
#[test]
fn no_particles_change_nothing() {
    let _pool = AutoreleasePool::new();
    // Few rectangles lie in the same plane here. In other forests, ten times as many pixels differ.
    let scene = outdoors_in(2, 20.0, -2.0, -0.25);
    // What is known about light depends on which thread was first, so no image with it is ever the same
    // twice. This is without.
    let show = |amount: f32, particles: f32, frames: usize| {
        let config = Config {
            particles,
            shadows: 0.0,
            ..Config::default()
        };
        let mut renderer = scene.renderer();
        renderer.set_effects(vec![confetti()]).unwrap();
        renderer.set_air(0, amount);
        for _ in 0..frames {
            let _pool = AutoreleasePool::new();
            scene.frame(&mut renderer, &config, Lighting::Simple, &scene.camera);
        }
        // A last frame without any shows whether something stayed in the past.
        renderer.set_air(0, 0.0);
        scene.frame(&mut renderer, &config, Lighting::Simple, &scene.camera);
        scene.output.read()
    };
    let none = show(0.0, 1.0, 20);
    let off = show(1.0, 0.0, 20);
    let changed = none.iter().zip(&off).filter(|(a, b)| a != b).count();
    // Where two rectangles lie in the same plane, either may win, so up to 200 pixels always differ.
    println!("{changed} pixels differ");
    assert!(changed < none.len() / 500, "{changed} pixels changed");
    // They never get into what the next frame starts with.
    let after = clearly_different(&none, &show(1.0, 1.0, 20), 8);
    println!("{after:.3} % of the pixels still show particles");
    assert!(after < 0.05, "{after} % of the pixels still show particles");
}
