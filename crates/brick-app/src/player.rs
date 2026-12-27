//! Walking: gravity, collision, sprinting, jumping, sneaking and swimming.
//!
//! The player is an upright box. Lengths are in voxels and times in seconds.

use crate::sound::{Footing, step_on};
use brick_world::{Scale, Voxel, is_plant, materials};

/// What the player's body can do, in voxels and seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    radius: f64,
    height: f64,
    sneak_height: f64,
    /// From the top of the box down to the eyes.
    eye_depth: f64,
    walk: f64,
    sprint: f64,
    sneak: f64,
    swim: f64,
    gravity: f64,
    jump: f64,
    max_fall: f64,
    /// Ledges up to this many voxels are climbed and descended without jumping.
    step: i32,
}

impl Body {
    /// `height` is in meters. The others are factors, with 1 being normal.
    pub fn new(height: f32, pace: f32, jump: f32, gravity: f32, scale: Scale) -> Self {
        let [height, pace, jump, gravity] = [height, pace, jump, gravity].map(f64::from);
        let voxel = f64::from(scale.meters());
        // Lengths are given for a person and shrink along, including those in gravity, so that
        // jumps take as long as they should. Speeds shrink less, or getting anywhere would take
        // small players forever.
        let scale = height / 1.8;
        let length = |meters: f64| meters * scale / voxel;
        let speed = |meters: f64| meters * scale.sqrt() * pace / voxel;
        let gravity = length(25.0) * gravity;
        let height = length(1.8);
        Self {
            radius: length(0.28),
            height,
            sneak_height: length(1.4),
            eye_depth: length(0.15),
            walk: speed(4.0),
            sprint: speed(7.2),
            sneak: speed(1.4),
            swim: speed(2.5),
            gravity,
            jump: (2.0 * gravity * length(1.25) * jump).sqrt(),
            max_fall: length(60.0),
            step: (height * 0.25).floor().max(1.0) as i32,
        }
    }

    /// How high the eyes are above the ground, in voxels.
    pub fn eyes(&self) -> f64 {
        self.height - self.eye_depth
    }
}

/// How quickly the speed follows the keys, on the ground and in the air.
const GRIP: f64 = 14.0;
const AIR_GRIP: f64 = 3.0;
const WATER_GRIP: f64 = 5.0;
/// A jump still counts this long after walking off an edge.
const LATE_JUMP: f64 = 0.1;
/// How quickly the eyes follow when climbing a step or ducking.
const EYE_SPEED: f64 = 14.0;

/// Longest time simulated at once. Longer frames are split.
const MAX_STEP: f64 = 1.0 / 120.0;
/// Longest frame that is made up for.
const MAX_FRAME: f64 = 0.1;
/// Keeps touching from counting as overlapping.
const GAP: f64 = 1e-4;
/// The world has to be loaded this far around the player.
const NEEDED: f64 = 24.0;

/// What the player tries to do.
#[derive(Clone, Copy, Debug, Default)]
pub struct Controls {
    /// Direction along x and z, at most 1 long.
    pub walk: [f64; 2],
    pub jump: bool,
    pub sprint: bool,
    pub sneak: bool,
}

#[derive(Clone, Debug)]
pub struct Player {
    body: Body,
    /// The middle of the soles.
    position: [f64; 3],
    velocity: [f64; 3],
    height: f64,
    on_ground: bool,
    swimming: bool,
    /// Time since last standing on something.
    airborne: f64,
    /// Where the eyes are above where they should be, after climbing or ducking.
    eye_offset: f64,
}

/// Looks up voxels, or returns `None` where the world is not loaded.
pub trait Voxels: Fn([i32; 3]) -> Option<Voxel> {}
impl<F: Fn([i32; 3]) -> Option<Voxel>> Voxels for F {}

/// Whether a voxel stops the player. Water and plants do not.
fn is_solid(world: &impl Voxels, at: [i32; 3]) -> bool {
    match world(at) {
        None | Some(materials::AIR | materials::WATER) => false,
        Some(voxel) => !is_plant(voxel),
    }
}

impl Player {
    /// Puts a player's eyes at a position.
    pub fn with_eyes_at(eyes: [f64; 3], body: Body) -> Self {
        Self {
            body,
            position: [eyes[0], eyes[1] - body.height + body.eye_depth, eyes[2]],
            velocity: [0.0; 3],
            height: body.height,
            on_ground: false,
            swimming: false,
            airborne: LATE_JUMP,
            eye_offset: 0.0,
        }
    }

