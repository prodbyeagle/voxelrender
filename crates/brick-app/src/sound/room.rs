//! What is close around the listener: looks along rays through the voxels that are loaded.

use super::bank::{Sound, step_on};
use brick_core::math::smoothstep;
use brick_world::{Voxel, materials::*};
use std::sync::LazyLock;

pub const RAYS: usize = 64;
/// Rays per frame. All of them take 16 frames.
const PER_FRAME: usize = 4;
/// How far they look, in meters, and how far they go in each step, in voxels.
const REACH: f32 = 40.0;
const STEP: f32 = 1.5;
/// Closer than this, two pieces of lava are the same one, in meters.
const SAME: f32 = 4.0;
/// Lava further away than this is forgotten, in meters.
const SPOT_REACH: f32 = 20.0;
const MOST_SPOTS: usize = 16;
/// How long things are remembered that were not seen again, in seconds.
const MEMORY: f32 = 12.0;
/// How quickly the impression of a room follows, per second.
const SPEED: f32 = 2.5;

/// A piece of lava that was seen.
#[derive(Clone, Copy, Debug)]
pub struct Spot {
    /// In meters.
    pub at: [f32; 3],
    age: f32,
}

pub struct Room {
    /// How far each ray got, in meters, if something stopped it.
    hits: [Option<f32>; RAYS],
    next: usize,
    /// How closed it is, from 0, outside, to 1, in a cave.
    pub closed: f32,
    /// How far away the walls are, in meters.
    pub size: f32,
    pub spots: Vec<Spot>,
}

impl Default for Room {
    fn default() -> Self {
        Self {
            hits: [None; RAYS],
            next: 0,
            closed: 0.0,
            size: REACH,
            spots: Vec::new(),
        }
    }
}

/// Directions that are evenly spread over a sphere.
static DIRECTIONS: LazyLock<[[f32; 3]; RAYS]> = LazyLock::new(|| {
    std::array::from_fn(|i| {
        let y = 1.0 - (i as f32 + 0.5) * 2.0 / RAYS as f32;
        let (sin, cos) = (i as f32 * 2.399_963).sin_cos();
        let flat = (1.0 - y * y).sqrt();
        [cos * flat, y, sin * flat]
    })
});

/// Whether sound bounces off it. Trees let it pass.
fn reflects(voxel: Voxel) -> bool {
    let is_tree = matches!(
        step_on(voxel),
        None | Some(Sound::StepWood | Sound::StepLeaves | Sound::StepMushroom)
    );
    !is_tree
}

impl Room {
    /// Looks along a few more rays. `eye` is in voxels that are `meters` wide.
    pub fn look(
        &mut self,
        world: &impl Fn([i32; 3]) -> Option<Voxel>,
        eye: [f64; 3],
        meters: f32,
        seconds: f32,
    ) {
        for _ in 0..PER_FRAME {
            let i = self.next;
            self.next = (i + 1) % RAYS;
            let ray = DIRECTIONS[i];
            let steps = (REACH / (meters * STEP)) as usize;
            self.hits[i] = None;
            for step in 1..steps {
                let t = step as f32 * STEP;
                let at: [f64; 3] = std::array::from_fn(|a| eye[a] + f64::from(ray[a] * t));
                let Some(voxel) = world(at.map(|c| c.floor() as i32)) else {
                    break;
                };
                if !reflects(voxel) {
                    continue;
                }
                self.hits[i] = Some(t * meters);
                if voxel == LAVA && t * meters < SPOT_REACH {
                    self.note(at.map(|c| (c * f64::from(meters)) as f32));
                }
                break;
            }
        }
        // The ground is everywhere. What matters is whether there is something above and around.
        let (mut upper, mut count, mut sum) = (0.0, 0.0, 0.0);
        for (_, hit) in DIRECTIONS
            .iter()
            .zip(&self.hits)
            .filter(|(ray, _)| ray[1] > 0.1)
        {
            upper += 1.0;
            if let Some(distance) = hit {
                count += 1.0;
                sum += distance;
            }
        }
        let closed = smoothstep(0.4, 0.85, count / upper);
        let follow = 1.0 - (-SPEED * seconds).exp();
        self.closed += (closed - self.closed) * follow;
        if count > 0.0 {
            self.size += (sum / count - self.size) * follow;
        }

        let eye = eye.map(|c| (c * f64::from(meters)) as f32);
        self.spots.iter_mut().for_each(|spot| spot.age += seconds);
        self.spots
            .retain(|spot| spot.age < MEMORY && distance(spot.at, eye) < SPOT_REACH);
    }

