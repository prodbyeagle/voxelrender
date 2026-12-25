//! Bends the land for the view: mountains between the eye and the middle duck, so that they never
//! hide what one looks at, and towards the edge, all land comes down to the same height. The shader
//! does the same, see `bent` in `shaders/map.metal`.

use crate::view::View;

/// How high land may be over the middle before it ducks, as a share of the land's radius...
const FREE: f32 = 0.15;
/// ...how much more that is at the near edge, and at the far one.
const NEARER: f32 = 0.16;
const FURTHER: f32 = 1.1;
/// Those are for an eye that looks down this steeply, as height per width. From higher up, less is
/// hidden, and land may be higher.
const SLOPE: f32 = 0.71;
/// Where land starts to come down towards the edge, and where it has, as a share of the radius.
const EDGE: (f32, f32) = (0.58, 0.94);
/// Land that ducks keeps a little of its shape: its top is this much above the limit at most.
const SPRING: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bend {
    focus: [f64; 2],
    radius: f32,
    /// Height that land comes down to.
    pub base: f32,
    /// Level direction from the middle to the eye.
    toward: [f32; 2],
    slope: f32,
}

impl Bend {
    pub fn new(view: &View) -> Self {
        let (sin, cos) = view.yaw.sin_cos();
        Self {
            focus: view.focus,
            radius: (view.width * 0.5) as f32,
            base: view.height,
            toward: [-sin, cos],
            slope: view.pitch.tan().clamp(0.1, 20.0),
        }
    }

    pub fn radius(&self) -> f32 {
        self.radius
    }

    /// The height at which land is shown that is really `top` high, in meters of the map.
    pub fn apply(&self, at: [f64; 2], top: f32) -> f32 {
        let over = top - self.base;
        if over <= 0.0 {
            return top;
        }
        let [x, z] = [0, 1].map(|a| (at[a] - self.focus[a]) as f32 / self.radius);
        let over = over * (1.0 - smoothstep(EDGE.0, EDGE.1, x.hypot(z)));
        let near = x * self.toward[0] + z * self.toward[1];
        let more = if near > 0.0 { NEARER } else { -FURTHER } * near;
        let limit = self.radius * (FREE + more) * self.slope / SLOPE;
        let excess = over - limit;
        if excess <= 0.0 {
            return self.base + over;
        }
        let spring = limit * SPRING;
        self.base + limit + spring * (1.0 - (-excess / spring).exp())
    }
}

pub fn smoothstep(from: f32, to: f32, x: f32) -> f32 {
    let t = ((x - from) / (to - from)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: View = View {
        focus: [100.0, -50.0],
        height: 10.0,
        width: 60.0,
        yaw: 0.0,
        pitch: 0.62,
    };

    #[test]
    fn mountains_do_not_hide_the_middle() {
        let bend = Bend::new(&VIEW);
        // From the south, as the view looks to the north.
        for south in [2.0, 8.0, 16.0, 24.0, 29.0] {
            let top = bend.apply([100.0, -50.0 + south], 80.0);
            // The line from the eye to a point a little behind the middle.
            let sight = 10.0 + (south as f32 + 9.0) * VIEW.pitch.tan();
            assert!(top < sight, "{south}: {top} hides {sight}");
        }
    }

    #[test]
    fn low_land_and_far_mountains_stay() {
        let bend = Bend::new(&VIEW);
        assert_eq!(bend.apply([100.0, -40.0], 4.0), 4.0);
        assert_eq!(bend.apply([100.0, -40.0], 11.0), 11.0);
        assert!(bend.apply([100.0, -65.0], 25.0) > 24.0);
    }

    #[test]
    fn higher_land_stays_higher() {
        let bend = Bend::new(&VIEW);
        for at in [[100.0, -40.0], [110.0, -30.0], [92.0, -55.0]] {
            let tops: Vec<f32> = (0..60).map(|h| bend.apply(at, h as f32)).collect();
            assert!(tops.is_sorted());
        }
    }

    #[test]
    fn the_edge_is_level() {
        let bend = Bend::new(&VIEW);
        for angle in 0..8 {
            let (sin, cos) = (f64::from(angle) * 0.785).sin_cos();
            let at = [100.0 + 29.5 * cos, -50.0 + 29.5 * sin];
            assert!((bend.apply(at, 60.0) - 10.0).abs() < 0.5);
        }
    }
}
