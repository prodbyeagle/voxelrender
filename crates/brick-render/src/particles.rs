//! Runs `shaders/particles.metal` of `brick-particles`, which moves particles and finds the pixels that
//! they cover. The last steps of a frame then show them, see `shaders/show_particles.metal`.

use crate::shaders::Pipelines;
use crate::{Camera, Frame, RETIRE_FRAMES, Rings};
use brick_core::math::smoothstep;
use brick_core::{Config, Pod};
use brick_gpu::{Buffer, Commands, Device, Format, Texture};
use brick_particles::{
    AIR_BOXES, AIR_COUNT, Air, Color, Drift, Effect, LEAVES, Layer, LayerView, MOST_ORDERS,
    OrderView, POOL_ROOM, Place, SourceId, Sources, TREES, tables, wrapped,
};
use brick_world::{Material, Scale, Voxel};

/// Same as in the shader, and the sizes of the structures there.
const LARGE_ROOM: usize = 1 << 14;
const ROW_ROOM: usize = 1 << 18;
const LARGE_HEADER_BYTES: usize = 32;
const LARGE_BYTES: usize = 32;
const MOTE_BYTES: usize = 16;
const GROUP: usize = 64;
/// Places are stored in parts of a voxel, and repeat after so many voxels.
const PLACES: f64 = 256.0;
const REPEAT: f64 = 4096.0;
/// Squares along each edge of the maps of roofs, one for each box of air. As in the shader.
const ROOF_SIDE: usize = 256;
/// All of them are looked at again within so many frames.
const ROOF_TURNS: usize = 32;
/// The camera was put somewhere else if it moved further than this in a frame, in meters.
const LEAP: f64 = 6.0;
/// Between night and day, by the height of the sun.
const DAWN: (f32, f32) = (-0.08, 0.16);
/// The longest time in seconds that particles move for at once, after a stall.
const LONGEST_STEP: f32 = 0.1;

/// `DotStep` in the shader.
#[repr(C)]
#[derive(Clone, Copy)]
struct DotStep {
    frame: Frame,
    screen: [u32; 2],
    seconds: f32,
    spare: u32,
}

// SAFETY: `repr(C)` with `Frame` (itself `Pod`) and four 4-byte values after it, so there is no padding.
unsafe impl Pod for DotStep {}

/// `AirStep` in the shader.
#[repr(C)]
#[derive(Clone, Copy)]
struct AirStep {
    view: DotStep,
    count: u32,
    layer: u32,
    spare: [u32; 2],
    air: Air,
}

// SAFETY: `repr(C)`, and all of it is `Pod` and comes in whole vectors of four, so there is no padding.
unsafe impl Pod for AirStep {}
const _: () = assert!(size_of::<AirStep>() == size_of::<DotStep>() + 16 + size_of::<Air>());

/// `RoofStep` in the shader.
#[repr(C)]
#[derive(Clone, Copy)]
struct RoofStep {
    frame: Frame,
    eye: [f32; 4],
    turn: [u32; 4],
    trees: [u32; 4],
    leaves: [u32; 4],
}

// SAFETY: `repr(C)`, and all of it is `Pod` and comes in whole vectors of four, so there is no padding.
unsafe impl Pod for RoofStep {}

/// `StoredStep` in the shader.
#[repr(C)]
#[derive(Clone, Copy)]
struct StoredStep {
    view: DotStep,
    eye: [i32; 4],
    rest: [f32; 4],
    orders: u32,
    first_order: u32,
    first: u32,
    count: u32,
}

// SAFETY: `repr(C)`, and all of it is `Pod` and comes in whole vectors of four, so there is no padding.
unsafe impl Pod for StoredStep {}
const _: () = assert!(size_of::<StoredStep>() == size_of::<DotStep>() + 48);

/// What starts in a frame, and how long it takes.
#[derive(Clone, Copy, Default)]
pub(crate) struct Starting {
    orders: u32,
    /// Where they are in the buffer.
    first_order: u32,
    particles: u32,
    seconds: f32,
    /// Every how many rows of the maps of roofs are looked at in this frame, and which ones. None at 0.
    roofs: [u32; 2],
}

