//! Controls that stack from top to bottom inside a panel.

use crate::{Align, Color, Fill, Painter, Rect, Style, Vec2, theme};
use brick_gpu::{Commands, Device, Texture};

/// What the user did since the last frame. Positions are in points from the top left.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub cursor: Vec2,
    /// Whether the main mouse button is held.
    pub pressed: bool,
    /// Whether the other one is.
    pub reset_pressed: bool,
    pub scroll: f32,
    /// Keyboard: -1 selects the control above, 1 the one below.
    pub move_focus: i32,
    /// Keyboard: changes the selected control by this many steps.
    pub change: i32,
    /// Keyboard: resets the selected control.
    pub reset: bool,
    /// Keyboard: presses the selected button.
    pub activate: bool,
}

/// What the user did to a control, for giving an answer that can be heard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feedback {
    /// Pressed a button, or chose something.
    Pressed,
    SwitchedOn,
    SwitchedOff,
    /// Moved a slider by at least a step.
    Moved,
}

pub struct Slider<'a> {
    pub label: &'a str,
    /// The value as shown to the user.
    pub text: &'a str,
    pub range: (f32, f32),
    pub step: f32,
    /// A right click goes back to this.
    pub default: f32,
}

/// Diameter of a slider's knob.
const KNOB: f32 = 12.0;

/// What happened to a control, as reported by [`Ui::control`].
struct Response {
    row: Rect,
    /// 0 to 1, for a smooth highlight.
    glow: f32,
    /// Whether it was clicked in this frame.
    clicked: bool,
    /// Whether the mouse went down on it and has not been released yet.
    held: bool,
    reset: bool,
    /// Steps to change the value by.
    change: i32,
    /// Whether it was chosen with the keyboard.
    activated: bool,
}

pub struct Ui {
    pub painter: Painter,
    input: Input,
    last: Input,
    seconds: f32,
    /// Counts the controls of this frame. A control's number is how it is told apart.
    count: usize,
    /// The control that the mouse went down on.
    active: Option<usize>,
    /// The control that the keyboard changes, once it has been used.
    focus: Option<usize>,
    /// How far each control's highlight and switch have moved.
    motion: Vec<[f32; 2]>,
    /// Where the next control goes.
    row: Rect,
    /// Where controls can be clicked.
    view: Rect,
    scroll: f32,
    /// Where scrolling is headed. The view follows smoothly.
    scroll_goal: f32,
    /// Height of everything in the panel, as of the last frame.
    content_height: f32,
    /// From the middle of a slider's knob to where the mouse grabbed it.
    grab: f32,
    feedback: Option<Feedback>,
}

impl Ui {
    pub fn new(device: &Device) -> Result<Self, String> {
        Ok(Self {
            painter: Painter::new(device)?,
            input: Input::default(),
            last: Input::default(),
            seconds: 0.0,
            count: 0,
            active: None,
            focus: None,
            motion: Vec::new(),
            row: Rect::default(),
            view: Rect::default(),
            scroll: 0.0,
            scroll_goal: 0.0,
            content_height: 0.0,
            grab: 0.0,
            feedback: None,
        })
    }

    /// Starts a new frame. `scale` is the number of pixels per point, `seconds` the time passed.
    pub fn begin(&mut self, input: Input, scale: f32, seconds: f32) {
        self.painter.begin(scale);
        self.last = std::mem::replace(&mut self.input, input);
        self.seconds = seconds;
        if !self.input.pressed {
            self.active = None;
        }
        let count = std::mem::take(&mut self.count);
        if self.input.move_focus != 0 && count > 0 {
            let step = self.input.move_focus as isize;
            self.focus = Some(match self.focus {
                Some(focus) => (focus as isize + step).rem_euclid(count as isize) as usize,
                None => 0,
            });
        }
    }

    /// Forgets which control was selected. For when other controls take their place.
    pub fn forget_focus(&mut self) {
        self.focus = None;
        self.active = None;
        self.motion.clear();
    }

