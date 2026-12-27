//! What changes a value. Each has its name on the left, and the value on the right. A right click
//! brings back the usual value.

use crate::layout::Wide;
use crate::painter::{Align, Picture, Rect};
use crate::text::Size;
use crate::theme::{self, GOLD_BRICK, PX, WHITE_BRICK};
use crate::ui::{Feedback, Response, Ui};

/// How much of a row belongs to the control. The rest is for its name.
pub(crate) const SHARE: f32 = 0.56;
/// Height of the grooves that hold options.
const TRACK: f32 = 18.0 * PX;

impl Ui {
    /// A row for a control with its name at the left. `width` is what the control needs. Returns
    /// where it goes.
    pub(crate) fn named_row(
        &mut self,
        name: &str,
        picture: Option<Picture>,
        width: f32,
    ) -> (Response, Rect) {
        let area = self.divided_row(theme::ROW);
        let id = self.id(name);
        let response = self.interact(id, area);
        let surface = self.surface();
        let lit = theme::faded(surface.hover, response.glow);
        let behind = self.behind_row(area);
        self.fill(behind, lit);
        let control = Rect {
            x: area.right() - width,
            width,
            ..area
        };
        let label = Rect {
            width: area.width - width - theme::GAP,
            ..area
        };
        let color = surface.text;
        self.caption(label, name, picture, Size::Body, Align::Left, color);
        self.mark_focus(&response, area);
        (response, control)
    }

    fn note_choice(&mut self, before: usize, after: usize) {
        if before != after {
            self.answer(Feedback::Pressed);
        }
    }
}

/// Something that is on or off.
///
/// ```ignore
/// Toggle::new("Schatten", &mut has_shadows).usual(true).show(ui);
/// ```
#[must_use = "it is only there after `show`"]
pub struct Toggle<'a> {
    name: &'a str,
    on: &'a mut bool,
    usual: bool,
    picture: Option<Picture>,
}

impl<'a> Toggle<'a> {
    pub fn new(name: &'a str, on: &'a mut bool) -> Self {
        Self {
            name,
            on,
            usual: false,
            picture: None,
        }
    }

    /// What a right click brings back.
    pub fn usual(mut self, usual: bool) -> Self {
        self.usual = usual;
        self
    }

    pub fn icon(mut self, picture: impl Into<Option<Picture>>) -> Self {
        self.picture = picture.into();
        self
    }

    pub fn show(self, ui: &mut Ui) {
        let (width, height) = (26.0 * PX, 12.0 * PX);
        let (response, control) = ui.named_row(self.name, self.picture, width);
        let before = *self.on;
        *self.on ^= response.is_clicked || response.is_activated;
        if response.change != 0 {
            *self.on = response.change > 0;
        }
        if response.wants_reset {
            *self.on = self.usual;
        }
        if *self.on != before {
            ui.answer(if *self.on {
                Feedback::SwitchedOn
            } else {
                Feedback::SwitchedOff
            });
        }
        let slide = ui.approach(response.id, 1, f32::from(*self.on));
        let track = Rect::around(control.middle(), [width, height]);
        let mut groove = ui.look.groove();
        let [off, off_light] = ui.look.off;
        groove.radius = 3.0 * PX;
        groove.color = theme::mix(off, theme::GOLD, slide);
        groove.light = theme::mix(off_light, theme::rgb(0xD0901A), slide);
        ui.painter.rect(track, groove);
        let handle = [12.0 * PX, 16.0 * PX];
        let x = track.x - PX + (width + 2.0 * PX - handle[0]) * slide;
        let handle = Rect::new(x, track.middle()[1] - handle[1] * 0.5, handle[0], handle[1]);
        ui.handle(handle, response.glow);
    }
}

impl Ui {
    /// What one moves: a small white brick.
    fn handle(&mut self, area: Rect, glow: f32) {
        self.painter
            .rect(area, WHITE_BRICK.fill(glow, 0.0, 2.0 * PX));
    }
}

/// A number between two limits.
///
/// ```ignore
/// Slider::new("Lautstärke", &mut volume, (0.0, 1.0)).step(0.05).usual(0.8).text("80 %").show(ui);
/// ```
#[must_use = "it is only there after `show`"]
pub struct Slider<'a> {
    name: &'a str,
    value: &'a mut f32,
    range: (f32, f32),
    text: &'a str,
    step: f32,
    usual: f32,
    bend: f32,
}

