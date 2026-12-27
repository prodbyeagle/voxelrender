//! A choice whose options are only there while one chooses.

use crate::controls::SHARE;
use crate::painter::{Align, Picture, Rect};
use crate::text::Size;
use crate::theme::{self, PX};
use crate::ui::{Feedback, Id, Popup, Ui};

/// One of several options, in a list that opens with a click.
///
/// ```ignore
/// Dropdown::new("Ansicht", &["Normal", "Licht", "Tiefe"], &mut view).show(ui);
/// ```
#[must_use = "it is only there after `show`"]
pub struct Dropdown<'a> {
    name: &'a str,
    options: &'a [&'a str],
    chosen: &'a mut usize,
    pictures: &'a [Picture],
    usual: usize,
}

const BUTTON: f32 = 19.0 * PX;
const ENTRY: f32 = 19.0 * PX;
/// Between the edge of the list and its entries.
const EDGE: f32 = 3.0 * PX;

impl<'a> Dropdown<'a> {
    /// Without a name, it takes up the whole width.
    pub fn new(name: &'a str, options: &'a [&'a str], chosen: &'a mut usize) -> Self {
        Self {
            name,
            options,
            chosen,
            pictures: &[],
            usual: 0,
        }
    }

    /// One for each option.
    pub fn icons(mut self, pictures: &'a [Picture]) -> Self {
        self.pictures = pictures;
        self
    }

    /// What a right click brings back.
    pub fn usual(mut self, usual: usize) -> Self {
        self.usual = usual;
        self
    }

    pub fn show(mut self, ui: &mut Ui) {
        let is_named = !self.name.is_empty();
        let width = ui.width() * if is_named { SHARE } else { 1.0 };
        let (response, control) = ui.named_row(self.name, None, width);
        let button = Rect::around(control.middle(), [control.width, BUTTON]);
        let before = *self.chosen;
        let last = self.options.len() - 1;
        let mut popup = ui.popup.filter(|popup| popup.owner == response.id);
        if let Some(open) = popup {
            popup = self.choose(ui, open, response.is_activated);
        } else if response.is_clicked && button.contains(ui.input.cursor) || response.is_activated {
            popup = Some(self.open(ui, response.id, button));
        } else {
            let step = response.change.signum() as isize;
            *self.chosen = self.chosen.saturating_add_signed(step).min(last);
            if response.wants_reset {
                *self.chosen = self.usual;
            }
        }
        if ui.popup.is_none_or(|open| open.owner == response.id) {
            ui.popup = popup;
        }
        if *self.chosen != before {
            ui.answer(Feedback::Pressed);
        }

        let brick = ui.look.brick;
        let glow = if popup.is_some() { 1.0 } else { response.glow };
        ui.painter.rect(button, brick.fill(glow, 0.0, 2.0 * PX));
        let face = Rect {
            x: button.x + 6.0 * PX,
            width: button.width - 22.0 * PX,
            height: button.height - 2.0 * PX,
            ..button
        };
        let name = self.options.get(*self.chosen).copied().unwrap_or_default();
        let picture = self.pictures.get(*self.chosen).copied();
        ui.caption(face, name, picture, Size::Body, Align::Left, brick.text);
        // An arrow that points down, or up while it is open.
        let middle = [button.right() - 10.0 * PX, face.middle()[1]];
        for i in 0..3 {
            let half = (3 - i) as f32 * PX;
            let down = (i as f32 - 1.0) * PX * if popup.is_some() { -1.0 } else { 1.0 };
            let row = Rect::new(
                middle[0] - half + 0.5 * PX,
                middle[1] + down - 0.5 * PX,
                2.0 * half - PX,
                PX,
            );
            ui.fill(row, brick.text);
        }
        if let Some(popup) = popup {
            self.show_list(ui, &popup);
        }
    }

    /// Where the list goes: below the button, or above it if there is more room.
    fn open(&self, ui: &Ui, owner: Id, button: Rect) -> Popup {
        let height = ENTRY * self.options.len() as f32 + 2.0 * EDGE + 3.0 * PX;
        let below = button.bottom() + PX;
        let above = button.y - PX - height;
        let fits_below = below + height <= ui.size()[1] - theme::GAP;
        let y = if fits_below || above < theme::GAP {
            below.min(ui.size()[1] - theme::GAP - height)
        } else {
            above
        };
        Popup {
            owner,
            area: Rect::new(button.x, y.max(theme::GAP), button.width, height),
            marked: *self.chosen,
        }
    }

    fn entry(popup: &Popup, i: usize) -> Rect {
        Rect::new(
            popup.area.x + EDGE,
            popup.area.y + EDGE + ENTRY * i as f32,
            popup.area.width - 2.0 * EDGE,
            ENTRY,
        )
    }

    /// Handles the open list. Returns it if it stays open.
    fn choose(&mut self, ui: &Ui, mut popup: Popup, is_activated: bool) -> Option<Popup> {
        let (input, last) = (&ui.input, &ui.last);
        let count = self.options.len();
        if input.move_focus != 0 {
            let next = popup.marked as isize + input.move_focus as isize;
            popup.marked = next.rem_euclid(count as isize) as usize;
        }
        let under_mouse = (0..count).find(|i| Self::entry(&popup, *i).contains(input.cursor));
        if let Some(entry) = under_mouse.filter(|_| input.cursor != last.cursor) {
            popup.marked = entry;
        }
        let is_clicked = input.pressed && !last.pressed;
        if is_activated {
            *self.chosen = popup.marked;
        } else if is_clicked && let Some(entry) = under_mouse {
            *self.chosen = entry;
        }
        // A click next to it closes it, too.
        (!is_clicked && !is_activated).then_some(popup)
    }

    fn show_list(&self, ui: &mut Ui, popup: &Popup) {
        ui.painter.raise(true);
        ui.painter.set_clip(None);
        let shadow = Rect {
            y: popup.area.y + 3.0 * PX,
            ..popup.area
        };
        ui.painter.rect(shadow, theme::SHADOW);
        let card = ui.look.card;
        let [face, marked] = ui.look.list;
        let mut fill = card.fill;
        (fill.radius, fill.color) = (3.0 * PX, face);
        ui.painter.rect(popup.area, fill);
        for (i, option) in self.options.iter().enumerate() {
            let entry = Self::entry(popup, i);
            if i == popup.marked {
                let lit = crate::Fill::round(marked, 2.0 * PX);
                ui.painter.rect(entry, lit);
            }
            let is_chosen = i == *self.chosen;
            if is_chosen {
                let mark = Rect::new(entry.x, entry.y + 3.0 * PX, 2.0 * PX, ENTRY - 6.0 * PX);
                ui.fill(mark, theme::BRICK);
            }
            let inside = Rect {
                x: entry.x + 5.0 * PX,
                width: entry.width - 8.0 * PX,
                ..entry
            };
            let size = if is_chosen { Size::Bold } else { Size::Body };
            let picture = self.pictures.get(i).copied();
            ui.caption(inside, option, picture, size, Align::Left, card.text);
        }
        ui.painter.raise(false);
        let outer = ui.scrolls.last().map(|(_, view)| *view);
        ui.painter.set_clip(outer);
    }
}