    /// What the user did since the last call.
    pub fn take_feedback(&mut self) -> Option<Feedback> {
        self.feedback.take()
    }

    /// Records drawing the interface over `target`.
    pub fn render(&self, commands: &mut Commands, target: &Texture) {
        self.painter.render(commands, target);
    }

    /// A panel with a title. Its contents scroll if they do not fit. Only one per frame may hold
    /// controls.
    pub fn panel(&mut self, title: &str, hint: &str, area: Rect, contents: impl FnOnce(&mut Self)) {
        self.backdrop(area);
        let middle = area.y + theme::TITLE * 0.5 + 2.0;
        let left = area.x + theme::PADDING;
        let right = area.x + area.width - theme::PADDING;
        let painter = &mut self.painter;
        painter.text(
            title,
            [left, middle],
            Style::Title,
            Align::Left,
            theme::TEXT,
        );
        let dim = theme::TEXT_DIM;
        painter.text(hint, [right, middle], Style::Small, Align::Right, dim);

        self.view = Rect::new(
            area.x,
            area.y + theme::TITLE,
            area.width,
            area.height - theme::TITLE - 8.0,
        );
        if self.view.contains(self.input.cursor) {
            self.scroll_goal -= self.input.scroll;
        }
        // Limit it before drawing, or the panel would jump back at its ends.
        let hidden = (self.content_height - self.view.height).max(0.0);
        self.scroll_goal = self.scroll_goal.clamp(0.0, hidden);
        self.scroll += (self.scroll_goal - self.scroll) * (1.0 - (-self.seconds * 22.0).exp());
        self.scroll = self.scroll.clamp(0.0, hidden);
        self.row = Rect::new(left, self.view.y - self.scroll, right - left, theme::ROW);
        let start = self.row.y;
        self.painter.set_clip(Some(self.view));
        contents(self);
        self.painter.set_clip(None);

        self.content_height = self.row.y - start;
        let height = self.content_height;
        if hidden > 0.0 {
            let share = self.view.height / height;
            let y = self.view.y + self.view.height * self.scroll / height;
            let bar = Rect::new(area.x + area.width - 7.0, y, 3.0, self.view.height * share);
            self.fill(bar, theme::RAISED, 1.5);
        }
    }

    /// Controls on top of each other, without a panel around them. Takes its place: only one of
    /// both per frame may hold controls.
    pub fn column(&mut self, area: Rect, contents: impl FnOnce(&mut Self)) {
        self.view = area;
        self.scroll = 0.0;
        self.scroll_goal = 0.0;
        self.row = Rect {
            height: theme::ROW,
            ..area
        };
        contents(self);
    }

    /// The background of a panel, without anything on it.
    pub fn backdrop(&mut self, area: Rect) {
        let shadow = Rect::new(area.x, area.y + 5.0, area.width, area.height);
        self.painter.rect(shadow, theme::SHADOW);
        self.painter.rect(area, theme::PANEL);
    }

    fn fill(&mut self, rect: Rect, color: Color, radius: f32) {
        let fill = Fill {
            color,
            radius,
            ..Fill::default()
        };
        self.painter.rect(rect, fill);
    }

    /// Takes up room for a row of the given height.
    fn next_row(&mut self, height: f32) -> Rect {
        let row = Rect { height, ..self.row };
        self.row.y += height;
        row
    }

    /// Leaves some room.
    pub fn space(&mut self, height: f32) {
        self.next_row(height);
    }

    /// Takes up a row of the given height and returns where it is, for drawing something of one's
    /// own with [`Ui::painter`]. It cannot be clicked.
    pub fn reserve(&mut self, height: f32) -> Rect {
        self.next_row(height)
    }

    /// Two pieces of text at the ends of a row.
    pub fn line(&mut self, left: &str, right: &str) {
        let row = self.next_row(24.0);
        let y = row.y + row.height * 0.5;
        let dim = theme::TEXT_DIM;
        self.painter
            .text(left, [row.x, y], Style::Body, Align::Left, dim);
        let end = [row.x + row.width, y];
        self.painter
            .text(right, end, Style::Strong, Align::Right, theme::TEXT);
    }

