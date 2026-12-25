//! The direction the eyes see, which follows the camera with a short delay when the setting asks
//! for one. Movement, and everything that is measured from the camera, still uses the camera.

use brick_core::{Vec3, math::vec3};
use brick_render::Camera;
use std::f32::consts::{PI, TAU};

/// Names of directions, clockwise from north.
pub const COMPASS: [&str; 8] = ["N", "NO", "O", "SO", "S", "SW", "W", "NW"];

/// Where the view points, in radians.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub yaw: f32,
    pub pitch: f32,
}

impl Look {
    pub fn of(camera: &Camera) -> Self {
        Self {
            yaw: camera.yaw,
            pitch: camera.pitch,
        }
    }

    /// Moves towards the camera's direction. `lag` is the time in seconds that the view takes to
    /// cover about two thirds of the way. Zero means it is there at once.
    pub fn follow(&mut self, camera: &Camera, seconds: f32, lag: f32) {
        if lag <= 0.0 {
            *self = Self::of(camera);
            return;
        }
        // Follows by shares, so that the delay feels the same at any frame rate.
        let share = 1.0 - (-seconds / lag).exp();
        self.yaw += shortest_turn(camera.yaw - self.yaw) * share;
        self.pitch += (camera.pitch - self.pitch) * share;
    }
}

/// The turn from one angle to another that is no longer than half a circle.
pub fn shortest_turn(angle: f32) -> f32 {
    (angle + PI).rem_euclid(TAU) - PI
}

/// The level direction of going so far ahead and to the right, for somebody who looks along `yaw`.
pub fn walk_direction(yaw: f32, ahead: f32, aside: f32) -> Vec3 {
    let (sin, cos) = yaw.sin_cos();
    vec3(sin * ahead + cos * aside, 0.0, sin * aside - cos * ahead).normalized()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn camera(yaw: f32, pitch: f32) -> Camera {
        Camera {
            position: [0.0; 3],
            yaw,
            pitch,
            fov: 1.0,
        }
    }

    #[test]
    fn without_lag_the_view_is_the_camera() {
        let mut look = Look::of(&camera(0.0, 0.0));
        look.follow(&camera(1.0, -0.5), 0.016, 0.0);
        assert_eq!(look, Look::of(&camera(1.0, -0.5)));
    }

    #[test]
    fn with_lag_it_is_behind_and_then_arrives() {
        let mut look = Look::of(&camera(0.0, 0.0));
        let target = camera(1.0, 0.5);
        look.follow(&target, 0.05, 0.2);
        assert!(look.yaw > 0.0 && look.yaw < 0.5, "{look:?}");
        assert!(look.pitch > 0.0 && look.pitch < 0.25, "{look:?}");
        for _ in 0..200 {
            look.follow(&target, 0.05, 0.2);
        }
        assert!((look.yaw - 1.0).abs() < 1e-4 && (look.pitch - 0.5).abs() < 1e-4);
    }

    #[test]
    fn two_thirds_of_the_way_after_one_lag() {
        let mut look = Look::of(&camera(0.0, 0.0));
        look.follow(&camera(3.0, 0.0), 0.2, 0.2);
        assert!((look.yaw / 3.0 - (1.0 - (-1.0f32).exp())).abs() < 1e-5);
    }

    #[test]
    fn turns_the_short_way_round() {
        let mut look = Look::of(&camera(0.1, 0.0));
        look.follow(&camera(TAU - 0.1, 0.0), 0.05, 0.2);
        // From 0.1 to -0.1 is a turn to the left, not almost a full circle to the right.
        assert!(look.yaw < 0.1, "{look:?}");
    }
}