impl<'a> Slider<'a> {
    pub fn new(name: &'a str, value: &'a mut f32, range: (f32, f32)) -> Self {
        Self {
            name,
            usual: range.0,
            value,
            range,
            text: "",
            step: 0.01,
            bend: 1.0,
        }
    }

    /// The value as shown to the user.
    pub fn text(mut self, text: &'a str) -> Self {
        self.text = text;
        self
    }

    pub fn step(mut self, step: f32) -> Self {
        self.step = step;
        self
    }

    /// What a right click brings back.
    pub fn usual(mut self, usual: f32) -> Self {
        self.usual = usual;
        self
    }

    /// 1 for values that lie evenly on the slider. Above, small ones have more room, for ranges
    /// that go from one to many thousands. Those are rounded to two digits.
    pub fn bend(mut self, bend: f32) -> Self {
        self.bend = bend;
        self
    }

    /// Where a value is, from 0 to 1.
    fn share(&self, value: f32) -> f32 {
        let (min, max) = self.range;
        ((value - min) / (max - min))
            .clamp(0.0, 1.0)
            .powf(1.0 / self.bend)
    }

    fn value_at(&self, share: f32) -> f32 {
        let (min, max) = self.range;
        min + (max - min) * share.clamp(0.0, 1.0).powf(self.bend)
    }

    /// How far apart values are around one of them.
    fn step_at(&self, value: f32) -> f32 {
        if self.bend == 1.0 || value <= 0.0 {
            return self.step;
        }
        let digits = value.log10().floor() - 1.0;
        10.0_f32.powf(digits).max(self.step)
    }

    pub fn show(self, ui: &mut Ui) {
        /// Room for the value next to it.
        const TEXT: f32 = 46.0 * PX;
        const HANDLE: f32 = 9.0 * PX;
        let (response, control) = ui.named_row(self.name, None, ui.width() * SHARE);
        let track = Rect::new(
            control.x,
            control.middle()[1] - 3.0 * PX,
            control.width - TEXT,
            6.0 * PX,
        );
        // The handle stays on the track.
        let start = track.x + HANDLE * 0.5;
        let length = track.width - HANDLE;
        let cursor = ui.input.cursor;
        if response.is_clicked {
            // Grabbing the handle off its middle must not move it.
            let gap = cursor[0] - start - length * self.share(*self.value);
            ui.grab = if gap.abs() < HANDLE { gap } else { 0.0 };
        }
        let mut wanted = None;
        if response.wants_reset {
            wanted = Some(self.usual);
        } else if response.change != 0 {
            wanted = Some(*self.value + response.change as f32 * self.step_at(*self.value));
        } else if response.is_held && (response.is_clicked || cursor != ui.last.cursor) {
            // Clicking on the name only selects the control.
            if cursor[0] > track.x - 4.0 * PX || !response.is_clicked {
                wanted = Some(self.value_at((cursor[0] - ui.grab - start) / length));
            }
        }
        if let Some(wanted) = wanted {
            let (min, max) = self.range;
            let step = self.step_at(wanted);
            let steps = ((wanted - min) / step).round();
            let before = std::mem::replace(self.value, (min + steps * step).clamp(min, max));
            if *self.value != before {
                ui.answer(Feedback::Moved);
            }
        }
        let share = self.share(*self.value);
        ui.painter.rect(track, ui.look.groove());
        let middle = start + length * share;
        let filled = (middle - track.x) / track.width;
        ui.painter.pour(track, filled, theme::GOLD);
        let y = track.middle()[1];
        ui.handle(
            Rect::around([middle, y], [HANDLE, 15.0 * PX]),
            response.glow,
        );
        let room = TEXT - theme::GAP;
        let size = if ui.painter.measure(self.text, Size::Body) <= room {
            Size::Body
        } else {
            Size::Small
        };
        let text = ui.painter.shorten(self.text, size, room);
        let color = ui.surface().dim;
        let end = [control.right(), y];
        ui.painter.text(&text, end, size, Align::Right, color);
    }
}