    /// A title for the controls below it.
    pub fn heading(&mut self, text: &str) {
        let row = self.next_row(34.0);
        let at = [row.x, row.y + 21.0];
        self.painter
            .text(text, at, Style::Strong, Align::Left, theme::ACCENT);
    }

    /// Handles the mouse and keyboard for a control that fills a row, and highlights it.
    fn control(&mut self) -> Response {
        self.control_of_height(theme::ROW)
    }

    fn control_of_height(&mut self, height: f32) -> Response {
        let id = self.count;
        self.count += 1;
        if self.motion.len() <= id {
            // Starts where it belongs: a negative value is replaced below or by the control.
            self.motion.resize(id + 1, [0.0, -1.0]);
        }
        let row = self.next_row(height);
        let over = self.view.contains(self.input.cursor) && row.contains(self.input.cursor);
        let hovered = over && self.active.is_none_or(|active| active == id);
        let clicked = hovered && self.input.pressed && !self.last.pressed;
        if clicked {
            self.active = Some(id);
            self.focus = None;
        }
        let focused = self.focus == Some(id);
        if focused && self.input.move_focus != 0 {
            // Scroll just far enough to show it.
            let above = self.view.y - row.y;
            let below = row.y + row.height - self.view.y - self.view.height;
            self.scroll_goal = self.scroll + below.max(0.0) - above.max(0.0);
        }
        let held = self.active == Some(id);
        let lit = hovered || held || focused;
        let glow = self.approach(id, 0, f32::from(lit));
        let [r, g, b, a] = theme::HOVER;
        self.fill(
            Rect::new(row.x - 8.0, row.y, row.width + 16.0, row.height),
            [r, g, b, a * glow * if focused { 2.2 } else { 1.0 }],
            8.0,
        );
        Response {
            row,
            glow,
            clicked,
            held,
            reset: hovered && self.input.reset_pressed && !self.last.reset_pressed
                || focused && self.input.reset,
            change: if focused { self.input.change } else { 0 },
            activated: focused && self.input.activate,
        }
    }

    /// Moves one of a control's values smoothly towards a goal and returns it.
    fn approach(&mut self, id: usize, which: usize, goal: f32) -> f32 {
        let value = &mut self.motion[id][which];
        if *value < 0.0 {
            *value = goal;
        }
        *value += (goal - *value) * (1.0 - (-self.seconds * 18.0).exp());
        *value
    }

    fn label(&mut self, row: Rect, text: &str) {
        let at = [row.x, row.y + row.height * 0.5];
        self.painter
            .text(text, at, Style::Body, Align::Left, theme::TEXT);
    }

    /// A number between two limits.
    pub fn slider(&mut self, slider: &Slider, value: &mut f32) {
        let response = self.control();
        let row = response.row;
        let (min, max) = slider.range;
        let middle = row.y + row.height * 0.5;
        // The label takes the left part, and the value the last bit.
        let track = Rect::new(
            row.x + row.width * 0.42,
            middle - 2.0,
            row.width * 0.37,
            4.0,
        );

        let center = |value: f32| track.x + track.width * (value - min) / (max - min);
        if response.clicked {
            // Grabbing the knob off its middle must not move it.
            let gap = self.input.cursor[0] - center(value.clamp(min, max));
            self.grab = if gap.abs() < KNOB { gap } else { 0.0 };
        }
        let mut wanted = None;
        if response.reset {
            wanted = Some(slider.default);
        } else if response.change != 0 {
            wanted = Some(*value + response.change as f32 * slider.step);
        } else if response.held && (response.clicked || self.input.cursor != self.last.cursor) {
            let share = (self.input.cursor[0] - self.grab - track.x) / track.width;
            // Clicking on the label only selects the control.
            if share > -0.06 || !response.clicked {
                wanted = Some(min + (max - min) * share.clamp(0.0, 1.0));
            }
        }
        if let Some(wanted) = wanted {
            let steps = ((wanted - min) / slider.step).round();
            let before = std::mem::replace(value, (min + steps * slider.step).clamp(min, max));
            if *value != before {
                self.feedback = Some(Feedback::Moved);
            }
        }

        self.label(row, slider.label);
        let share = ((*value - min) / (max - min)).clamp(0.0, 1.0);
        let filled = Rect {
            width: track.width * share,
            ..track
        };
        self.fill(track, theme::GROOVE, 2.0);
        self.fill(filled, theme::ACCENT, 2.0);
        let size = KNOB + 3.0 * response.glow;
        let center = track.x + filled.width;
        self.knob(center, middle, size);
        let end = [row.x + row.width, middle];
        self.painter
            .text(slider.text, end, Style::Body, Align::Right, theme::TEXT_DIM);
    }

