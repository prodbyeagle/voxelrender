//! Zooming in with a key held, and the mouse wheel.

use crate::window::POINTS_PER_LINE;

/// How far the view zooms in before the wheel is turned.
const START: f32 = 3.0;
const MOST: f32 = 40.0;
/// What one notch of the wheel changes.
const NOTCH: f32 = 1.1;
/// macOS counts many notches for one quick turn. No frame takes more than this.
const MOST_NOTCHES: f32 = 2.0;
/// How quickly the view follows, per second.
const SPEED: f32 = 12.0;

/// How far the view is zoomed in, as a factor.
pub struct Zoom {
    now: f32,
    /// Where it is heading, while the key is held.
    goal: Option<f32>,
}

impl Default for Zoom {
    fn default() -> Self {
        Self {
            now: 1.0,
            goal: None,
        }
    }
}

impl Zoom {
    /// Takes one frame of input. `scroll` is in points, and positive for a wheel turned up, which
    /// zooms in.
    pub fn update(&mut self, is_held: bool, scroll: f64, seconds: f32) {
        self.goal = is_held.then(|| {
            let notches = (scroll / POINTS_PER_LINE) as f32;
            let change = NOTCH.powf(notches.clamp(-MOST_NOTCHES, MOST_NOTCHES));
            (self.goal.unwrap_or(START) * change).clamp(1.0, MOST)
        });
        // Follows by shares, so that a notch feels the same however far the view is zoomed in.
        let left = self.goal.unwrap_or(1.0) / self.now;
        self.now *= left.powf(1.0 - (-SPEED * seconds).exp());
    }

    /// The field of view for one without zoom, both in radians.
    pub fn fov(&self, fov: f32) -> f32 {
        2.0 * ((fov * 0.5).tan() / self.now).atan()
    }

    /// What to multiply the speed of the mouse with. The picture then moves as far for the same
    /// movement of the hand, however far the view is zoomed in.
    pub fn mouse_speed(&self) -> f32 {
        1.0 / self.now
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Long enough to arrive.
    fn settle(zoom: &mut Zoom, is_held: bool) -> f32 {
        zoom.update(is_held, 0.0, 10.0);
        zoom.now
    }

    #[test]
    fn a_notch_is_a_small_step() {
        let mut zoom = Zoom::default();
        assert!((settle(&mut zoom, true) - START).abs() < 1e-3);
        zoom.update(true, POINTS_PER_LINE, 0.0);
        assert!((settle(&mut zoom, true) - START * NOTCH).abs() < 1e-3);
        zoom.update(true, -POINTS_PER_LINE, 0.0);
        assert!((settle(&mut zoom, true) - START).abs() < 1e-3);
        // Even if macOS makes a lot of it.
        zoom.update(true, 50.0 * POINTS_PER_LINE, 0.0);
        assert!(settle(&mut zoom, true) < START * 1.25);
    }

    #[test]
    fn the_wheel_reaches_both_ends_and_stays_there() {
        let mut zoom = Zoom::default();
        for (scroll, end) in [(POINTS_PER_LINE, MOST), (-POINTS_PER_LINE, 1.0)] {
            (0..60).for_each(|_| zoom.update(true, scroll, 0.01));
            assert!((settle(&mut zoom, true) - end).abs() < 1e-3);
            assert!((settle(&mut zoom, true) - end).abs() < 1e-3);
        }
        assert!((settle(&mut zoom, false) - 1.0).abs() < 1e-3);
    }

    #[test]
    fn the_mouse_slows_down_with_the_view() {
        let mut zoom = Zoom::default();
        assert_eq!(zoom.mouse_speed(), 1.0);
        assert!((zoom.fov(1.2) - 1.2).abs() < 1e-5);
        settle(&mut zoom, true);
        assert!((zoom.mouse_speed() - 1.0 / START).abs() < 1e-3);
        assert!(zoom.fov(1.2) < 0.5);
    }
}