/// One of a few options that can all be seen at once. Turns into a
/// [`Dropdown`](crate::Dropdown) where there is not enough room for that.
///
/// ```ignore
/// Choice::new("Beleuchtung", &["Schön", "Einfach"], &mut light).show(ui);
/// ```
#[must_use = "it is only there after `show`"]
pub struct Choice<'a> {
    name: &'a str,
    options: &'a [&'a str],
    chosen: &'a mut usize,
    usual: usize,
}

impl<'a> Choice<'a> {
    /// Without a name, the options take up the whole width.
    pub fn new(name: &'a str, options: &'a [&'a str], chosen: &'a mut usize) -> Self {
        Self {
            name,
            options,
            chosen,
            usual: 0,
        }
    }

    /// What a right click brings back.
    pub fn usual(mut self, usual: usize) -> Self {
        self.usual = usual;
        self
    }

    pub fn show(self, ui: &mut Ui) {
        let widest = |size| {
            let widths = self.options.iter().map(|o| ui.painter.measure(o, size));
            widths.fold(0.0, f32::max) + 8.0 * PX
        };
        let share = if self.name.is_empty() { 1.0 } else { SHARE };
        let part = ui.width() * share / self.options.len() as f32;
        let sizes = [Size::Body, Size::Small];
        let Some(size) = sizes.into_iter().find(|size| widest(*size) <= part) else {
            let dropdown = crate::Dropdown::new(self.name, self.options, self.chosen);
            return dropdown.usual(self.usual).show(ui);
        };
        let (response, control) = if self.name.is_empty() {
            let area = ui.place(Wide::Fill(0.0), TRACK + 2.0 * PX);
            let id = ui.id("choice");
            let response = ui.interact(id, area);
            ui.mark_focus(&response, area);
            (response, area)
        } else {
            ui.named_row(self.name, None, ui.width() * share)
        };
        let track = Rect::around(control.middle(), [control.width, TRACK]);
        let count = self.options.len();
        let width = track.width / count as f32;
        let part = |i: f32| Rect::new(track.x + width * i, track.y, width, TRACK);
        let before = *self.chosen;
        let cursor = ui.input.cursor;
        if response.is_clicked && track.contains(cursor) {
            *self.chosen = ((cursor[0] - track.x) / width) as usize;
        }
        *self.chosen = self
            .chosen
            .saturating_add_signed(response.change.signum() as isize);
        if response.wants_reset {
            *self.chosen = self.usual;
        }
        *self.chosen = (*self.chosen).min(count - 1);
        ui.note_choice(before, *self.chosen);
        let slide = ui.approach(response.id, 1, *self.chosen as f32);
        ui.painter.rect(track, ui.look.groove());
        let brick = part(slide);
        let brick = Rect {
            y: brick.y - PX,
            height: TRACK + 2.0 * PX,
            ..brick
        };
        ui.painter.rect(brick, GOLD_BRICK.fill(0.0, 0.0, 2.0 * PX));
        for (i, option) in self.options.iter().enumerate() {
            let part = part(i as f32);
            let is_lit = response.is_hovered && part.contains(cursor);
            let color = if i == *self.chosen {
                theme::INK
            } else if is_lit {
                theme::WHITE
            } else {
                theme::MIST
            };
            let [x, y] = part.middle();
            let at = [x, y - PX];
            ui.painter.text(option, at, size, Align::Center, color);
        }
    }
}

/// Text that can be changed. Whoever shows it takes care of what is typed.
///
/// ```ignore
/// if Field::new(&name).editing(is_typing).hint("Name").show(ui) {
///     is_typing = true;
/// }
/// ```
#[must_use = "it is only there after `show`"]
pub struct Field<'a> {
    text: &'a str,
    hint: &'a str,
    is_editing: bool,
}