    fn knob(&mut self, x: f32, y: f32, size: f32) {
        let knob = Rect::new(x - size * 0.5, y - size * 0.5, size, size);
        let shadow = Fill {
            color: [0.0, 0.0, 0.0, 0.4],
            radius: size,
            softness: 3.0,
            ..Fill::default()
        };
        self.painter.rect(
            Rect {
                y: knob.y + 1.0,
                ..knob
            },
            shadow,
        );
        self.fill(knob, theme::KNOB, size);
    }

    /// Something that is on or off.
    pub fn switch(&mut self, label: &str, on: &mut bool, default: bool) {
        let id = self.count;
        let response = self.control();
        let before = *on;
        if response.clicked {
            *on = !*on;
        }
        if response.change != 0 {
            *on = response.change > 0;
        }
        if response.reset {
            *on = default;
        }
        if *on != before {
            self.feedback = Some(if *on {
                Feedback::SwitchedOn
            } else {
                Feedback::SwitchedOff
            });
        }
        let row = response.row;
        self.label(row, label);
        let slide = self.approach(id, 1, f32::from(*on));
        let (width, height) = (36.0, 20.0);
        let middle = row.y + row.height * 0.5;
        let track = Rect::new(
            row.x + row.width - width,
            middle - height * 0.5,
            width,
            height,
        );
        let color = std::array::from_fn(|i| {
            theme::GROOVE[i] + (theme::ACCENT[i] - theme::GROOVE[i]) * slide
        });
        self.fill(track, color, height);
        let travel = width - height;
        self.knob(
            track.x + height * 0.5 + travel * slide,
            middle,
            height - 4.0,
        );
    }

    /// One of a few options, all visible at once.
    pub fn choice(&mut self, label: &str, options: &[&str], chosen: &mut usize, default: usize) {
        let id = self.count;
        let widest = options
            .iter()
            .map(|option| self.painter.measure(option, Style::Small))
            .fold(0.0, f32::max);
        // Names that would run into each other get a line of their own below the label.
        let fits = (widest + 4.0) * options.len() as f32 <= self.row.width * 0.70;
        let lines = if fits { 1.0 } else { 2.0 };
        let response = self.control_of_height(theme::ROW * lines);
        let row = response.row;
        let first = Rect {
            height: theme::ROW,
            ..row
        };
        self.label(first, label);
        let left = if fits { row.width * 0.30 } else { 0.0 };
        let track = Rect::new(
            row.x + left,
            row.y + row.height - theme::ROW + 4.0,
            row.width - left,
            theme::ROW - 8.0,
        );
        let width = track.width / options.len() as f32;
        let last = options.len() - 1;
        let before = *chosen;
        if response.clicked && track.contains(self.input.cursor) {
            *chosen = ((self.input.cursor[0] - track.x) / width) as usize;
        }
        if response.change != 0 {
            *chosen = chosen.saturating_add_signed(response.change.signum() as isize);
        }
        if response.reset {
            *chosen = default;
        }
        *chosen = (*chosen).min(last);
        self.note_choice(before, *chosen);

        self.fill(track, theme::GROOVE, 7.0);
        let slide = self.approach(id, 1, *chosen as f32);
        let marked = Rect::new(track.x + width * slide, track.y, width, track.height).inset(2.0);
        self.fill(marked, theme::RAISED, 5.5);
        for (i, option) in options.iter().enumerate() {
            let at = [
                track.x + width * (i as f32 + 0.5),
                track.y + track.height * 0.5,
            ];
            let color = if i == *chosen {
                theme::TEXT
            } else {
                theme::TEXT_DIM
            };
            self.painter
                .text(option, at, Style::Small, Align::Center, color);
        }
    }

