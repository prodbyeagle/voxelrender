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
    pub const E: u16 = 14;
    pub const R: u16 = 15;
    pub const P: u16 = 35;
    pub const N: u16 = 45;
    pub const M: u16 = 46;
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
    /// What was typed since the last frame, by the layout of the keyboard. `BACKSPACE` for that key.
    pub typed: String,
}

/// What the key for deleting backwards types on macOS.
pub const BACKSPACE: char = '\u{7f}';

impl Default for Input {
    fn default() -> Self {
        Self {
            keys: [false; 128],
            pressed: [false; 128],
            buttons: 0,
            cursor: (0.0, 0.0),
            mouse_delta: (0.0, 0.0),
            scroll: 0.0,
            typed: String::new(),
        }
    }
}

impl Input {
    /// Forgets per-frame state, once a frame has seen it. Held keys and buttons stay held.
    pub fn end_frame(&mut self) {
        self.pressed = [false; 128];
        self.mouse_delta = (0.0, 0.0);
        self.scroll = 0.0;
        self.typed.clear();
    }

    /// Adds what a key typed. Arrows and the like come as characters that nobody can read.
    pub fn add_typed(&mut self, text: &str) {
        let is_readable =
            |c: &char| *c == BACKSPACE || !c.is_control() && !('\u{f700}'..='\u{f8ff}').contains(c);
        self.typed.extend(text.chars().filter(is_readable));
    }

    /// The keys that only change others. While Command is held, the releases of keys do not
    /// arrive, so none of them stays held.
    pub fn set_modifiers(&mut self, shift: bool, command: bool) {
        if command {
            self.keys = [false; 128];
        } else {
            self.set_key(key::SHIFT, shift);
        }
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
    fn command_lets_go_of_all_keys() {
        let mut input = Input::default();
        input.set_key(key::W, true);
        input.set_modifiers(true, true);
        assert!(!input.held(key::W) && !input.held(key::SHIFT));
        input.set_modifiers(true, false);
        assert!(input.held(key::SHIFT));
    }

    #[test]
    fn only_readable_characters_are_typed() {
        let mut input = Input::default();
        input.add_typed("H\u{f700}ö\r\u{1b}h\u{7f}");
        assert_eq!(input.typed, "Höh\u{7f}");
        input.end_frame();
        assert_eq!(input.typed, "");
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