pub(crate) struct Particles {
    pub effects: Vec<Effect>,
    /// Of the world. Effects take their colors from them.
    materials: Vec<Material>,
    /// All layers of all effects.
    layers: Buffer,
    pub colors: Buffer,
    /// How much there is of every effect in the air.
    air: Vec<f32>,
    drift: Drift,
    /// How fast time passes for particles.
    pub pace: f32,
    sources: Sources,
    stored: Buffer,
    /// For as many frames as may be unfinished.
    orders: Buffer,
    frame: usize,
    /// What is above and below the air. See `find_roofs` in the shader.
    roofs: Texture,
    /// Where the camera was when they were last looked at, in meters. `None` if nothing is known.
    roofs_from: Option<[f64; 3]>,
    turn: u32,
    /// Particles that cover many pixels, and their rows of pixels.
    large: Buffer,
    rows: Buffer,
}

impl Particles {
    pub fn new(device: &Device, materials: Vec<Material>) -> Self {
        // Memory that is never touched costs nothing.
        Self {
            effects: Vec::new(),
            materials,
            layers: device.new_buffer::<LayerView>(&[]),
            colors: device.new_buffer::<u32>(&[]),
            air: Vec::new(),
            drift: Drift::default(),
            pace: 1.0,
            sources: Sources::default(),
            stored: device.new_zeroed_buffer(POOL_ROOM * MOTE_BYTES),
            orders: device.new_zeroed_buffer(RETIRE_FRAMES * MOST_ORDERS * size_of::<OrderView>()),
            frame: 0,
            roofs: device.new_texture(Format::Rg32Uint, ROOF_SIDE, ROOF_SIDE * AIR_BOXES),
            roofs_from: None,
            turn: 0,
            large: device.new_zeroed_buffer(LARGE_HEADER_BYTES + LARGE_ROOM * LARGE_BYTES),
            rows: device.new_zeroed_buffer(ROW_ROOM * 4),
        }
    }

    pub fn set_materials(&mut self, device: &Device, materials: &[Material]) -> Result<(), String> {
        self.materials = materials.to_vec();
        self.set_effects(device, self.effects.clone())
    }

    pub fn set_effects(&mut self, device: &Device, effects: Vec<Effect>) -> Result<(), String> {
        let (views, colors) = tables(&effects, &self.materials)?;
        let counts = |effects: &[Effect]| -> Vec<usize> {
            effects.iter().map(|effect| effect.layers.len()).collect()
        };
        // Particles only know the number of their layer, which may now be another one.
        if counts(&effects) != counts(&self.effects) {
            self.sources.clear();
        }
        // New buffers, as the GPU may still be reading the old ones.
        self.layers = device.new_buffer(&views);
        self.colors = device.new_buffer(&colors);
        self.air.resize(effects.len(), 0.0);
        self.effects = effects;
        Ok(())
    }

    pub fn set_air(&mut self, effect: usize, amount: f32) {
        self.air[effect] = amount;
    }

    pub fn burst(&mut self, effect: usize, place: &Place, config: &Config) {
        self.sources
            .burst(&self.effects, effect, place, config.particles);
    }

    pub fn start(&mut self, effect: usize, place: &Place, config: &Config) -> SourceId {
        self.sources
            .start(&self.effects, effect, place, config.particles)
    }

    pub fn move_to(&mut self, source: SourceId, place: &Place) {
        self.sources.move_to(source, place);
    }

    pub fn stop(&mut self, source: SourceId) {
        self.sources.stop(source);
    }

    pub fn clear(&mut self) {
        self.sources.clear();
    }

    /// For when the world is another one.
    pub fn forget_world(&mut self) {
        self.clear();
        self.roofs_from = None;
    }

    /// Lets time pass, with the wind in m/s along x and z.
    pub fn advance(&mut self, config: &Config, seconds: f32, wind: [f32; 2], scale: Scale) {
        let seconds = seconds * self.pace;
        self.drift.advance(seconds, wind);
        let seconds = seconds.min(LONGEST_STEP);
        self.sources
            .advance(&self.effects, seconds, config.particles, scale.meters());
    }

