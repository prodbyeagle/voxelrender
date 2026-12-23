//! Keyboard and mouse state, independent of AppKit.

/// Virtual key codes (`kVK_*`). They name physical positions, so WASD works on any layout.
pub mod key {
    pub const A: u16 = 0;
    pub const S: u16 = 1;
    pub const D: u16 = 2;
    pub const F: u16 = 3;
    pub const G: u16 = 5;
    pub const H: u16 = 4;
    pub const C: u16 = 8;
    pub const Q: u16 = 12;
    pub const W: u16 = 13;
    pub const R: u16 = 15;
    pub const P: u16 = 35;
    pub const RETURN: u16 = 36;
    pub const TAB: u16 = 48;
    pub const SPACE: u16 = 49;
    pub const ESCAPE: u16 = 53;
    pub const SHIFT: u16 = 56;
    pub const LEFT: u16 = 123;
    pub const RIGHT: u16 = 124;
    pub const DOWN: u16 = 125;
    pub const UP: u16 = 126;
}

#[derive(Debug)]
pub struct Input {
    keys: [bool; 128],
    pressed: [bool; 128],
    pub buttons: u32,
    /// Where the cursor is, in points from the top left of the window's content.
    pub cursor: (f64, f64),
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
            cursor: (0.0, 0.0),
            mouse_delta: (0.0, 0.0),
            scroll: 0.0,
        }
    }
}

impl Input {
    /// Forgets per-frame state, once a frame has seen it. Held keys and buttons stay held.
    pub fn end_frame(&mut self) {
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

    pub fn held(&self, code: u16) -> bool {
        self.keys.get(code as usize).is_some_and(|k| *k)
    }

    /// Whether the key went down this frame.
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
        input.end_frame();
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
