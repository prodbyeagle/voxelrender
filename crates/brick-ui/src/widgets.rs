//! Controls that stack from top to bottom inside a panel.

use crate::{Align, Color, Fill, Label, Painter, Picture, Rect, Style, Vec2, theme};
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

/// Width and height of a slider's handle, and height of what it moves in.
const HANDLE: (f32, f32) = (9.0, 18.0);
const GROOVE: f32 = 6.0;
/// Width of a picture in a list and in a tab. Those of 9 pixels get equal ones at both.
const PICTURE: f32 = 18.0;
const TAB_PICTURE: f32 = 22.5;
/// Between a picture and the name next to it.
const PICTURE_GAP: f32 = 8.0;

fn mix(from: Color, to: Color, share: f32) -> Color {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * share)
}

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
    /// From the middle of a slider's handle to where the mouse grabbed it.
    grab: f32,
    feedback: Option<Feedback>,
    /// The name of what the mouse is over, and the middle of its upper edge. Lies over all else.
    tip: Option<(String, Vec2)>,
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
            tip: None,
        })
    }

    /// Starts a new frame. `scale` is the number of pixels per point, `seconds` the time passed.
    pub fn begin(&mut self, input: Input, scale: f32, seconds: f32) {
        self.painter.begin(scale);
        self.last = std::mem::replace(&mut self.input, input);
        self.seconds = seconds;
        self.tip = None;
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
        let middle = area.y + theme::TITLE * 0.5 + 1.0;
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
            let bar = Rect::new(
                area.x + area.width - 8.0,
                y,
                2.0 * theme::BLOCK,
                self.view.height * share,
            );
            self.fill(bar, theme::RAISED_HOVER);
        }
        if let Some((text, at)) = self.tip.take() {
            self.show_tip(&text, at, [left, right]);
        }
    }

    /// A small sign below something, between two sides.
    fn show_tip(&mut self, text: &str, [x, y]: Vec2, [left, right]: [f32; 2]) {
        let width = self.painter.measure(text, Style::Body) + 4.0 * theme::GAP;
        let x = (x - width * 0.5).min(right - width).max(left);
        let area = Rect::new(x, y, width, 26.0);
        // Dark with a light edge, so that it stands out from buttons below it.
        let fill = Fill {
            border: theme::TEXT_DIM,
            bevel: 0.0,
            ..theme::SUNK
        };
        self.painter.rect(area, fill);
        self.caption(area, &text, Style::Body, theme::TEXT);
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
        let shadow = Rect::new(area.x, area.y + 2.0 * theme::BLOCK, area.width, area.height);
        self.painter.rect(shadow, theme::SHADOW);
        self.painter.rect(area, theme::PANEL);
    }

    fn fill(&mut self, rect: Rect, color: Color) {
        let fill = Fill {
            color,
            ..Fill::default()
        };
        self.painter.rect(rect, fill);
    }

    /// Something to press, with its label in the middle. `glow` is from 0 to 1.
    fn block(&mut self, area: Rect, label: &impl Label, style: Style, glow: f32) {
        let fill = Fill {
            color: mix(theme::RAISED.color, theme::RAISED_HOVER, glow),
            ..theme::RAISED
        };
        self.painter.rect(area, fill);
        self.caption(area, label, style, theme::TEXT);
    }

    /// Makes room for the outline at both sides, so that what is inside of it lines up with text.
    fn flush(row: Rect) -> Rect {
        Rect {
            x: row.x - theme::BLOCK,
            width: row.width + 2.0 * theme::BLOCK,
            ..row
        }
    }

    /// A name in the middle of something, after its picture if it has one. Shortened if it does
    /// not fit.
    fn caption(&mut self, area: Rect, label: &impl Label, style: Style, color: Color) {
        let picture = label.picture();
        let aside = picture.map_or(0.0, |_| PICTURE + PICTURE_GAP);
        let room = area.width - 2.0 * theme::GAP - aside;
        let text = self.painter.shorten(label.name(), style, room);
        let width = aside + self.painter.measure(&text, style);
        let left = area.x + (area.width - width) * 0.5;
        let middle = area.y + area.height * 0.5;
        if let Some(picture) = picture {
            let place = Rect::new(left, middle - PICTURE * 0.5, PICTURE, PICTURE);
            picture.draw(&mut self.painter, place, 1.0);
        }
        let at = [left + aside, middle];
        self.painter.text(&text, at, style, Align::Left, color);
    }

    /// The larger style if all of these fit into a width with it, together with their pictures.
    fn style_for(&self, labels: &[impl Label], width: f32) -> Style {
        let fits = |label: &_| {
            let aside = Label::picture(label).map_or(0.0, |_| PICTURE + PICTURE_GAP);
            aside + self.painter.measure(Label::name(label), Style::Body) <= width
        };
        if labels.iter().all(fits) {
            Style::Body
        } else {
            Style::Small
        }
    }

    /// A square for a thing, as in an inventory. Returns where the thing goes.
    pub fn slot(&mut self, area: Rect, is_chosen: bool) -> Rect {
        let fill = if is_chosen {
            Fill {
                border: theme::ACCENT,
                border_width: 2.0 * theme::BLOCK,
                ..theme::SUNK
            }
        } else {
            theme::SUNK
        };
        self.painter.rect(area, fill);
        area.inset(4.0 * theme::BLOCK)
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
        // What is on the right matters more, so the left makes way first.
        let widths = [left, right].map(|text| self.painter.measure(text, Style::Body));
        let style = if widths[0] + widths[1] + 2.0 * theme::GAP <= row.width {
            Style::Body
        } else {
            Style::Small
        };
        let right = self.painter.shorten(right, style, row.width);
        let room = row.width - self.painter.measure(&right, style) - 2.0 * theme::GAP;
        let left = self.painter.shorten(left, style, room);
        self.painter
            .text(&left, [row.x, y], style, Align::Left, theme::TEXT_DIM);
        let end = [row.x + row.width, y];
        self.painter
            .text(&right, end, style, Align::Right, theme::TEXT);
    }

    /// A title for the controls below it.
    pub fn heading(&mut self, text: &str) {
        let row = self.next_row(38.0);
        let at = [row.x, row.y + 24.0];
        self.painter
            .text(text, at, Style::Body, Align::Left, theme::ACCENT);
    }

    /// Handles the mouse and keyboard for a control that fills a row, and highlights it.
    fn control(&mut self) -> Response {
        self.control_of_height(theme::ROW)
    }

    fn control_of_height(&mut self, height: f32) -> Response {
        self.respond(height, theme::HOVER)
    }

    /// For what is made of blocks from one side to the other. The mouse lights those up, so that
    /// only the keyboard has to highlight all of it.
    fn blocks_of_height(&mut self, height: f32) -> Response {
        self.respond(height, [0.0; 4])
    }

    /// `hover` is the color behind it while the mouse is over it.
    fn respond(&mut self, height: f32, hover: Color) -> Response {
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
        let light = if focused { theme::FOCUS } else { hover };
        let around = Fill {
            color: light,
            radius: theme::RAISED.radius,
            ..Fill::default()
        };
        let wide = Rect::new(row.x - 8.0, row.y, row.width + 16.0, row.height);
        self.painter.rect(wide, around.faded(glow));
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

    /// Text at the left end of a row, no wider than this.
    fn label(&mut self, row: Rect, text: &str, width: f32) {
        let at = [row.x, row.y + row.height * 0.5];
        let style = self.style_for(&[text], width);
        let text = self.painter.shorten(text, style, width);
        self.painter
            .text(&text, at, style, Align::Left, theme::TEXT);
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
            middle - GROOVE * 0.5,
            row.width * 0.37,
            GROOVE,
        );

        let center = |value: f32| track.x + track.width * (value - min) / (max - min);
        if response.clicked {
            // Grabbing the handle off its middle must not move it.
            let gap = self.input.cursor[0] - center(value.clamp(min, max));
            self.grab = if gap.abs() < HANDLE.0 { gap } else { 0.0 };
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

        self.label(row, slider.label, track.x - row.x - 2.0 * theme::GAP);
        let share = ((*value - min) / (max - min)).clamp(0.0, 1.0);
        self.painter.rect(track, theme::SUNK);
        let inside = track.inset(theme::BLOCK);
        let filled = Rect {
            width: track.width * share,
            ..inside
        };
        if share > 0.0 {
            self.fill(filled, theme::ACCENT);
        }
        let (width, height) = HANDLE;
        let handle = Rect::new(
            track.x + track.width * share - width * 0.5,
            middle - height * 0.5,
            width,
            height,
        );
        self.handle(handle, response.glow);
        let end = [row.x + row.width, middle];
        self.painter
            .text(slider.text, end, Style::Body, Align::Right, theme::TEXT_DIM);
    }

    fn handle(&mut self, area: Rect, glow: f32) {
        let fill = Fill {
            color: mix(theme::HANDLE.color, [1.0; 4], glow),
            ..theme::HANDLE
        };
        self.painter.rect(area, fill);
    }

    /// Something that is on or off.
    pub fn switch(&mut self, label: impl Label, on: &mut bool, default: bool) {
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
        let slide = self.approach(id, 1, f32::from(*on));
        let (width, height) = (36.0, HANDLE.1);
        let mut text = Rect {
            width: row.width - width - 2.0 * theme::GAP,
            ..row
        };
        if let Some(picture) = label.picture() {
            let top = row.y + (row.height - PICTURE) * 0.5;
            let place = Rect::new(row.x, top, PICTURE, PICTURE);
            picture.draw(&mut self.painter, place, 1.0);
            let aside = PICTURE + 2.0 * theme::GAP;
            (text.x, text.width) = (text.x + aside, text.width - aside);
        }
        self.label(text, label.name(), text.width);
        let track = Rect::new(
            row.x + row.width + theme::BLOCK - width,
            row.y + (row.height - height) * 0.5,
            width,
            height,
        );
        let fill = Fill {
            color: mix(theme::SUNK.color, theme::ACCENT, slide),
            ..theme::SUNK
        };
        self.painter.rect(track, fill);
        let handle = Rect {
            x: track.x + (width - height) * slide,
            width: height,
            ..track
        };
        self.handle(handle, response.glow);
    }

    /// One of a few options, all visible at once.
    pub fn choice(&mut self, label: &str, options: &[&str], chosen: &mut usize, default: usize) {
        let id = self.count;
        let widest = options
            .iter()
            .map(|option| self.painter.measure(option, Style::Small))
            .fold(0.0, f32::max);
        // Names that would run into each other get a line of their own below the label.
        let fits = (widest + 2.0 * theme::GAP) * options.len() as f32 <= self.row.width * 0.70;
        let lines = if fits { 1.0 } else { 2.0 };
        let response = self.control_of_height(theme::ROW * lines);
        let row = response.row;
        let first = Rect {
            height: theme::ROW,
            ..row
        };
        let room = if fits { 0.30 } else { 1.0 };
        self.label(first, label, row.width * room - theme::GAP);
        let left = if fits { row.width * 0.30 } else { 0.0 };
        let track = Rect::new(
            row.x + left,
            row.y + row.height - theme::ROW + 3.0,
            row.width - left,
            theme::ROW - 6.0,
        );
        let track = Self::flush(track);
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

        let slide = self.approach(id, 1, *chosen as f32);
        let marked = Fill {
            color: theme::RAISED_HOVER,
            ..theme::RAISED
        };
        self.segments(track, options, *chosen, slide, (marked, theme::TEXT));
    }

    /// Options side by side in a groove, with a block on the chosen one. `slide` is where that is
    /// right now.
    fn segments(
        &mut self,
        track: Rect,
        names: &[impl Label],
        chosen: usize,
        slide: f32,
        (marked, color): (Fill, Color),
    ) {
        self.painter.rect(track, theme::SUNK);
        let width = track.width / names.len() as f32;
        let part = |i: f32| Rect::new(track.x + width * i, track.y, width, track.height);
        self.painter.rect(part(slide), marked);
        let style = self.style_for(names, width - 2.0 * theme::GAP);
        for (i, name) in names.iter().enumerate() {
            let part = part(i as f32);
            let hovered = self.view.contains(self.input.cursor)
                && part.contains(self.input.cursor)
                && self.active.is_none();
            let color = match () {
                () if i == chosen => color,
                () if hovered => theme::TEXT,
                () => theme::TEXT_DIM,
            };
            self.caption(part, name, style, color);
        }
    }

    fn note_choice(&mut self, before: usize, after: usize) {
        if before != after {
            self.feedback = Some(Feedback::Pressed);
        }
    }

    /// Chooses between pages of controls.
    pub fn tabs(&mut self, names: &[impl Label], chosen: &mut usize) {
        let (track, slide) = self.choose_tab(40.0, names.len(), chosen);
        self.segments(track, names, *chosen, slide, (theme::CHOSEN, theme::INK));
    }

    /// The same with a picture for each page, for more pages than there is room for names. The name
    /// shows up when the mouse is over one.
    pub fn picture_tabs(&mut self, names: &[&str], pictures: &[Picture], chosen: &mut usize) {
        let id = self.count;
        let (track, slide) = self.choose_tab(46.0, names.len(), chosen);
        self.picture_segments(id, track, (names, pictures), *chosen, slide);
    }

    /// Like [`Ui::choice`], with a picture for each option. The name of the chosen one is next to
    /// the label.
    pub fn picture_choice(
        &mut self,
        label: &str,
        names: &[&str],
        pictures: &[Picture],
        chosen: &mut usize,
        default: usize,
    ) {
        const HEIGHT: f32 = 46.0;
        let id = self.count;
        let response = self.control_of_height(theme::ROW + HEIGHT);
        let row = response.row;
        let first = Rect {
            height: theme::ROW,
            ..row
        };
        let track = Rect {
            y: row.y + theme::ROW,
            height: HEIGHT - 6.0,
            ..Self::flush(row)
        };
        let before = *chosen;
        if response.clicked && track.contains(self.input.cursor) {
            let share = (self.input.cursor[0] - track.x) / track.width;
            *chosen = (share * names.len() as f32) as usize;
        }
        *chosen = chosen.saturating_add_signed(response.change.signum() as isize);
        if response.reset {
            *chosen = default;
        }
        *chosen = (*chosen).min(names.len() - 1);
        self.note_choice(before, *chosen);

        self.label(first, label, row.width * 0.6);
        let end = [row.x + row.width, first.y + first.height * 0.5];
        let dim = theme::TEXT_DIM;
        self.painter
            .text(names[*chosen], end, Style::Body, Align::Right, dim);
        let slide = self.approach(id, 1, *chosen as f32);
        self.picture_segments(id, track, (names, pictures), *chosen, slide);
    }

    /// Pictures side by side in a groove, with a frame around the chosen one. They belong to the
    /// control with the number `id`.
    fn picture_segments(
        &mut self,
        id: usize,
        track: Rect,
        (names, pictures): (&[&str], &[Picture]),
        chosen: usize,
        slide: f32,
    ) {
        self.painter.rect(track, theme::SUNK);
        let width = track.width / names.len() as f32;
        let part = |i: f32| Rect::new(track.x + width * i, track.y, width, track.height);
        self.painter.rect(part(slide), theme::PICKED);
        // Not while something else is being dragged.
        let is_free = self.active.is_none_or(|active| active == id);
        for (i, (name, picture)) in names.iter().zip(pictures).enumerate() {
            let part = part(i as f32);
            let hovered = is_free
                && self.view.contains(self.input.cursor)
                && part.contains(self.input.cursor);
            if hovered {
                let below = [part.x + width * 0.5, part.y + part.height + theme::GAP];
                self.tip = Some(((*name).into(), below));
            }
            let place = Rect::new(
                part.x + (width - TAB_PICTURE) * 0.5,
                part.y + (part.height - TAB_PICTURE) * 0.5,
                TAB_PICTURE,
                TAB_PICTURE,
            );
            let opacity = if hovered || i == chosen { 1.0 } else { 0.65 };
            picture.draw(&mut self.painter, place, opacity);
        }
    }

    /// Handles a row of tabs. Returns where it goes, and which tab is marked, which may be between
    /// two of them.
    fn choose_tab(&mut self, height: f32, count: usize, chosen: &mut usize) -> (Rect, f32) {
        let id = self.count;
        let response = self.blocks_of_height(height);
        let track = Rect {
            y: response.row.y + 3.0,
            height: response.row.height - 6.0,
            ..Self::flush(response.row)
        };
        let width = track.width / count as f32;
        let before = *chosen;
        if response.clicked {
            *chosen = ((self.input.cursor[0] - track.x) / width).max(0.0) as usize;
        }
        *chosen = chosen.saturating_add_signed(response.change.signum() as isize);
        *chosen = (*chosen).min(count - 1);
        self.note_choice(before, *chosen);
        (track, self.approach(id, 1, *chosen as f32))
    }

    /// A large button. Returns whether it was clicked.
    pub fn button(&mut self, label: impl Label) -> bool {
        let response = self.blocks_of_height(50.0);
        let row = response.row;
        let button = Rect::new(row.x, row.y + 4.0, row.width, row.height - 8.0);
        let button = Self::flush(button);
        let fill = Fill {
            color: mix(theme::RAISED.color, theme::CHOSEN.color, response.glow),
            ..theme::RAISED
        };
        self.painter.rect(button, fill);
        let color = mix(theme::TEXT, theme::INK, response.glow);
        // The picture stays at the side, where those of buttons below each other line up.
        if let Some(picture) = label.picture() {
            let aside = (button.height - TAB_PICTURE) * 0.5;
            let place = Rect::new(button.x + aside, button.y + aside, TAB_PICTURE, TAB_PICTURE);
            picture.draw(&mut self.painter, place, 1.0);
        }
        self.caption(button, &label.name(), Style::Body, color);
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
        let left = row.x + PICTURE + 2.0 * theme::GAP;
        let room = end[0] - self.painter.measure(detail, Style::Small) - theme::GAP - left;
        let label = self.painter.shorten(label, Style::Body, room);
        self.painter
            .text(&label, [left, middle], Style::Body, Align::Left, color);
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
        const GAP: f32 = theme::GAP;
        let line = Self::flush(self.row);
        let width = (line.width + GAP) / across as f32;
        let rows = count.div_ceil(across);
        let response = self.blocks_of_height(width * rows as f32);
        let before = *chosen;
        for i in 0..count {
            let place = Rect::new(
                line.x + width * (i % across) as f32,
                response.row.y + width * (i / across) as f32 + GAP * 0.5,
                width - GAP,
                width - GAP,
            );
            let hovered = place.contains(self.input.cursor) && response.glow > 0.0;
            if response.clicked && hovered {
                *chosen = i;
            }
            let fill = match () {
                () if i == *chosen => theme::PICKED,
                () if hovered => Fill {
                    color: theme::RAISED_HOVER,
                    ..theme::RAISED
                },
                () => theme::RAISED,
            };
            self.painter.rect(place, fill);
            draw(&mut self.painter, i, place.inset(theme::GAP));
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
        let response = self.blocks_of_height(40.0);
        let row = response.row;
        let area = Self::flush(Rect::new(row.x, row.y + 4.0, row.width, row.height - 8.0));
        let fill = Fill {
            border: if is_editing {
                theme::ACCENT
            } else {
                theme::SUNK.border
            },
            ..theme::SUNK
        };
        self.painter.rect(area, fill);
        let middle = area.y + area.height * 0.5;
        let left = area.x + 10.0;
        let text = self.painter.shorten(text, Style::Body, area.width - 24.0);
        self.painter
            .text(&text, [left, middle], Style::Body, Align::Left, theme::TEXT);
        if is_editing {
            let end = left + self.painter.measure(&text, Style::Body) + 2.0 * theme::BLOCK;
            let caret = Rect::new(end, middle - 7.5, theme::BLOCK, 15.0);
            self.fill(caret, theme::ACCENT);
        }
        response.clicked || response.activated
    }

    /// Buttons side by side. Returns the number of the one that was clicked.
    pub fn buttons(&mut self, labels: &[impl Label]) -> Option<usize> {
        self.button_row(labels, labels.len())
    }

    /// The same with room for `across` buttons, so that several rows of them line up even if the
    /// last one is not full.
    pub fn button_row(&mut self, labels: &[impl Label], across: usize) -> Option<usize> {
        const GAP: f32 = theme::GAP;
        /// Narrower ones all have small text, or it would change from row to row.
        const WIDE: f32 = 130.0;
        let response = self.blocks_of_height(theme::ROW);
        let row = Self::flush(response.row);
        let width = (row.width - GAP * (across as f32 - 1.0)) / across as f32;
        let style = if width < WIDE {
            Style::Small
        } else {
            self.style_for(labels, width - 2.0 * GAP)
        };
        let mut clicked = None;
        for (i, label) in labels.iter().enumerate() {
            let x = row.x + (width + GAP) * i as f32;
            let button = Rect::new(x, row.y + 3.0, width, row.height - 6.0);
            let hovered = button.contains(self.input.cursor) && response.glow > 0.0;
            if response.clicked && hovered {
                clicked = Some(i);
            }
            self.block(button, label, style, f32::from(hovered) * response.glow);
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