    fn note(&mut self, at: [f32; 3]) {
        let known = |spot: &&mut Spot| distance(spot.at, at) < SAME;
        if let Some(spot) = self.spots.iter_mut().find(known) {
            spot.age = 0.0;
        } else if self.spots.len() < MOST_SPOTS {
            self.spots.push(Spot { at, age: 0.0 });
        }
    }

    /// How much is in the way of what comes from a direction, from 0 to 1.
    pub fn blocks(&self, toward: [f32; 3]) -> f32 {
        let (mut sum, mut total) = (0.0, 1e-6);
        for (ray, hit) in DIRECTIONS.iter().zip(&self.hits) {
            // What is far away gets around hills. The ground below says nothing.
            if ray[1] < -0.05 {
                continue;
            }
            let along: f32 = (0..3).map(|a| ray[a] * toward[a]).sum();
            let weight = along.max(0.0).powi(6);
            total += weight;
            sum += weight * hit.map_or(0.0, |t| (1.4 - t / 15.0).clamp(0.0, 1.0));
        }
        sum / total
    }

    /// Where water can drip from: something overhead that a ray has hit.
    pub fn ceiling(&self, i: usize) -> Option<[f32; 3]> {
        let i = i % RAYS;
        let ray = DIRECTIONS[i];
        let t = self.hits[i].filter(|_| ray[1] > 0.1)?;
        // Drops are heard where they land, about as far away.
        Some([ray[0] * t, -0.3, ray[2] * t])
    }
}

pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    let square = |i: usize| (a[i] - b[i]) * (a[i] - b[i]);
    (square(0) + square(1) + square(2)).sqrt()
}

#[cfg(test)]
mod tests {
    use super::*;

    const METERS: f32 = 0.075;

    fn look(world: &impl Fn([i32; 3]) -> Option<Voxel>) -> Room {
        let mut room = Room::default();
        (0..300).for_each(|_| room.look(world, [0.5; 3], METERS, 1.0 / 60.0));
        room
    }

    #[test]
    fn caves_are_closed_and_land_and_forests_are_open() {
        let land = look(&|[_, y, _]| Some(if y < -5 { GRASS } else { AIR }));
        assert!(land.closed < 0.01);
        let canopy = look(&|[_, y, _]| Some(if y > 40 { LEAVES } else { AIR }));
        assert!(canopy.closed < 0.01);
        let cave = |radius: i32| {
            move |[x, y, z]: [i32; 3]| {
                let inside = x * x + y * y + z * z < radius * radius;
                Some(if inside { AIR } else { STONE })
            }
        };
        let (small, large) = (look(&cave(30)), look(&cave(200)));
        assert!(small.closed > 0.95 && large.closed > 0.95);
        assert!((small.size - 30.0 * METERS).abs() < 0.2, "{}", small.size);
        assert!((large.size - 200.0 * METERS).abs() < 0.5, "{}", large.size);
    }

    #[test]
    fn walls_block_what_is_behind_them_only() {
        let room = look(&|[x, y, _]| Some(if y < -5 || x > 20 { STONE } else { AIR }));
        assert!(room.blocks([1.0, 0.0, 0.0]) > 0.8);
        assert!(room.blocks([-1.0, 0.0, 0.0]) < 0.1);
    }

    #[test]
    fn lava_is_found_and_forgotten_when_far_away() {
        let mut room = look(&|[_, y, _]| Some(if y < -20 { LAVA } else { AIR }));
        assert!(!room.spots.is_empty() && room.spots.len() <= MOST_SPOTS);
        // Flying off quickly leaves it behind at once.
        room.look(&|_| Some(AIR), [1000.0, 0.0, 0.0], METERS, 1.0 / 60.0);
        assert!(room.spots.is_empty());
    }
}