impl<'a> Field<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            hint: "",
            is_editing: false,
        }
    }

    pub fn editing(mut self, is_editing: bool) -> Self {
        self.is_editing = is_editing;
        self
    }

    /// Shown while there is no text.
    pub fn hint(mut self, hint: &'a str) -> Self {
        self.hint = hint;
        self
    }

    /// Returns whether it was clicked.
    pub fn show(self, ui: &mut Ui) -> bool {
        let area = ui.place(Wide::Fill(80.0 * PX), 22.0 * PX);
        let id = ui.id("field");
        let response = ui.interact(id, area);
        let (card, [face, light]) = (ui.look.card, ui.look.field);
        let mut fill = ui.look.group.fill;
        fill.color = theme::mix(face, theme::WHITE, 0.08 * response.glow);
        fill.border = card.fill.border;
        fill.light = light;
        if self.is_editing {
            fill.border = theme::SKY;
            fill.border_width = 2.0 * PX;
        }
        ui.painter.rect(area, fill);
        let [left, y] = [area.x + 6.0 * PX, area.middle()[1]];
        let room = area.width - 16.0 * PX;
        let text = ui.painter.shorten(self.text, Size::Body, room);
        let painter = &mut ui.painter;
        if text.is_empty() && !self.is_editing {
            painter.text(self.hint, [left, y], Size::Body, Align::Left, card.dim);
        }
        painter.text(&text, [left, y], Size::Body, Align::Left, card.text);
        if self.is_editing && ui.clock.fract() < 0.6 {
            let end = left + ui.painter.measure(&text, Size::Body) + 2.0 * PX;
            let caret = Rect::around([end, y], [PX, 11.0 * PX]);
            ui.fill(caret, card.text);
        }
        ui.mark_focus(&response, area);
        response.is_clicked || response.is_activated
    }
}

/// Bars side by side from 0 up to a limit, which are drawn with the mouse, all in one go. For
/// something that changes over time.
#[must_use = "it is only there after `show`"]
pub struct Curve<'a> {
    name: &'a str,
    values: &'a mut [f32],
    most: f32,
    usual: f32,
}

impl<'a> Curve<'a> {
    /// `most` is where bars end.
    pub fn new(name: &'a str, values: &'a mut [f32], most: f32) -> Self {
        Self {
            name,
            values,
            most,
            usual: most,
        }
    }

    /// What a right click brings back.
    pub fn usual(mut self, usual: f32) -> Self {
        self.usual = usual;
        self
    }

    pub fn show(self, ui: &mut Ui) {
        const HEIGHT: f32 = 48.0 * PX;
        const STEPS: f32 = 20.0;
        let area = ui.divided_row(HEIGHT);
        let id = ui.id(self.name);
        let response = ui.interact(id, area);
        let width = area.width * SHARE;
        let groove = Rect {
            x: area.right() - width,
            width,
            ..area
        };
        let groove = Rect {
            y: area.y + 4.0 * PX,
            height: HEIGHT - 8.0 * PX,
            ..groove
        };
        let label = Rect {
            width: area.width - width - theme::GAP,
            ..area
        };
        let text = ui.surface().text;
        ui.caption(label, self.name, None, Size::Body, Align::Left, text);
        let inside = groove.inset(2.0 * PX);
        let wide = inside.width / self.values.len() as f32;
        let [x, y] = ui.input.cursor;
        if response.wants_reset {
            self.values.fill(self.usual);
            ui.answer(Feedback::Moved);
        } else if response.is_held
            && (response.is_clicked || ui.input.cursor != ui.last.cursor)
            && (x >= groove.x || !response.is_clicked)
        {
            // The mouse may be faster than the frames, so everything on its way counts.
            let bar = |x: f32| {
                let bar = ((x - inside.x) / wide).max(0.0) as usize;
                bar.min(self.values.len() - 1)
            };
            let from = if response.is_clicked {
                x
            } else {
                ui.last.cursor[0]
            };
            let (a, b) = (bar(from), bar(x));
            let share = ((inside.bottom() - y) / inside.height).clamp(0.0, 1.0);
            let value = (share * STEPS).round() / STEPS * self.most;
            for bar in &mut self.values[a.min(b)..=a.max(b)] {
                if *bar != value {
                    *bar = value;
                    ui.answer(Feedback::Moved);
                }
            }
        }
        ui.painter.rect(groove, ui.look.groove());
        for (i, value) in self.values.iter().enumerate() {
            let height = inside.height * (value / self.most).clamp(0.0, 1.0);
            let bar = Rect::new(
                inside.x + wide * i as f32,
                inside.bottom() - height,
                wide - PX,
                height,
            );
            let mut fill = GOLD_BRICK.fill(response.glow, 0.0, 0.0);
            (fill.border_width, fill.radius) = (0.0, 0.0);
            ui.painter.rect(bar, fill);
        }
        ui.mark_focus(&response, area);
    }
}
