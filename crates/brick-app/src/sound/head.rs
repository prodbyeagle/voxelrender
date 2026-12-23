//! Turns the listener with the head, when headphones with motion sensors report where it points.
//!
//! The camera says where the screen looks. The head says how the ears are turned from there, so
//! sounds stay where they are when the head moves.

use brick_core::{info, warn};
use brick_sys::console;
use brick_sys::motion::{Head, Problem};

/// Row by row. Turns directions of the room, where z points up, into directions of the head,
/// where x points right, y ahead and z up.
type Matrix = [f32; 9];

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// Where a direction of the head points in the room.
fn to_room(head: &Matrix, v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| (0..3).map(|k| head[k * 3 + i] * v[k]).sum())
}

/// Where a direction of the room points for the head.
fn to_head(head: &Matrix, v: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| (0..3).map(|k| head[i * 3 + k] * v[k]).sum())
}

/// Where the right ear and the nose point in the world, when the head has turned from `rest` to
/// `now` in front of a camera.
fn axes(
    rest: &Matrix,
    now: &Matrix,
    camera_right: [f32; 3],
    camera_ahead: [f32; 3],
) -> ([f32; 3], [f32; 3]) {
    // The screen stands upright in the room, where the head pointed at rest. Heads are rarely
    // held level, and turning one that is tilted must not count as nodding.
    let [x, y, _] = to_room(rest, [0.0, 1.0, 0.0]);
    let length = x.hypot(y).max(1e-6);
    let ahead = [x / length, y / length, 0.0];
    let up = [0.0, 0.0, 1.0];
    let right = cross(ahead, up);

    let camera_up = cross(camera_right, camera_ahead);
    let world = |v: [f32; 3]| -> [f32; 3] {
        // The turn since rest, applied to what the camera has there.
        let v = to_room(now, to_head(rest, v));
        let (r, u, a) = (dot(v, right), dot(v, up), dot(v, ahead));
        std::array::from_fn(|i| camera_right[i] * r + camera_up[i] * u + camera_ahead[i] * a)
    };
    (world(right), world(ahead))
}

/// Reads the headphones while that is wanted, and remembers how the head was held at rest.
#[derive(Default)]
pub struct Tracker {
    head: Option<Result<Head, Problem>>,
    rest: Option<Matrix>,
}

impl Tracker {
    /// Starts or stops reading the headphones. Asking again for the same does nothing.
    pub fn follow(&mut self, wanted: bool) {
        if wanted == self.head.is_some() {
            return;
        }
        *self = Self::default();
        if wanted {
            let head = Head::start();
            if let Err(problem) = &head {
                warn!("cannot follow the head: {problem:?}");
                console::note(&format!("Cannot follow the head: {problem:?}"));
            }
            self.head = Some(head);
        }
    }

    /// The head is at rest from now on, wherever it points.
    pub fn recentre(&mut self) {
        self.rest = None;
    }

    /// For the debug menu.
    pub fn status(&self) -> &'static str {
        match &self.head {
            None => "",
            Some(Err(Problem::NotOwn)) => "Geht so gestartet nicht",
            Some(Err(Problem::Denied)) => "In den Systemeinstellungen nicht erlaubt",
            Some(Err(Problem::Unsupported)) => "Dieser Mac kann das nicht",
            Some(Ok(_)) if self.rest.is_none() => "Wartet auf Kopfhörer",
            Some(Ok(_)) => "Kopfhörer melden sich",
        }
    }

    /// Where the right ear and the nose point in the world, if headphones say so.
    pub fn axes(
        &mut self,
        camera_right: [f32; 3],
        camera_ahead: [f32; 3],
    ) -> Option<([f32; 3], [f32; 3])> {
        let head = self.head.as_ref()?.as_ref().ok()?;
        let now = head.rotation()?.map(|v| v as f32);
        let rest = *self.rest.get_or_insert_with(|| {
            info!("following the head");
            now
        });
        Some(axes(&rest, &now, camera_right, camera_ahead))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RIGHT: [f32; 3] = [1.0, 0.0, 0.0];
    const AHEAD: [f32; 3] = [0.0, 0.0, -1.0];

    /// A head that is turned to the left by `yaw`, and then nods up by `pitch`.
    fn head(yaw: f32, pitch: f32) -> Matrix {
        let ((sy, cy), (sp, cp)) = (yaw.sin_cos(), pitch.sin_cos());
        let right = [cy, sy, 0.0];
        let ahead = [-sy * cp, cy * cp, sp];
        let up = cross(right, ahead);
        let rows = [right, ahead, up];
        std::array::from_fn(|i| rows[i / 3][i % 3])
    }

    fn is_close(a: [f32; 3], b: [f32; 3]) -> bool {
        a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-3)
    }

    #[test]
    fn a_head_at_rest_hears_like_the_camera() {
        // As AirPods reported it: looking down a little, with gravity along the third column.
        let real = [
            -0.664852, -0.745962, 0.038887, 0.719783, -0.653700, -0.233642, 0.199709, -0.127347,
            0.971545,
        ];
        let (sin, cos) = 0.4f32.sin_cos();
        let camera = [[0.0, 0.0, 1.0], [cos, sin, 0.0]];
        for rest in [real, head(2.0, -0.3)] {
            let (right, ahead) = axes(&rest, &rest, camera[0], camera[1]);
            assert!(is_close(right, camera[0]) && is_close(ahead, camera[1]));
        }
    }

    #[test]
    fn what_is_ahead_moves_to_the_right_ear_when_the_head_turns_left() {
        // Whichever way the room is, and also with the head held low.
        for (yaw, pitch) in [(0.0, 0.0), (2.0, -0.3), (-1.0, 0.2)] {
            let turned = head(yaw + std::f32::consts::FRAC_PI_2, pitch);
            let (right, _) = axes(&head(yaw, pitch), &turned, RIGHT, AHEAD);
            assert!(is_close(right, AHEAD), "{right:?}");
        }
    }

    #[test]
    fn nodding_leaves_both_ears_where_they_are() {
        let (right, ahead) = axes(&head(1.0, -0.2), &head(1.0, 0.3), RIGHT, AHEAD);
        assert!(is_close(right, RIGHT));
        assert!(is_close(ahead, [0.0, 0.5f32.sin(), -0.5f32.cos()]));
    }
}
