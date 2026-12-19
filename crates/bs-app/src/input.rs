//! Keyboard and mouse state, independent of AppKit.

/// Virtual key codes (`kVK_*`). They name physical positions, so WASD works on any layout.
pub mod key {
    pub const ESCAPE: u16 = 53;
    pub const Q: u16 = 12;
}

#[derive(Debug)]
pub struct Input {
    keys: [bool; 128],
    pressed: [bool; 128],
    pub buttons: u32,
    /// Movement since the last frame, in points. Positive y is down.
    pub mouse_delta: (f64, f64),
    pub scroll: f64,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            keys: [false; 128],
            pressed: [false; 128],
            buttons: 0,
            mouse_delta: (0.0, 0.0),
            scroll: 0.0,
        }
    }
}

impl Input {
    /// Forgets per-frame state. Held keys and buttons stay held.
    pub fn begin_frame(&mut self) {
        self.pressed = [false; 128];
        self.mouse_delta = (0.0, 0.0);
        self.scroll = 0.0;
    }

    /// Drops everything held. Needed on focus loss, because the key-up goes to another app.
    pub fn release_all(&mut self) {
        self.keys = [false; 128];
        self.buttons = 0;
    }

    pub fn set_key(&mut self, code: u16, down: bool) {
        if let Some(held) = self.keys.get_mut(code as usize) {
            // Key repeat sends more key-downs; only the first one is a press.
            self.pressed[code as usize] |= down && !*held;
            *held = down;
        }
    }

    pub fn set_button(&mut self, button: usize, down: bool) {
        if button < 32 {
            self.buttons = self.buttons & !(1 << button) | u32::from(down) << button;
        }
    }

    pub fn pressed(&self, code: u16) -> bool {
        self.pressed.get(code as usize).is_some_and(|p| *p)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_repeat_is_one_press() {
        let mut input = Input::default();
        input.set_key(key::Q, true);
        assert!(input.pressed(key::Q));
        input.begin_frame();
        input.set_key(key::Q, true);
        assert!(!input.pressed(key::Q));
        input.release_all();
        input.set_key(key::Q, true);
        assert!(input.pressed(key::Q));
    }

    #[test]
    fn buttons_are_independent() {
        let mut input = Input::default();
        input.set_button(0, true);
        input.set_button(2, true);
        input.set_button(0, false);
        input.set_button(99, true);
        assert_eq!(input.buttons, 0b100);
    }
}