    /// Everything that is in the air: each layer with its place among those of all effects, and its number
    /// of particles in every box.
    fn layers(&self, config: &Config) -> impl Iterator<Item = (&Layer, u32, usize)> {
        let height = crate::sun_direction(config.time, config.sun_angle).y;
        let day = smoothstep(DAWN.0, DAWN.1, height);
        let amounts = self.effects.iter().zip(&self.air);
        let layers =
            amounts.flat_map(|(effect, amount)| effect.layers.iter().map(move |l| (l, *amount)));
        let airy = layers.enumerate().filter(|(_, (layer, _))| layer.is_air());
        airy.filter_map(move |(i, (layer, amount))| {
            let numbers = &layer.numbers;
            let hour = numbers.by_night + (numbers.by_day - numbers.by_night) * day;
            let share = amount * numbers.amount * hour * config.particles;
            let count = (AIR_COUNT as f32 * share).round() as usize;
            (count > 0).then_some((layer, i as u32, count))
        })
    }

    /// Whether there is anything to show. Views that explain the image show only the world.
    pub fn shows(&self, config: &Config) -> bool {
        config.debug_view == 0.0 && (self.has_stored() || self.layers(config).next().is_some())
    }

    /// How many are stored, with some that may already be gone.
    pub fn stored_count(&self) -> usize {
        self.sources.used().1 as usize
    }

    /// How many are in the air.
    pub fn air_count(&self, config: &Config) -> usize {
        let counts = self.layers(config).map(|(.., count)| count * AIR_BOXES);
        counts.sum()
    }

    fn has_stored(&self) -> bool {
        self.sources.used().1 > 0
    }

    /// Whether something of that shines, and needs bloom.
    pub fn glows(&self, config: &Config) -> bool {
        let shines = |layer: &Layer| {
            layer.numbers.glow > 0.0
                || layer.colors.iter().any(|color| {
                    matches!(color, Color::Material(voxel)
                        if self.materials[usize::from(*voxel)].emission > 0.0)
                })
        };
        let mut stored = self.effects.iter().flat_map(|effect| &effect.layers);
        self.has_stored() && stored.any(|layer| !layer.is_air() && shines(layer))
            || self.layers(config).any(|(layer, ..)| shines(layer))
    }

    /// Hands over what starts in this frame.
    pub fn prepare(&mut self, config: &Config, camera: &Camera, scale: Scale) -> Starting {
        let eye = camera.position.map(|c| c * f64::from(scale.meters()));
        let needs_roofs = self.layers(config).any(|(layer, ..)| layer.needs_ground());
        let last = std::mem::replace(&mut self.roofs_from, needs_roofs.then_some(eye));
        let stayed = last.is_some_and(|last| (0..3).all(|a| (last[a] - eye[a]).abs() < LEAP));
        self.turn = (self.turn + 1) % ROOF_TURNS as u32;
        let (orders, particles, seconds) =
            self.sources.take_orders(camera.position, scale.meters());
        if !orders.is_empty() {
            self.frame = (self.frame + 1) % RETIRE_FRAMES;
            self.orders.write(self.frame * MOST_ORDERS, &orders);
        }
        Starting {
            orders: orders.len() as u32,
            first_order: (self.frame * MOST_ORDERS) as u32,
            particles,
            seconds: seconds.min(LONGEST_STEP),
            roofs: match (needs_roofs, stayed) {
                (false, _) => [0; 2],
                // Everything at once, or nothing would show for a moment.
                (_, false) => [1, 0],
                _ => [ROOF_TURNS as u32, self.turn],
            },
        }
    }