    fn note_choice(&mut self, before: usize, after: usize) {
        if before != after {
            self.feedback = Some(Feedback::Pressed);
        }
    }

    /// Chooses between pages of controls.
    pub fn tabs(&mut self, names: &[&str], chosen: &mut usize) {
        let id = self.count;
        let response = self.control_of_height(40.0);
        let track = Rect {
            y: response.row.y + 3.0,
            height: response.row.height - 6.0,
            ..response.row
        };
        let width = track.width / names.len() as f32;
        let before = *chosen;
        if response.clicked {
            *chosen = ((self.input.cursor[0] - track.x) / width).max(0.0) as usize;
        }
        *chosen = chosen.saturating_add_signed(response.change.signum() as isize);
        *chosen = (*chosen).min(names.len() - 1);
        self.note_choice(before, *chosen);
        self.fill(track, theme::GROOVE, 9.0);
        let slide = self.approach(id, 1, *chosen as f32);
        let marked = Rect::new(track.x + width * slide, track.y, width, track.height).inset(3.0);
        self.fill(marked, theme::ACCENT, 7.0);
        for (i, name) in names.iter().enumerate() {
            let x = track.x + width * (i as f32 + 0.5);
            let at = [x, track.y + track.height * 0.5];
            self.painter
                .text(name, at, Style::Strong, Align::Center, theme::TEXT);
        }
    }

    /// A large button. Returns whether it was clicked.
    pub fn button(&mut self, label: &str) -> bool {
        let response = self.control_of_height(50.0);
        let row = response.row;
        let grow = 2.0 * response.glow;
        let button = Rect::new(row.x, row.y + 4.0, row.width, row.height - 8.0).inset(-grow);
        let fill = Fill {
            radius: 11.0,
            ..theme::PANEL
        };
        self.painter.rect(button, fill);
        let [r, g, b, _] = theme::ACCENT;
        self.fill(button, [r, g, b, 0.85 * response.glow], 11.0);
        let at = [row.x + row.width * 0.5, row.y + row.height * 0.5];
        self.painter
            .text(label, at, Style::Strong, Align::Center, theme::TEXT);
        let pressed = response.clicked || response.activated;
        if pressed {
            self.feedback = Some(Feedback::Pressed);
        }
        pressed
    }

    /// An entry of a list, with room for a picture at its left end. Returns where that goes, and
    /// whether the entry was clicked.
    pub fn item(&mut self, label: &str, detail: &str, is_marked: bool) -> (Rect, bool) {
        const HEIGHT: f32 = 38.0;
        const PICTURE: f32 = 22.0;
        let response = self.control_of_height(HEIGHT);
        let row = response.row;
        let middle = row.y + row.height * 0.5;
        let color = if is_marked {
            theme::ACCENT
        } else {
            theme::TEXT
        };
        let end = [row.x + row.width, middle];
        let dim = theme::TEXT_DIM;
        self.painter
            .text(detail, end, Style::Small, Align::Right, dim);
        let at = [row.x + PICTURE + 12.0, middle];
        self.painter
            .text(label, at, Style::Body, Align::Left, color);
        let pressed = response.clicked || response.activated;
        if pressed {
            self.feedback = Some(Feedback::Pressed);
        }
        let picture = Rect::new(row.x, middle - PICTURE * 0.5, PICTURE, PICTURE);
        (picture, pressed)
    }

