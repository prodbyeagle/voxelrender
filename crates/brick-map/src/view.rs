//! Where the map is seen from. Positions are in meters, with the height of the map's surface, which
//! is raised at a distance. See `levels`.

use brick_core::{Vec3, math::vec3};

/// Vertical field of view, in radians. Narrow, so that the map looks like a model on a table.
const FIELD: f32 = 0.50;
/// How much of the land's width half the height of the image shows at least...
const HALF_HEIGHT: f32 = 0.42;
/// ...how much more than half of the land, when looking down on it...
const ROOM: f32 = 1.06;
/// ...and how much half the width of the image shows, where windows are narrow.
const HALF_WIDTH: f32 = 0.51;
/// The eye looks at a point this share of the land's width in front of the middle. The near side of
/// the land looks larger than the far one, and would not fit otherwise.
const NEARER: f64 = 0.042;

/// What the map shows, and from which side.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    /// The place in the middle, along x and z.
    pub focus: [f64; 2],
    /// Height that the eye looks at there, about that of the surface. Higher land comes down to it
    /// towards the edge.
    pub height: f32,
    /// How many meters of land there are from one side to the other.
    pub width: f64,
    /// 0 has north at the top. Positive turns the eye right, as for the camera of the game.
    pub yaw: f32,
    /// How steeply it looks down.
    pub pitch: f32,
}

/// A [`View`] in a window of a certain shape.
#[derive(Clone, Copy, Debug)]
pub struct Lens {
    pub eye: [f64; 3],
    /// Reaches the right edge of the image at distance 1. `up` likewise.
    pub right: Vec3,
    pub up: Vec3,
    pub forward: Vec3,
}

impl View {
    /// `aspect` is the width of the image divided by its height.
    pub fn lens(&self, aspect: f32) -> Lens {
        let (sin, cos) = self.yaw.sin_cos();
        let (down, level) = self.pitch.sin_cos();
        let forward = vec3(sin * level, -down, -cos * level);
        let right = vec3(cos, 0.0, sin);
        let half = (FIELD * 0.5).tan();
        let share = HALF_HEIGHT.max(0.5 * ROOM * down).max(HALF_WIDTH / aspect);
        let distance = self.width * f64::from(share / half);
        let [x, y, z] = forward.to_array().map(|c| f64::from(c) * distance);
        let nearer = self.width * NEARER;
        Lens {
            eye: [
                self.focus[0] - x - f64::from(sin) * nearer,
                f64::from(self.height) - y,
                self.focus[1] - z + f64::from(cos) * nearer,
            ],
            right: right * (half * aspect),
            up: right.cross(forward) * half,
            forward,
        }
    }
}

impl Lens {
    /// The direction through a point of the image, from 0 to 1 from the top left.
    pub fn ray(&self, [u, v]: [f32; 2]) -> Vec3 {
        let (x, y) = (u * 2.0 - 1.0, 1.0 - v * 2.0);
        (self.forward + self.right * x + self.up * y).normalized()
    }

    /// Where a point is in the image. `None` if it is behind the eye.
    pub fn project(&self, point: [f64; 3]) -> Option<[f32; 2]> {
        let [x, y, z]: [f32; 3] = std::array::from_fn(|i| (point[i] - self.eye[i]) as f32);
        let offset = vec3(x, y, z);
        let depth = offset.dot(self.forward);
        let along = |axis: Vec3| offset.dot(axis) / axis.dot(axis) / depth;
        (depth > 0.0).then(|| [along(self.right) * 0.5 + 0.5, 0.5 - along(self.up) * 0.5])
    }

    /// Where the ray through a point of the image meets some height, along x and z. `None` if it
    /// does not, or only far away.
    pub fn meets(&self, at: [f32; 2], height: f32) -> Option<[f64; 2]> {
        let ray = self.ray(at);
        let t = (self.eye[1] - f64::from(height)) / f64::from(-ray.y);
        (ray.y < -0.03 && t > 0.0).then(|| {
            [
                self.eye[0] + f64::from(ray.x) * t,
                self.eye[2] + f64::from(ray.z) * t,
            ]
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: View = View {
        focus: [1200.0, -800.0],
        height: 12.0,
        width: 500.0,
        yaw: 0.7,
        pitch: 0.9,
    };

    #[test]
    fn the_focus_stays_where_it_is_when_the_view_turns() {
        for yaw in [0.0, 0.7, 3.0] {
            let lens = View { yaw, ..VIEW }.lens(1.6);
            let at = lens.project([1200.0, 12.0, -800.0]).unwrap();
            assert!((at[0] - 0.5).abs() < 1e-4 && (0.44..0.49).contains(&at[1]));
        }
    }

    #[test]
    fn rays_and_points_agree() {
        let lens = VIEW.lens(1.6);
        for at in [[0.1, 0.9], [0.5, 0.5], [0.8, 0.3]] {
            let [x, z] = lens.meets(at, 12.0).unwrap();
            let back = lens.project([x, 12.0, z]).unwrap();
            assert!((back[0] - at[0]).abs() < 1e-3 && (back[1] - at[1]).abs() < 1e-3);
        }
    }

    #[test]
    fn north_is_up_and_east_is_right() {
        let view = View { yaw: 0.0, ..VIEW };
        let lens = view.lens(1.6);
        let north = lens.project([1200.0, 12.0, -900.0]).unwrap();
        let east = lens.project([1300.0, 12.0, -800.0]).unwrap();
        assert!(north[1] < 0.45 && east[0] > 0.55);
    }

    #[test]
    fn all_of_the_land_fits() {
        for aspect in [0.6, 1.0, 1.6, 2.4] {
            let lens = View { yaw: 0.0, ..VIEW }.lens(aspect);
            for side in [-250.0, 250.0] {
                let [u, _] = lens.project([1200.0 + side, 12.0, -800.0]).unwrap();
                assert!((0.0..1.0).contains(&u), "{aspect}: {u}");
            }
        }
    }
}