    /// Records working out all particles. `dots` has 4 bytes for each pixel of the screen, all 0.
    /// Without `air`, there are only those that are stored.
    pub fn find(
        &self,
        commands: &mut Commands,
        pipelines: &Pipelines,
        (config, camera, scale, air): (&Config, &Camera, Scale, bool),
        (frame, rings, starting): (&Frame, &Rings, Starting),
        (dots, depth, screen): (&Buffer, &Texture, (usize, usize)),
    ) {
        let view = DotStep {
            frame: *frame,
            screen: [screen.0 as u32, screen.1 as u32],
            seconds: starting.seconds,
            spare: 0,
        };
        commands.dispatch(&pipelines.prepare_large, (1, 1), &[&self.large], &[], &0u32);
        let (first, count) = self.sources.used();
        if count > 0 {
            let eye = camera.position.map(|c| c.rem_euclid(REPEAT) * PLACES);
            let step = StoredStep {
                view,
                eye: [eye[0] as i32, eye[1] as i32, eye[2] as i32, 0],
                rest: std::array::from_fn(|a| match eye.get(a) {
                    Some(c) => (c.fract() / PLACES) as f32,
                    None => config.wind_speed(),
                }),
                orders: starting.orders,
                first_order: starting.first_order,
                first,
                count,
            };
            if starting.particles > 0 {
                commands.dispatch(
                    &pipelines.start_particles,
                    (starting.particles as usize, 1),
                    &[&self.stored, &self.layers, &self.orders],
                    &[],
                    &step,
                );
            }
            commands.dispatch(
                &pipelines.fly_stored,
                (count as usize, 1),
                &[
                    &self.stored,
                    &self.layers,
                    dots,
                    &self.large,
                    &self.rows,
                    &rings.cells,
                    &rings.bricks,
                ],
                &[depth],
                &step,
            );
        }
        let meters = f64::from(scale.meters());
        let eye = camera.position.map(|voxels| voxels * meters);
        let [every, turn] = starting.roofs;
        if every > 0 {
            let [x, y, z] = wrapped(eye);
            commands.dispatch(
                &pipelines.find_roofs,
                (ROOF_SIDE, ROOF_SIDE / every as usize * AIR_BOXES),
                &[&rings.cells, &rings.bricks],
                &[&self.roofs],
                &RoofStep {
                    frame: *frame,
                    eye: [x, y, z, 0.0],
                    turn: [every, turn, 0, 0],
                    trees: bits(LEAVES.iter().chain(TREES)),
                    leaves: bits(LEAVES),
                },
            );
        }
        commands.barrier();
        for (layer, number, count) in self.layers(config).filter(|_| air) {
            let step = AirStep {
                view,
                count: count as u32,
                layer: number,
                spare: [0; 2],
                air: Air::new(layer, &self.drift, eye),
            };
            commands.dispatch_alongside(
                &pipelines.fly_air,
                (count * AIR_BOXES, 1),
                &[dots, &self.large, &self.rows, &self.layers],
                &[depth, &self.roofs],
                &step,
            );
        }
        commands.dispatch(&pipelines.prepare_large, (1, 1), &[&self.large], &[], &1u32);
        commands.barrier();
        commands.dispatch_indirect(
            &pipelines.draw_large,
            (&self.large, 0),
            GROUP,
            &[dots, &self.large, &self.rows],
            &[],
            &view,
        );
    }
}