    /// One of several pictures, `across` of them in each row. `draw` draws one into a square.
    pub fn pictures(
        &mut self,
        (count, across): (usize, usize),
        chosen: &mut usize,
        mut draw: impl FnMut(&mut Painter, usize, Rect),
    ) {
        const GAP: f32 = 6.0;
        let width = (self.row.width + GAP) / across as f32;
        let rows = count.div_ceil(across);
        let response = self.control_of_height(width * rows as f32);
        let before = *chosen;
        for i in 0..count {
            let place = Rect::new(
                response.row.x + width * (i % across) as f32,
                response.row.y + width * (i / across) as f32 + GAP * 0.5,
                width - GAP,
                width - GAP,
            );
            let hovered = place.contains(self.input.cursor) && response.glow > 0.0;
            if response.clicked && hovered {
                *chosen = i;
            }
            let color = match () {
                () if i == *chosen => theme::ACCENT,
                () if hovered => theme::RAISED,
                () => theme::GROOVE,
            };
            self.fill(place, color, 8.0);
            draw(&mut self.painter, i, place.inset(place.width * 0.2));
        }
        if response.change != 0 {
            let next = *chosen as isize + response.change.signum() as isize;
            *chosen = next.rem_euclid(count.max(1) as isize) as usize;
        }
        self.note_choice(before, *chosen);
    }

    /// Text that can be changed. Whoever shows it takes care of what is typed. Returns whether it
    /// was clicked.
    pub fn field(&mut self, text: &str, is_editing: bool) -> bool {
        let response = self.control_of_height(40.0);
        let row = response.row;
        let area = Rect::new(row.x, row.y + 4.0, row.width, row.height - 8.0);
        let fill = Fill {
            color: theme::GROOVE,
            radius: 8.0,
            border: theme::ACCENT,
            border_width: if is_editing { 1.5 } else { 0.0 },
            ..Fill::default()
        };
        self.painter.rect(area, fill);
        let middle = area.y + area.height * 0.5;
        let left = area.x + 10.0;
        self.painter.text(
            text,
            [left, middle],
            Style::Strong,
            Align::Left,
            theme::TEXT,
        );
        if is_editing {
            let end = left + self.painter.measure(text, Style::Strong) + 1.0;
            let caret = Rect::new(end, middle - 8.0, 1.5, 16.0);
            self.fill(caret, theme::ACCENT, 0.0);
        }
        response.clicked || response.activated
    }

    /// Buttons side by side. Returns the number of the one that was clicked.
    pub fn buttons(&mut self, labels: &[&str]) -> Option<usize> {
        const GAP: f32 = 8.0;
        let response = self.control();
        let row = response.row;
        let count = labels.len() as f32;
        let width = (row.width - GAP * (count - 1.0)) / count;
        let mut clicked = None;
        for (i, label) in labels.iter().enumerate() {
            let x = row.x + (width + GAP) * i as f32;
            let button = Rect::new(x, row.y + 3.0, width, row.height - 6.0);
            let hovered = button.contains(self.input.cursor) && response.glow > 0.0;
            if response.clicked && hovered {
                clicked = Some(i);
            }
            let color = if hovered {
                theme::RAISED
            } else {
                theme::GROOVE
            };
            self.fill(button, color, 7.0);
            let at = [x + width * 0.5, row.y + row.height * 0.5];
            self.painter
                .text(label, at, Style::Small, Align::Center, theme::TEXT);
        }
        // With the keyboard, left chooses the first one and right the last.
        let chosen = match response.change {
            0 if response.activated => Some(0),
            0 => clicked,
            change if change < 0 => Some(0),
            _ => Some(labels.len() - 1),
        };
        if chosen.is_some() {
            self.feedback = Some(Feedback::Pressed);
        }
        chosen
    }
}
