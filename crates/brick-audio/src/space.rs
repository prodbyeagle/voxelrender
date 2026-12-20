//! What reaches each ear from a place in the world.

/// Where the ears are, in meters, and where they point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Listener {
    pub at: [f32; 3],
    pub right: [f32; 3],
    pub ahead: [f32; 3],
}

impl Default for Listener {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            right: [1.0, 0.0, 0.0],
            ahead: [0.0, 0.0, -1.0],
        }
    }
}

/// Where a sound comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Place {
    /// From the listener. The same in both ears.
    Here,
    /// From a direction, as loud as it is however far away. `spread` goes from 0, a point, to 1,
    /// from all around.
    Toward { direction: [f32; 3], spread: f32 },
    /// From a point. At full volume up to `near`, quieter beyond, and silent from `far` on.
    At {
        point: [f32; 3],
        near: f32,
        far: f32,
    },
}

/// What one ear hears.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ear {
    pub gain: f32,
    /// How much later the sound arrives, in seconds.
    pub delay: f32,
    /// The highest frequency that gets around the head, in hertz.
    pub shade: f32,
}

/// The time sound takes to get around a head, in seconds.
pub const LONGEST_DELAY: f32 = 0.000_65;
const OPEN: f32 = 20_000.0;

pub fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// How loud something is at a distance, from 0 to 1.
pub fn loudness(distance: f32, near: f32, far: f32) -> f32 {
    let left = ((far - distance) / (far - near).max(1e-3)).clamp(0.0, 1.0);
    // Fades out completely instead of stopping at an edge.
    near / distance.max(near) * left.sqrt()
}

impl Place {
    /// What arrives at the left and the right ear, and how far the sound has come.
    pub fn ears(&self, listener: &Listener) -> ([Ear; 2], f32) {
        let (direction, gain, spread, distance) = match *self {
            Self::Here => (listener.ahead, 1.0, 1.0, 0.0),
            Self::Toward { direction, spread } => (direction, 1.0, spread, 0.0),
            Self::At { point, near, far } => {
                let offset: [f32; 3] = std::array::from_fn(|i| point[i] - listener.at[i]);
                let distance = dot(offset, offset).sqrt();
                let direction = offset.map(|o| o / distance.max(1e-3));
                // Close by, a source is wider than a point, and one can be in the middle of it.
                let spread = (1.0 - distance / (near * 0.5).max(1e-3)).max(0.0);
                (direction, loudness(distance, near, far), spread, distance)
            }
        };
        let focus = 1.0 - spread.clamp(0.0, 1.0);
        let side = (dot(direction, listener.right) * focus).clamp(-1.0, 1.0);
        let behind = (-dot(direction, listener.ahead) * focus).max(0.0);
        let ear = |toward: f32| {
            // Both ears together are equally loud wherever the sound comes from.
            let share = (0.5 * (1.0 + 0.82 * toward)).sqrt();
            let shade = (OPEN * (-1.9 * (-toward).max(0.0)).exp()).min(OPEN - 9_000.0 * behind);
            Ear {
                gain: gain * share,
                delay: LONGEST_DELAY * (-toward).max(0.0),
                shade,
            }
        };
        ([ear(-side), ear(side)], distance)
    }
}