/// A bit for each of these materials.
fn bits<'a>(voxels: impl IntoIterator<Item = &'a Voxel>) -> [u32; 4] {
    let mut bits = [0; 4];
    for voxel in voxels {
        bits[usize::from(*voxel) / 32] |= 1 << (voxel % 32);
    }
    bits
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Lighting, Renderer};
    use brick_core::Mood;
    use brick_gen::{Builder, Focus, Terrain, WorldSettings, included, stage};
    use brick_gpu::Queue;
    use brick_sys::AutoreleasePool;
    use std::sync::Arc;

    /// A stored particle, with its place and speed in meters.
    #[derive(Debug)]
    struct Mote {
        at: [f32; 3],
        speed: [f32; 3],
        lies: bool,
    }

    /// The testing ground, seen by a camera, with one effect.
    struct Ground {
        renderer: Renderer,
        queue: Queue,
        output: Texture,
        camera: Camera,
        config: Config,
    }

    impl Ground {
        fn new(effect: &str) -> Self {
            let device = Device::system_default().expect("no Metal device");
            let config = Config {
                stage: 1.0,
                wind: 0.0,
                ..Config::default()
            };
            let (biomes, trees) = included();
            let terrain = Arc::new(Terrain::new(WorldSettings::from(&config), biomes, &trees));
            let meters = terrain.settings().scale.meters();
            let camera = Camera {
                position: stage::START.map(|c| f64::from((c + 0.5) / meters)),
                yaw: 0.0,
                pitch: 0.0,
                fov: 1.2,
            };
            let mut renderer = Renderer::new(&device).unwrap();
            let mut builder = Builder::new(terrain, 8);
            let focus = Focus {
                position: camera.voxel(),
                velocity: [0; 3],
                at_once: true,
                // Maps of roofs further away look at coarser ones.
                rings: 4,
            };
            while let Some(update) = builder.advance(focus) {
                builder.release(renderer.apply_now(update));
            }
            let effect = Effect::parse("test", effect).unwrap();
            renderer.set_effects(vec![effect]).unwrap();
            Self {
                queue: device.new_queue(),
                output: device.new_readable_texture(64, 36),
                renderer,
                camera,
                config,
            }
        }

        fn place(at: [f32; 3]) -> Place {
            Place {
                at: at.map(|c| f64::from(c / Scale::default().meters())),
                ..Place::default()
            }
        }

        fn run(&mut self, seconds: f32, rate: f32) {
            for _ in 0..(seconds * rate).round() as usize {
                let _pool = AutoreleasePool::new();
                self.renderer.blow(1.0 / rate, &self.config);
                let mut commands = self.queue.new_commands();
                let look = (&self.config, &Mood::default());
                let lighting = Lighting::Simple;
                self.renderer
                    .draw(&mut commands, look, lighting, &self.camera, &self.output);
                commands.commit().wait().unwrap();
            }
        }

        /// Everything that is alive. Reads what `pack_mote` in the shader writes.
        fn motes(&self) -> Vec<Mote> {
            let (first, count) = self.renderer.particles.sources.used();
            let meters = Scale::default().meters();
            let signed =
                |bits: u32, width: u32| ((bits << (32 - width)) as i32 >> (32 - width)) as f32;
            (0..count as usize)
                .map(|i| (first as usize + i) % POOL_ROOM)
                .map(|slot| self.renderer.particles.stored.read_at::<[u32; 4]>(slot))
                .filter(|bits| bits[3] >> 11 & 255 != 255)
                .map(|[x, y, z, w]| Mote {
                    at: [x, x >> 20 | y << 12, y >> 8]
                        .map(|bits| signed(bits, 20) / PLACES as f32 * meters),
                    speed: [z, z >> 11, w].map(|bits| signed(bits, 11) / 4.0 * meters),
                    lies: w >> 30 & 1 == 1,
                })
                .collect()
        }
    }

    const FLOOR: f32 = stage::START[1];

    #[test]
    fn particles_fall_as_things_do_at_every_frame_rate() {
        let _pool = AutoreleasePool::new();
        for rate in [30.0, 60.0, 240.0] {
            let mut ground = Ground::new("[a]\nfrom = ball\nat_once = 4000\nlife = 9\ngravity = 4");
            let place = Ground::place([0.0, 4.0, 3.0]);
            ground.renderer.burst(0, &place, &ground.config.clone());
            ground.run(1.0, rate);
            let motes = ground.motes();
            assert_eq!(motes.len(), 4000);
            let mean = |pick: &dyn Fn(&Mote) -> f32| {
                motes.iter().map(pick).sum::<f32>() / motes.len() as f32
            };
            let (height, speed) = (mean(&|m| m.at[1]), mean(&|m| m.speed[1]));
            println!("{rate} FPS: {height:.3} m high, {speed:.3} m/s");
            // Two meters down. Steps of a frame make it up to half a frame early or late.
            assert!(
                (height - 2.0).abs() < 2.0 / rate + 0.02,
                "{height} at {rate} FPS"
            );
            assert!((speed + 4.0).abs() < 0.05, "{speed} m/s at {rate} FPS");
            // Rounding by chance must not make them drift to one side.
            assert!(mean(&|m| m.at[0]).abs() < 0.01);
        }
    }

    /// Whatever they do, they stay out of the ground and out of walls.
    #[test]
    fn particles_do_not_get_into_solid_things() {
        let _pool = AutoreleasePool::new();
        for contact in ["bounce", "stay"] {
            let mut ground = Ground::new(&format!(
                "[a]\nfrom = ball\nreach = 0.1\nat_once = 20000\nlife = 9\ngravity = 10\n\
                 speed = 1 12\non_contact = {contact}\nwidth = 2"
            ));
            // In the dark room, which is closed but for its door.
            let place = Ground::place([-13.8, 1.5, -11.0]);
            ground.renderer.burst(0, &place, &ground.config.clone());
            ground.run(3.0, 60.0);
            let motes = ground.motes();
            let is_inside = |m: &&Mote| {
                let [x, y, z] = m.at;
                (-15.31..-9.89).contains(&x)
                    && (FLOOR - 0.01..2.71).contains(&y)
                    && (-12.71..-7.89).contains(&z)
            };
            // Or outside, where the pool is the only place below the ground.
            let through_door = |m: &&Mote| {
                let [x, y, z] = m.at;
                let in_pool = (-15.01..-9.59).contains(&x) && (-4.51..1.51).contains(&z);
                z > -7.89 && y > if in_pool { -0.01 } else { FLOOR - 0.01 }
            };
            let lost: Vec<&Mote> = motes
                .iter()
                .filter(|m| !is_inside(m) && !through_door(m))
                .collect();
            let resting = motes.iter().filter(|m| m.lies).count();
            println!("{contact}: {resting} rest, {} got into walls", lost.len());
            // Some fly out of the door and into the pool, where they end.
            assert!(motes.len() > 19_800, "{contact}: {} are left", motes.len());
            assert!(
                lost.is_empty(),
                "{contact}: {:?}",
                &lost[..lost.len().min(12)]
            );
            assert!(resting > 19_000, "{contact}: only {resting} rest");
        }
    }

    /// How many pixels show a layer in the air that is easy to recognize. Places are in meters.
    fn seen(ground: &mut Ground, layer: &str, at: [f32; 3], pitch: f32, time: f32) -> usize {
        let text = format!(
            "[a]\nfall = 0.5\nwidth = 3 4\ncolor = #ff00ff\nglow = 30\nnearest = 0.3\n{layer}"
        );
        let effect = Effect::parse("test", &text).unwrap();
        ground.renderer.set_effects(vec![effect]).unwrap();
        ground.renderer.set_air(0, 1.0);
        ground.config.time = time;
        ground.camera.position = at.map(|c| f64::from(c / Scale::default().meters()));
        ground.camera.pitch = pitch;
        // The second frame is no different, as everything is known at once.
        ground.run(1.0 / 60.0, 60.0);
        let image = ground.output.read();
        let is_particle = |[r, g, b, _]: &&[u8; 4]| *r > 190 && *b > 190 && *g < 150;
        image.iter().filter(is_particle).count()
    }

    #[test]
    fn air_is_only_where_it_belongs() {
        let _pool = AutoreleasePool::new();
        let mut ground = Ground::new("[a]\nfrom = ball");
        let noon = 12.0;
        // Under the roof, close to the wall behind it.
        let under_roof = [12.2, 1.0, -3.2];
        let outside = [0.0, 1.0, 6.0];
        let under_tree = [0.0, 1.0, -7.6];
        let mut look = |layer: &str, at, pitch, time| seen(&mut ground, layer, at, pitch, time);
        let [open, leaves] = ["within = open", "within = leaves"];
        let everywhere = look("", under_roof, -0.9, noon);
        assert!(everywhere > 50, "{everywhere} pixels test little");
        assert_eq!(
            look(open, under_roof, -0.9, noon),
            0,
            "it snows under the roof"
        );
        assert!(
            look(open, outside, -0.5, noon) > 50,
            "it does not snow outside"
        );
        let falling = look(leaves, under_tree, -0.4, noon);
        assert!(falling > 25, "only {falling} pixels of falling leaves");
        assert_eq!(
            look(leaves, outside, 0.6, noon),
            0,
            "leaves fall from the sky"
        );

        // Close to the ground there is something, and above it nothing.
        let low = "over_ground = 1.2";
        let high = [0.0, 5.0, 6.0];
        assert!(look(low, outside, -0.4, noon) > 50);
        assert_eq!(look(low, high, 0.6, noon), 0, "something is up in the air");
        // Only at night.
        assert_eq!(look("by_day = 0", outside, 0.0, noon), 0);
        assert!(look("by_day = 0", outside, 0.0, 0.0) > 50);
        // Dark for one half of its life.
        let fewer = look("amount = 0.5", outside, 0.3, noon);
        let half = look("size = 0 1", outside, 0.3, noon);
        assert!(
            (fewer / 2..fewer * 2).contains(&half),
            "{half}, not {fewer}"
        );
    }

    /// Small ones are written right away, and large ones row by row.
    #[test]
    fn the_closer_of_two_particles_wins_in_either_order() {
        let _pool = AutoreleasePool::new();
        let mut ground = Ground::new("[a]\nfrom = ball");
        ground.camera.fov = 0.4;
        let meters = Scale::default().meters();
        let eye = ground.camera.position.map(|c| c as f32 * meters);
        for (near_width, far_width) in [(4, 10), (8, 20), (20, 20)] {
            let effect = |name: &str, color: &str, width: i32| {
                let text = format!(
                    "[a]\nfrom = ball\nat_once = 1\nlife = 9\nsmooth = 1\nwidth = {width}\n\
                     glow = 30\ncolor = {color}"
                );
                Effect::parse(name, &text).unwrap()
            };
            let near = effect("near", "#ff0000", near_width);
            let far = effect("far", "#0000ff", far_width);
            ground.renderer.set_effects(vec![near, far]).unwrap();
            for order in [[0, 1], [1, 0]] {
                ground.renderer.clear_particles();
                for i in order {
                    let place = Ground::place([eye[0], eye[1], eye[2] - [1.5, 2.5][i]]);
                    ground.renderer.burst(i, &place, &ground.config.clone());
                }
                ground.run(1.0 / 60.0, 60.0);
                assert_eq!(ground.motes().len(), 2);
                let image = ground.output.read();
                let is_red = |[r, _, b, _]: [u8; 4]| r > 200 && r > b;
                let is_blue = |[r, _, b, _]: [u8; 4]| b > 200 && b > r;
                assert!(is_red(image[32 + 18 * 64]), "{near_width} cm, {order:?}");
                // The far one is there, unless all of it is hidden.
                let blue = image.iter().filter(|pixel| is_blue(**pixel)).count();
                assert_eq!(blue > 0, near_width < far_width, "{blue} pixels, {order:?}");
            }
        }
    }

    #[test]
    fn particles_end_and_become_others() {
        let _pool = AutoreleasePool::new();
        let mut ground = Ground::new(
            "[a]\nfrom = ball\nat_once = 500\nlife = 0.5\nthen = b\n\
             [b]\nfrom = ball\nlife = 0.5\nspeed = 3\ngravity = 9",
        );
        let place = Ground::place([0.0, 3.0, 3.0]);
        ground.renderer.burst(0, &place, &ground.config.clone());
        ground.run(0.4, 60.0);
        assert!(ground.motes().iter().all(|m| m.speed[1] == 0.0));
        ground.run(0.4, 60.0);
        // They fall now, from where they were.
        let motes = ground.motes();
        assert_eq!(motes.len(), 500);
        assert!(motes.iter().all(|m| m.speed[1] < -1.0 && m.at[1] < 3.0));
        ground.run(0.5, 60.0);
        assert!(ground.motes().is_empty());
    }
}