    pub fn eyes(&self) -> [f64; 3] {
        let [x, y, z] = self.position;
        [
            x,
            y + self.height - self.body.eye_depth + self.eye_offset,
            z,
        ]
    }

    pub fn velocity(&self) -> [f64; 3] {
        self.velocity
    }

    /// How the player stands and moves, in meters, for what that sounds like.
    pub fn footing(&self, world: &impl Voxels, scale: Scale) -> Footing {
        let meters = f64::from(scale.meters());
        let [[west, feet, north], [east, _, south]] = self.corners();
        let [x, _, z] = self.position;
        // Soles may rest on the edge of something, next to the middle.
        let places = [
            [x, z],
            [west, north],
            [east, north],
            [west, south],
            [east, south],
        ];
        let find = |height: f64, wanted: &dyn Fn(Voxel) -> bool| {
            let mut voxels = places
                .iter()
                .filter_map(|[x, z]| world([*x, feet + height, *z].map(|c| c.floor() as i32)));
            voxels.find(|voxel| wanted(*voxel))
        };
        let ground = find(-0.5, &|voxel| step_on(voxel).is_some());
        Footing {
            soles: self.position.map(|p| p * meters),
            height: (self.body.height * meters) as f32,
            on_ground: self.on_ground,
            swimming: self.swimming,
            rise: (self.velocity[1] * meters) as f32,
            ground: ground.and_then(step_on),
            wading: find(0.5, &|voxel| voxel == materials::WATER).is_some(),
            in_plants: find(1.5, &is_plant).is_some(),
        }
    }

    /// Changes size and abilities, with both feet staying where they are.
    pub fn set_body(&mut self, body: Body) {
        if body != self.body {
            self.height *= body.height / self.body.height;
            self.body = body;
        }
    }

    /// Moves on by one frame.
    pub fn update(&mut self, world: &impl Voxels, controls: Controls, seconds: f64) {
        let seconds = seconds.min(MAX_FRAME);
        let steps = (seconds / MAX_STEP).ceil().max(1.0);
        for _ in 0..steps as usize {
            self.advance(world, controls, seconds / steps);
        }
        self.eye_offset *= (-EYE_SPEED * seconds).exp();
    }

    fn advance(&mut self, world: &impl Voxels, controls: Controls, seconds: f64) {
        // Wait in place where the ground might still be missing.
        let loaded = |offset: f64| world(self.position.map(|p| (p + offset).floor() as i32));
        if loaded(-NEEDED).is_none() || loaded(NEEDED + self.body.height).is_none() {
            self.velocity = [0.0; 3];
            return;
        }
        // Landed inside of something, as when flying through rock. Rise until there is room.
        if self.is_stuck(world) {
            self.velocity = [0.0; 3];
            self.position[1] += 1.0;
            self.eye_offset -= 1.0;
            return;
        }

        self.set_sneaking(world, controls.sneak);
        let sneaking = self.height < self.body.height;
        let waist = [0, 1, 2].map(|a| {
            (self.position[a] + if a == 1 { self.height * 0.5 } else { 0.0 }).floor() as i32
        });
        let swimming = world(waist) == Some(materials::WATER);
        self.swimming = swimming;

        let (speed, grip) = match (swimming, sneaking, controls.sprint) {
            (true, _, _) => (self.body.swim, WATER_GRIP),
            (_, true, _) => (self.body.sneak, GRIP),
            (_, _, true) => (self.body.sprint, GRIP),
            _ => (self.body.walk, GRIP),
        };
        let grip = if self.on_ground || swimming {
            grip
        } else {
            AIR_GRIP
        };
        let follow = 1.0 - (-grip * seconds).exp();
        for (axis, walk) in [0, 2].into_iter().zip(controls.walk) {
            self.velocity[axis] += (walk * speed - self.velocity[axis]) * follow;
        }

        let mut rise;
        if swimming {
            let wanted = match (controls.jump, controls.sneak) {
                (true, _) => self.body.swim,
                (_, true) => -self.body.swim,
                _ => -self.body.swim * 0.2,
            };
            self.velocity[1] += (wanted - self.velocity[1]) * follow;
            rise = self.velocity[1] * seconds;
        } else {
            if controls.jump && self.airborne < LATE_JUMP {
                self.velocity[1] = self.body.jump;
                self.airborne = LATE_JUMP;
                self.on_ground = false;
            }
            // Half of the change in speed applies, so that jumps do not depend on the frame rate.
            rise = (self.velocity[1] - 0.5 * self.body.gravity * seconds) * seconds;
            self.velocity[1] =
                (self.velocity[1] - self.body.gravity * seconds).max(-self.body.max_fall);
        }
        rise = rise.max(-self.body.max_fall * seconds);

        let was_on_ground = self.on_ground;
        for axis in [0, 2] {
            let before = self.position;
            let distance = self.velocity[axis] * seconds;
            let blocked = self.sweep(world, axis, distance)
                && !((was_on_ground || swimming) && self.climb(world, axis, before, distance));
            let over_edge = sneaking && was_on_ground && !self.has_ground(world);
            if over_edge {
                self.position = before;
            }
            if blocked || over_edge {
                self.velocity[axis] = 0.0;
            }
            if blocked && swimming && controls.jump {
                // Pull up onto the shore, which takes about as much height as the body has.
                let pull = (2.0 * self.body.gravity * self.body.height).sqrt();
                self.velocity[1] = pull.max(self.body.jump);
            }
        }

        let hit = self.sweep(world, 1, rise);
        self.on_ground = hit && rise <= 0.0;
        if hit {
            self.velocity[1] = 0.0;
        }
        // Walking downhill follows the ground instead of hopping off every step.
        if was_on_ground && !self.on_ground && rise <= 0.0 && !swimming {
            let before = self.position[1];
            if self.sweep(world, 1, f64::from(-self.body.step)) {
                self.eye_offset += before - self.position[1];
                self.velocity[1] = 0.0;
                self.on_ground = true;
            } else {
                self.position[1] = before;
            }
        }
        self.airborne = if self.on_ground {
            0.0
        } else {
            self.airborne + seconds
        };
    }

