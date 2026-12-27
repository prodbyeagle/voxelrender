//! What stands in the sky: the sun, the moon, and other galaxies far away. They are balls and discs of
//! voxels, drawn into small pictures that the sky looks up, see `shaders/heaven.metal`. Only the sun is
//! drawn again now and then, as its surface moves.

use crate::sky::turned;
use brick_core::math::vec3;
use brick_core::{Pod, Vec3};
use brick_gpu::{Commands, Device, Format, Pipeline, Texture};

/// Same as in `shaders/common.metal`.
pub const ORBS: usize = 10;
/// In linear light.
const SUN_COLOR: [f32; 3] = [1.0, 0.62, 0.24];
/// Tangents of the angles from the middle to the edge.
const SUN: f32 = 0.068;
const MOON: f32 = 0.075;
/// How far pictures reach, by the radius of what they show. There is a glow around the sun.
const SUN_ROOM: f32 = 2.6;
const ROOM: f32 = 1.1;
/// Width of the pictures of the sun and the moon, and of the others.
const LARGE: usize = 512;
const SMALL: usize = 256;
const SIZE: (usize, usize) = (2 * LARGE + 4 * SMALL, LARGE + BAND_SIZE.1);
/// The picture of the band of dust, which lies below the others. Same as in `shaders/sky.metal`.
const BAND_SIZE: (usize, usize) = (1024, 192);
/// Seconds between two pictures of the sun.
const SUN_STEP: f32 = 0.12;
/// Across the band of dust that the galaxies lie along. Same as `BAND` in `shaders/sky.metal`.
const BAND: Vec3 = vec3(0.2416, -0.8415, -0.4833);
/// How bright the pictures are in the sky.
const LIGHTS: [f32; 3] = [1.8, 1.0, 0.34];

/// `Orb` in `shaders/common.metal`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct OrbView {
    toward: [f32; 4],
    right: [f32; 4],
    tile: [f32; 4],
}

unsafe impl Pod for OrbView {}

/// `HeavenStep` in `shaders/heaven.metal`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Step {
    right: [f32; 4],
    up: [f32; 4],
    forward: [f32; 4],
    color: [f32; 4],
    light: [f32; 4],
    place: [u32; 4],
}

unsafe impl Pod for Step {}

/// Directions are those when the sun rises. Everything turns with the sun.
struct Orb {
    toward: Vec3,
    right: Vec3,
    /// Tangent of the angle from the middle of the picture to its edges.
    size: f32,
    /// From where one looks at its voxels.
    out: Vec3,
    color: [f32; 3],
    room: f32,
}

pub struct Heaven {
    pub pictures: Texture,
    orbs: Vec<Orb>,
    /// When the sun was drawn the last time. `None` before the first picture.
    drawn: Option<f64>,
}

impl Heaven {
    pub fn new(device: &Device) -> Self {
        Self {
            pictures: device.new_texture(Format::Rgba8, SIZE.0, SIZE.1),
            orbs: orbs(),
            drawn: None,
        }
    }

    /// Records drawing the pictures that are due.
    pub fn draw(
        &mut self,
        commands: &mut Commands,
        (pipeline, band): (&Pipeline, &Pipeline),
        seconds: f64,
    ) {
        let is_first = self.drawn.is_none();
        let is_fresh = |at: f64| (0.0..f64::from(SUN_STEP)).contains(&(seconds - at));
        if self.drawn.is_some_and(is_fresh) {
            return;
        }
        self.drawn = Some(seconds);
        if is_first {
            commands.dispatch(band, BAND_SIZE, &[], &[&self.pictures], &0u32);
        }
        for (i, orb) in self
            .orbs
            .iter()
            .enumerate()
            .take(if is_first { ORBS } else { 1 })
        {
            let ([x, y], side) = tile(i);
            let forward = orb.out * -1.0;
            let right = forward.cross(vec3(0.0, 1.0, 0.0)).normalized();
            let up = right.cross(forward);
            // Nearly from where one looks, so that the moon is full but not flat.
            let light = (orb.out + right * 0.25 + up * 0.45).normalized();
            let [r, g, b] = orb.color;
            let step = Step {
                right: right.extend(0.0),
                up: up.extend(0.0),
                forward: forward.extend(0.0),
                color: [r, g, b, orb.room],
                light: light.extend((seconds % 3600.0) as f32),
                place: [x as u32, y as u32, side as u32, i as u32],
            };
            commands.dispatch(pipeline, (side, side), &[], &[&self.pictures], &step);
        }
    }

