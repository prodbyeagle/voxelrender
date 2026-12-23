//! Turns the listener with the head, when headphones with motion sensors report where it points.
//!
//! The camera says where the player looks. The head says how the ears are turned from there, so
//! sounds stay where they are when the head moves, and only the camera moves them when the head
//! is still.

use brick_sys::motion::Head;

/// A row-major 3×3 rotation.
pub type Matrix = [f32; 9];

const UP: [f32; 3] = [0.0, 1.0, 0.0];

fn product(a: &Matrix, b: &Matrix) -> Matrix {
    std::array::from_fn(|i| {
        let (row, column) = (i / 3, i % 3);
        (0..3).map(|k| a[row * 3 + k] * b[k * 3 + column]).sum()
    })
}

fn transposed(m: &Matrix) -> Matrix {
    std::array::from_fn(|i| m[(i % 3) * 3 + i / 3])
}

fn apply(m: &Matrix, v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|row| (0..3).map(|k| m[row * 3 + k] * v[k]).sum())
}

/// How the head is turned from where it was at rest.
pub fn relative(rest: &Matrix, now: &Matrix) -> Matrix {
    product(&transposed(rest), now)
}

/// Where the right ear and the front of the listener point in the world, from a head rotation
/// relative to rest and from the camera's horizontal right and ahead.
pub fn axes(
    relative: &Matrix,
    camera_right: [f32; 3],
    camera_ahead: [f32; 3],
) -> ([f32; 3], [f32; 3]) {
    let world = |v: [f32; 3]| -> [f32; 3] {
        std::array::from_fn(|i| camera_right[i] * v[0] + UP[i] * v[1] - camera_ahead[i] * v[2])
    };
    let right = world(apply(relative, [1.0, 0.0, 0.0]));
    let ahead = world(apply(relative, [0.0, 0.0, -1.0]));
    (right, ahead)
}

/// Reads the headphones while head tracking is wanted, and remembers the rest pose.
#[derive(Default)]
pub struct Tracker {
    wanted: bool,
    head: Option<Head>,
    rest: Option<Matrix>,
    /// Wanted, but no connected headphones can report motion.
    pub unavailable: bool,
}

impl Tracker {
    /// Starts or stops reading the headphones. Asking again for the same does nothing.
    pub fn follow(&mut self, wanted: bool) {
        if wanted == self.wanted {
            return;
        }
        *self = Self {
            wanted,
            ..Self::default()
        };
        if wanted {
            self.head = Head::start().ok();
            self.unavailable = self.head.is_none();
            if self.unavailable {
                brick_sys::console::note(
                    "Brickstorm: head tracking is on, but no connected headphones report motion. Connect AirPods, or turn it off.",
                );
            } else {
                brick_sys::console::note("Brickstorm: head tracking started.");
            }
        }
    }

    /// The head is at rest from now on, wherever it points.
    pub fn recentre(&mut self) {
        self.rest = None;
    }

    /// Right and ahead of the listener, if the head is being read.
    pub fn axes(
        &mut self,
        camera_right: [f32; 3],
        camera_ahead: [f32; 3],
    ) -> Option<([f32; 3], [f32; 3])> {
        let now: Matrix = self.head.as_ref()?.rotation()?.map(|v| v as f32);
        let rest = *self.rest.get_or_insert(now);
        Some(axes(&relative(&rest, &now), camera_right, camera_ahead))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDENTITY: Matrix = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0];
    const FORWARD: [f32; 3] = [0.0, 0.0, -1.0];
    const RIGHT: [f32; 3] = [1.0, 0.0, 0.0];

    /// A turn about the vertical axis.
    fn turn(angle: f32) -> Matrix {
        let (sin, cos) = angle.sin_cos();
        [cos, 0.0, sin, 0.0, 1.0, 0.0, -sin, 0.0, cos]
    }

    fn close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5)
    }

    #[test]
    fn a_head_at_rest_leaves_the_camera_alone() {
        let (right, ahead) = axes(&IDENTITY, RIGHT, FORWARD);
        assert!(close(right, RIGHT) && close(ahead, FORWARD));
    }

    #[test]
    fn the_rest_pose_is_taken_away() {
        let rest = turn(0.7);
        let now = turn(0.7 + 0.3);
        let expected = turn(0.3);
        let found = relative(&rest, &now);
        assert!(
            found
                .iter()
                .zip(expected)
                .all(|(a, b)| (a - b).abs() < 1e-5)
        );
    }

    #[test]
    fn a_turned_camera_turns_the_ears_with_it() {
        // Looking east: the right ear points south.
        let (right, ahead) = axes(&IDENTITY, [0.0, 0.0, 1.0], [1.0, 0.0, 0.0]);
        assert!(close(right, [0.0, 0.0, 1.0]) && close(ahead, [1.0, 0.0, 0.0]));
    }

    #[test]
    fn the_axes_stay_square_for_any_head_turn() {
        for step in 0..12 {
            let (right, ahead) = axes(&turn(step as f32 * 0.5), RIGHT, FORWARD);
            let length = |v: [f32; 3]| v.iter().map(|x| x * x).sum::<f32>();
            assert!((length(right) - 1.0).abs() < 1e-5);
            assert!((length(ahead) - 1.0).abs() < 1e-5);
            let across: f32 = right.iter().zip(ahead).map(|(a, b)| a * b).sum();
            assert!(across.abs() < 1e-5);
        }
    }
}