    /// Ducks, or stands up if there is room.
    fn set_sneaking(&mut self, world: &impl Voxels, sneak: bool) {
        let height = if sneak {
            self.body.sneak_height
        } else {
            self.body.height
        };
        if height == self.height {
            return;
        }
        let before = std::mem::replace(&mut self.height, height);
        if height > before && self.is_stuck(world) {
            self.height = before;
        } else {
            self.eye_offset += before - height;
        }
    }

    /// The lowest and highest corner of the player's box.
    fn corners(&self) -> [[f64; 3]; 2] {
        let [x, y, z] = self.position;
        [
            [x - self.body.radius, y, z - self.body.radius],
            [x + self.body.radius, y + self.height, z + self.body.radius],
        ]
    }

    /// The voxels that the box touches along one axis.
    fn span(&self, axis: usize) -> [i32; 2] {
        let [low, high] = self.corners();
        [
            (low[axis] + GAP).floor() as i32,
            (high[axis] - GAP).floor() as i32,
        ]
    }

    /// Whether there is something solid where the box is, with one axis limited to some voxels.
    fn overlaps(&self, world: &impl Voxels, axis: usize, limit: [i32; 2]) -> bool {
        let [x, y, z] = [0, 1, 2].map(|a| if a == axis { limit } else { self.span(a) });
        (y[0]..=y[1])
            .any(|y| (z[0]..=z[1]).any(|z| (x[0]..=x[1]).any(|x| is_solid(world, [x, y, z]))))
    }

    fn is_stuck(&self, world: &impl Voxels) -> bool {
        self.overlaps(world, 1, self.span(1))
    }

    /// Whether there is something to stand on, no further down than a step.
    fn has_ground(&self, world: &impl Voxels) -> bool {
        let feet = self.span(1)[0];
        self.overlaps(world, 1, [feet - self.body.step, feet - 1])
    }

    /// Moves along one axis up to the first obstacle. Returns whether there was one.
    fn sweep(&mut self, world: &impl Voxels, axis: usize, distance: f64) -> bool {
        // Only layers of voxels that the front of the box enters can be in the way.
        let [back, front] = self.span(axis);
        let [low, high] = self.corners();
        if distance > 0.0 {
            let last = (high[axis] + distance - GAP).floor() as i32;
            for layer in front + 1..=last {
                if self.overlaps(world, axis, [layer, layer]) {
                    self.position[axis] += f64::from(layer) - high[axis];
                    return true;
                }
            }
        } else {
            let last = (low[axis] + distance + GAP).floor() as i32;
            for layer in (last..back).rev() {
                if self.overlaps(world, axis, [layer, layer]) {
                    self.position[axis] += f64::from(layer + 1) - low[axis];
                    return true;
                }
            }
        }
        self.position[axis] += distance;
        false
    }