    /// Where everything is at a time of day, and how much of it there is to look at: the sun, the moon,
    /// and those galaxies that can be in the image. That is where one looks, and the angle from there
    /// to the corners.
    pub fn views(
        &self,
        time: f32,
        angle: f32,
        (forward, reach): (Vec3, f32),
    ) -> ([OrbView; ORBS], usize) {
        let mut views = [OrbView::default(); ORBS];
        let mut count = 0;
        for (i, orb) in self.orbs.iter().enumerate() {
            let toward = turned(orb.toward, time, angle);
            let is_faint = i >= 2;
            // Its corners are further away than its edges.
            let far = reach + (orb.size * 1.5).atan();
            if is_faint && toward.dot(forward) < far.min(3.0).cos() {
                continue;
            }
            let ([x, y], side) = tile(i);
            let widest = (1.0 + 2.0 * orb.size * orb.size).sqrt().recip();
            let light = LIGHTS[i.min(2)];
            views[count] = OrbView {
                toward: toward.extend(widest),
                right: turned(orb.right, time, angle).extend(orb.size),
                tile: [
                    x as f32 / SIZE.0 as f32,
                    y as f32 / SIZE.1 as f32,
                    side as f32,
                    // Galaxies are as faint as stars.
                    if is_faint { -light } else { light },
                ],
            };
            count += 1;
        }
        (views, count)
    }
}

/// The corner and the width of a picture, in pixels.
fn tile(number: usize) -> ([usize; 2], usize) {
    match number {
        0 | 1 => ([number * LARGE, 0], LARGE),
        _ => {
            let (row, column) = ((number - 2) / 4, (number - 2) % 4);
            ([2 * LARGE + column * SMALL, row * SMALL], SMALL)
        }
    }
}

fn orbs() -> Vec<Orb> {
    let sun = vec3(1.0, 0.0, 0.5).normalized();
    let over = vec3(0.0, 1.0, 0.0);
    let ball = |toward: Vec3, size: f32, room: f32, color| Orb {
        toward,
        right: toward.cross(over.cross(sun)).normalized(),
        size: size * room,
        out: vec3(0.5, 0.35, 0.8).normalized(),
        color,
        room,
    };
    let mut orbs = vec![
        ball(sun, SUN, SUN_ROOM, SUN_COLOR),
        // It is up when the sun is not.
        ball(sun * -1.0, MOON, ROOM, [1.0; 3]),
    ];
    let second = sun;
    let first = second.cross(BAND).normalized();
    for (i, color) in GALAXIES.into_iter().enumerate() {
        let i = i as f32;
        let (sin, cos) = (i * 0.81 + (i * 2.3).sin() * 0.25).sin_cos();
        let toward = (first * cos + second * sin + BAND * ((i * 2.4).sin() * 0.35)).normalized();
        let (lean, face) = ((i * 1.7).sin(), 0.25 + 0.6 * (i * 3.1).sin().abs());
        orbs.push(Orb {
            toward,
            right: (toward.cross(BAND).normalized() + BAND * lean).normalized(),
            size: (0.035 + 0.05 * (i * 5.3).sin().abs()) * ROOM,
            out: vec3((i * 2.9).sin(), face, (i * 2.9).cos()).normalized(),
            color,
            room: ROOM,
        });
        let orb = orbs.last_mut().expect("just added");
        orb.right = (orb.right - toward * orb.right.dot(toward)).normalized();
    }
    orbs
}

const GALAXIES: [[f32; 3]; ORBS - 2] = [
    [1.0, 0.36, 0.90],
    [0.45, 0.68, 1.0],
    [1.0, 0.45, 0.20],
    [0.62, 0.42, 1.0],
    [0.40, 0.95, 0.70],
    [1.0, 0.72, 0.58],
    [0.25, 0.42, 1.0],
    [1.0, 0.30, 0.42],
];

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sky::sun_direction;

    #[test]
    fn the_moon_is_opposite_of_the_sun() {
        let device = Device::system_default().expect("no Metal device");
        let heaven = Heaven::new(&device);
        for (time, angle) in [(6.0, 0.0), (13.0, 40.0), (23.0, 200.0)] {
            let sun = sun_direction(time, angle);
            let (views, count) = heaven.views(time, angle, (sun, 4.0));
            assert_eq!(count, ORBS);
            // Only what is in the image, but always the sun and the moon.
            let (_, few) = heaven.views(time, angle, (sun, 0.3));
            assert!((2..ORBS).contains(&few), "{few}");
            let at = |i: usize| vec3(views[i].toward[0], views[i].toward[1], views[i].toward[2]);
            assert!((at(0) - sun).length() < 1e-4);
            assert!((at(1) + sun).length() < 1e-4);
            for view in views {
                let [toward, right] = [view.toward, view.right].map(|v| vec3(v[0], v[1], v[2]));
                assert!((toward.length() - 1.0).abs() < 1e-3);
                assert!((right.length() - 1.0).abs() < 1e-3);
                assert!(toward.dot(right).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn pictures_do_not_overlap() {
        for i in 0..ORBS {
            let ([x, y], side) = tile(i);
            assert!(x + side <= SIZE.0 && y + side <= LARGE);
            for other in 0..i {
                let ([left, top], width) = tile(other);
                let apart = |a: usize, b: usize| a + side <= b || b + width <= a;
                assert!(apart(x, left) || apart(y, top), "{i} and {other}");
            }
        }
    }
}