    /// Repeats a blocked move from `before`, starting a little higher. Returns whether that
    /// worked. If not, nothing changes.
    fn climb(&mut self, world: &impl Voxels, axis: usize, before: [f64; 3], distance: f64) -> bool {
        let blocked = self.position;
        for height in 1..=self.body.step {
            self.position = before;
            if self.sweep(world, 1, f64::from(height)) {
                break;
            }
            if !self.sweep(world, axis, distance) {
                // Stand on the step, not above it.
                self.sweep(world, 1, -f64::from(height));
                self.eye_offset -= self.position[1] - before[1];
                return true;
            }
        }
        self.position = blocked;
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sound::{Event, Sound};
    use brick_core::Config;
    use brick_gen::{Builder, Focus};
    use brick_world::{World, materials::*};

    const EAST: Controls = Controls {
        walk: [1.0, 0.0],
        jump: false,
        sprint: false,
        sneak: false,
    };

    fn body() -> Body {
        Body::new(
            Config::default().player_height,
            1.0,
            1.0,
            1.0,
            Scale::default(),
        )
    }

    /// A player standing at zero, on ground whose surface is at height 0.
    fn standing(world: &impl Voxels) -> Player {
        let mut player = Player::with_eyes_at([0.5, body().height + 2.0, 0.5], body());
        run(&mut player, world, Controls::default(), 1.0);
        assert!(player.on_ground);
        player
    }

    fn run(player: &mut Player, world: &impl Voxels, controls: Controls, seconds: f64) {
        let frames = (seconds * 60.0).round() as usize;
        (0..frames).for_each(|_| player.update(world, controls, 1.0 / 60.0));
    }

    /// Flat ground, with something standing on it east of `x`.
    fn wall(x: i32, height: i32) -> impl Voxels {
        move |[vx, y, _]| {
            Some(if y < 0 || vx >= x && y < height {
                STONE
            } else {
                AIR
            })
        }
    }

    #[test]
    fn walking_has_the_right_speed_at_any_frame_rate() {
        let world = wall(100_000, 0);
        for rate in [25.0, 60.0, 240.0] {
            let mut player = standing(&world);
            (0..(rate * 4.0) as usize).for_each(|_| player.update(&world, EAST, 1.0 / rate));
            let walked = player.position[0] / (4.0 * body().walk);
            assert!((walked - 1.0).abs() < 0.03, "{walked} at {rate} fps");
            assert_eq!(player.position[1], 0.0);
        }
    }

    #[test]
    fn low_ledges_are_climbed_and_high_ones_are_not() {
        for (height, climbs) in [
            (1, true),
            (body().step, true),
            (body().step + 1, false),
            (30, false),
        ] {
            let world = wall(20, height);
            let mut player = standing(&world);
            run(&mut player, &world, EAST, 2.0);
            assert_eq!(player.position[0] > 40.0, climbs, "ledge of {height}");
            let expected = if climbs { f64::from(height) } else { 0.0 };
            assert!((player.position[1] - expected).abs() < 1e-3);
            assert!(!player.is_stuck(&world));
        }
    }

    #[test]
    fn jumps_reach_the_same_height_at_any_frame_rate() {
        let world = wall(100_000, 0);
        for rate in [25.0, 60.0, 240.0] {
            let mut player = standing(&world);
            let jump = Controls {
                jump: true,
                ..Controls::default()
            };
            let mut highest = 0.0f64;
            for frame in 0..rate as usize {
                let controls = if frame == 0 {
                    jump
                } else {
                    Controls::default()
                };
                player.update(&world, controls, 1.0 / rate);
                highest = highest.max(player.position[1]);
            }
            let reached = highest / body().height * 1.8;
            assert!((reached - 1.25).abs() < 0.06, "{reached} m at {rate} fps");
            assert!(player.on_ground, "still in the air at {rate} fps");
        }
    }

    #[test]
    fn falling_fast_does_not_go_through_thin_floors() {
        let world = |[_, y, _]: [i32; 3]| Some(if y == 0 { STONE } else { AIR });
        let mut player = Player::with_eyes_at([0.5, 20_000.0, 0.5], body());
        (0..1200).for_each(|_| player.update(&world, EAST, 0.1));
        assert_eq!(player.position[1], 1.0);
    }

    #[test]
    fn sneaking_stops_at_edges_and_fits_under_low_ceilings() {
        let cliff = |[x, y, _]: [i32; 3]| Some(if y < 0 && x < 50 { STONE } else { AIR });
        let sneak = Controls {
            sneak: true,
            ..EAST
        };
        let mut player = standing(&cliff);
        run(&mut player, &cliff, sneak, 10.0);
        assert!(player.on_ground && player.position[0] > 50.0, "{player:?}");
        run(&mut player, &cliff, EAST, 1.0);
        assert!(player.position[1] < -10.0, "walking should fall");

        // Too low to walk into from x = 30 on.
        let ceiling = ((body().height + body().sneak_height) * 0.5).round() as i32;
        let tunnel = |[x, y, _]: [i32; 3]| {
            Some(if y < 0 || x >= 30 && y >= ceiling {
                STONE
            } else {
                AIR
            })
        };
        let mut player = standing(&tunnel);
        run(&mut player, &tunnel, EAST, 2.0);
        assert!(player.position[0] < 30.0);
        run(&mut player, &tunnel, sneak, 6.0);
        assert!(player.position[0] > 40.0);
        // There is no room to stand up in there.
        run(&mut player, &tunnel, Controls::default(), 1.0);
        assert_eq!(player.height, body().sneak_height);
        assert!(!player.is_stuck(&tunnel));
    }

    #[test]
    fn water_carries_and_can_be_left() {
        // A lake 4 m deep, with a shore 2 voxels above the water at x = 100.
        let lake = |[x, y, _]: [i32; 3]| {
            Some(match y {
                _ if y < -80 || x >= 100 && y < 2 => STONE,
                ..0 => WATER,
                _ => AIR,
            })
        };
        let mut player = Player::with_eyes_at([0.5, 10.0, 0.5], body());
        let up = Controls { jump: true, ..EAST };
        run(&mut player, &lake, up, 1.5);
        assert!(player.position[1] > -30.0, "sank to {}", player.position[1]);
        run(&mut player, &lake, up, 6.0);
        assert!(player.position[0] > 110.0, "{player:?}");
    }

    /// Walks for some seconds and returns what could be heard.
    fn listen(
        world: &impl Voxels,
        controls: impl Fn(f64) -> Controls,
        rate: f64,
        seconds: f64,
    ) -> Vec<Event> {
        let mut player = standing(world);
        let mut feet = crate::sound::Body::default();
        let mut heard = Vec::new();
        feet.follow(&player.footing(world, Scale::default()), 1.0, |_| {});
        for frame in 0..(rate * seconds) as usize {
            player.update(world, controls(frame as f64 / rate), 1.0 / rate);
            let footing = player.footing(world, Scale::default());
            feet.follow(&footing, (1.0 / rate) as f32, |event| heard.push(event));
        }
        heard
    }

    #[test]
    fn steps_do_not_depend_on_the_frame_rate() {
        let world = wall(100_000, 0);
        let count = |controls: Controls, rate: f64| {
            let heard = listen(&world, |_| controls, rate, 6.0);
            let is_step = |event: &&Event| {
                matches!(
                    event,
                    Event::Step {
                        sound: Sound::StepStone,
                        ..
                    }
                )
            };
            assert_eq!(heard.iter().filter(is_step).count(), heard.len());
            heard.len()
        };
        let sprint = Controls {
            sprint: true,
            ..EAST
        };
        let sneak = Controls {
            sneak: true,
            ..EAST
        };
        for controls in [EAST, sprint, sneak] {
            let [slow, usual, fast] = [25.0, 60.0, 240.0].map(|rate| count(controls, rate));
            assert!(slow.abs_diff(fast) <= 1, "{slow} and {fast}");
            assert!(usual.abs_diff(fast) <= 1, "{usual} and {fast}");
        }
        let [sneaking, walking, sprinting] = [sneak, EAST, sprint].map(|c| count(c, 60.0));
        assert!(sneaking < walking && walking < sprinting);
        assert_eq!(count(Controls::default(), 60.0), 0);
        // Pushing against a wall goes nowhere.
        let heard = listen(&wall(3, 60), |_| EAST, 60.0, 4.0);
        assert!(heard.len() < 3, "{heard:?}");
    }

    #[test]
    fn jumps_are_heard_at_both_ends_and_not_in_between() {
        let world = wall(100_000, 0);
        for rate in [25.0, 60.0, 240.0] {
            let jump = |time: f64| Controls {
                jump: time < 0.05,
                ..EAST
            };
            // A little longer than the jump takes.
            let heard = listen(&world, jump, rate, 0.8);
            let [Event::Jump, Event::Land { force, .. }, ..] = heard[..] else {
                panic!("{heard:?} at {rate} fps");
            };
            assert!((0.4..1.3).contains(&force), "{force} at {rate} fps");
        }
    }

    #[test]
    fn swimming_is_heard_and_has_no_steps() {
        let lake = |[_, y, _]: [i32; 3]| {
            Some(match y {
                _ if y < -80 => STONE,
                ..0 => WATER,
                _ => AIR,
            })
        };
        let mut player = Player::with_eyes_at([0.5, 30.0, 0.5], body());
        let mut feet = crate::sound::Body::default();
        let mut heard = Vec::new();
        for _ in 0..600 {
            player.update(&lake, Controls { jump: true, ..EAST }, 1.0 / 60.0);
            let footing = player.footing(&lake, Scale::default());
            feet.follow(&footing, 1.0 / 60.0, |event| heard.push(event));
        }
        assert!(matches!(heard[0], Event::Splash { .. }), "{heard:?}");
        let strokes = heard.iter().filter(|e| matches!(e, Event::Stroke { .. }));
        assert!(strokes.count() > 3, "{heard:?}");
        // Bobbing up and down at the surface is not a splash each time.
        let splashes = heard.iter().filter(|e| matches!(e, Event::Splash { .. }));
        assert_eq!(splashes.count(), 1, "{heard:?}");
        assert!(!heard.iter().any(|e| matches!(e, Event::Step { .. })));
    }

    #[test]
    fn nothing_happens_until_the_world_is_there() {
        let missing = |_: [i32; 3]| None;
        let mut player = Player::with_eyes_at([0.5, 100.0, 0.5], body());
        let eyes = player.eyes();
        run(&mut player, &missing, EAST, 1.0);
        assert_eq!(player.eyes(), eyes);
    }

    /// Crosses the real terrain, with hills, trees and lakes.
    #[test]
    fn long_walks_do_not_get_stuck() {
        for (seed, start) in [(1, [0, 0]), (1, [3000, -2000]), (7, [0, 0])] {
            let terrain = std::sync::Arc::new(brick_gen::Terrain::with_seed(seed));
            let start = terrain.find_spot(start, None).unwrap();
            let mut builder = Builder::new(terrain.clone(), 8);
            let mut world = World::default();
            let height = terrain.height(start[0], start[1]);
            let eyes = [start[0], height + 60, start[1]].map(f64::from);
            let mut player = Player::with_eyes_at(eyes, body());
            let (mut time, mut turns, mut longest) = (0.0, 0, 0);
            let mut angle = 0.6f64;
            let mut checkpoint = player.position;
            for frame in 0..60 * 60 {
                let focus = Focus {
                    position: player.position.map(|p| p as i32),
                    velocity: [0; 3],
                    at_once: false,
                    rings: 1,
                };
                if frame % 20 == 0 {
                    while let Some(update) = builder.advance(focus) {
                        world.apply(&update);
                        builder.release(update.freed);
                    }
                }
                let voxels = |at| world.find(at);
                let controls = Controls {
                    walk: [angle.cos(), angle.sin()],
                    sprint: true,
                    // Keeps jumping when something is in the way.
                    jump: player.velocity[0].hypot(player.velocity[2]) < body().walk * 0.5,
                    sneak: false,
                };
                let start = std::time::Instant::now();
                player.update(&voxels, controls, 1.0 / 60.0);
                time += start.elapsed().as_secs_f64();
                // May start inside of a tree.
                let settled = frame > 120;
                assert!(
                    !settled || !player.is_stuck(&voxels),
                    "inside something: {player:?}"
                );
                if frame % 120 == 119 {
                    // Turn away from walls that are too high, like a person would.
                    let [x, _, z] = [0, 1, 2].map(|a| player.position[a] - checkpoint[a]);
                    if x.hypot(z) < body().height * 1.7 {
                        angle += 1.9;
                        turns += 1;
                        longest = longest.max(turns);
                    } else {
                        turns = 0;
                    }
                    checkpoint = player.position;
                }
            }
            let average = time / 3600.0 * 1e6;
            println!("seed {seed}: {longest} turns in one place, {average:.0} µs per frame");
            // It takes a few turns to get out from between trees and steep slopes.
            assert!(longest < 10, "no way out after {longest} turns");
            assert!(average < 1000.0);
        }
    }
}
