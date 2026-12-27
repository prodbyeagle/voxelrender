//! What can be pressed: buttons, entries of lists, and squares for things.

use crate::layout::Wide;
use crate::painter::{Align, Color, Fill, Picture, Rect};
use crate::text::Size;
use crate::theme::{self, PX, Paint, Surface};
use crate::ui::{Feedback, Ui};
use std::borrow::Cow;

/// What a button is for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Normal,
    /// What most people want to do next. At most one in sight.
    Primary,
    /// Takes something away for good.
    Danger,
    /// Only text, for a menu that lies over the world. At the left if nothing else is asked for.
    Quiet,
}

#[derive(Clone, Copy, PartialEq)]
enum Height {
    Small,
    Normal,
    Large,
}

/// Something that can be pressed.
///
/// ```ignore
/// if Button::new("Speichern").primary().show(ui) {
///     save();
/// }
/// ```
#[must_use = "it is only there after `show`"]
pub struct Button<'a> {
    label: Cow<'a, str>,
    picture: Option<Picture>,
    kind: Kind,
    height: Height,
    align: Option<Align>,
    width: Option<f32>,
    fits: bool,
    is_disabled: bool,
}

impl<'a> Button<'a> {
    pub fn new(label: impl Into<Cow<'a, str>>) -> Self {
        Self {
            label: label.into(),
            picture: None,
            kind: Kind::Normal,
            height: Height::Normal,
            align: None,
            width: None,
            fits: false,
            is_disabled: false,
        }
    }

    pub fn icon(mut self, picture: impl Into<Option<Picture>>) -> Self {
        self.picture = picture.into();
        self
    }

    pub fn kind(mut self, kind: Kind) -> Self {
        self.kind = kind;
        self
    }

    pub fn primary(self) -> Self {
        self.kind(Kind::Primary)
    }

    pub fn danger(self) -> Self {
        self.kind(Kind::Danger)
    }

    pub fn quiet(self) -> Self {
        self.kind(Kind::Quiet)
    }

    /// For the main menu, and other places with only a few buttons.
    pub fn large(mut self) -> Self {
        self.height = Height::Large;
        self
    }

    /// For many buttons next to each other.
    pub fn small(mut self) -> Self {
        self.height = Height::Small;
        self
    }

    /// Where the label is.
    pub fn align(mut self, align: Align) -> Self {
        self.align = Some(align);
        self
    }

    /// In points. In a column, it is as wide as that otherwise, and in a row as its label.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// Only as wide as its label, also in a column.
    pub fn fit(mut self) -> Self {
        self.fits = true;
        self
    }

    /// Shows it, but it cannot be pressed.
    pub fn disabled(mut self, is_disabled: bool) -> Self {
        self.is_disabled = is_disabled;
        self
    }

    /// Returns whether it was pressed.
    pub fn show(self, ui: &mut Ui) -> bool {
        let is_large = self.height == Height::Large;
        let (height, pad) = match self.height {
            Height::Large => (30.0 * PX, 12.0 * PX),
            Height::Normal => (22.0 * PX, 8.0 * PX),
            Height::Small => (18.0 * PX, 4.0 * PX),
        };
        let gap = if is_large { 8.0 * PX } else { 4.0 * PX };
        let side = self
            .picture
            .map_or(0.0, |p| ui.painter.picture_side(p, is_large) + gap);
        let wanted = ui.painter.measure(&self.label, self.size()) + side + 2.0 * pad;
        let wide = match self.width {
            Some(width) => Wide::Fixed(width),
            None if self.fits => Wide::Fixed(wanted),
            None => Wide::Fill(wanted),
        };
        let area = ui.place(wide, height);
        let id = ui.id(&self.label);
        if self.is_disabled {
            ui.faded(0.4, |ui| self.draw(ui, area, (0.0, 0.0), pad));
            return false;
        }
        let response = ui.interact(id, area);
        let is_down = response.is_held && response.is_hovered;
        let press = ui.approach(id, 1, f32::from(is_down));
        if self.kind == Kind::Quiet {
            let glow = response.glow.max(f32::from(response.is_focused));
            self.draw_quiet(ui, area, glow, press);
        } else {
            self.draw(ui, area, (response.glow, press), pad);
            ui.mark_focus(&response, area);
        }
        let is_pressed = response.is_released || response.is_activated;
        if is_pressed {
            ui.answer(Feedback::Pressed);
        }
        is_pressed
    }

    fn size(&self) -> Size {
        match self.height {
            Height::Large => Size::Large,
            _ => Size::Body,
        }
    }

    fn draw(&self, ui: &mut Ui, area: Rect, (glow, press): (f32, f32), pad: f32) {
        let look = &ui.look;
        let paint: Paint = match self.kind {
            Kind::Primary => look.primary,
            Kind::Danger => look.danger,
            Kind::Normal | Kind::Quiet => look.button,
        };
        ui.painter.rect(area, paint.fill(glow, press));
        let face = Rect {
            x: area.x + pad,
            width: area.width - 2.0 * pad,
            ..area
        };
        let align = self.align.unwrap_or(Align::Center);
        let picture = self.picture;
        ui.caption(face, &self.label, picture, self.size(), align, paint.text);
    }

    /// Moves aside for a mark when the mouse or the keyboard is at it.
    fn draw_quiet(&self, ui: &mut Ui, area: Rect, glow: f32, press: f32) {
        let surface = ui.surface();
        let aside = (glow * 8.0).round() * PX;
        let mark = Rect {
            y: area.y + 7.0 * PX,
            width: 2.0 * PX,
            height: area.height - 14.0 * PX,
            ..area
        };
        ui.fill(mark, theme::faded(surface.accent, glow));
        let face = Rect {
            x: area.x + aside,
            width: area.width - aside,
            ..area
        };
        let color = theme::mix(surface.dim, surface.text, glow * (1.0 - press));
        let align = self.align.unwrap_or_default();
        ui.caption(face, &self.label, self.picture, self.size(), align, color);
    }
}

impl Ui {
    /// A name after its picture, if it has one. Smaller or shortened if there is not enough room.
    pub(crate) fn caption(
        &mut self,
        area: Rect,
        label: &str,
        picture: Option<Picture>,
        size: Size,
        align: Align,
        color: Color,
    ) {
        let is_large = size == Size::Large;
        let gap = if is_large { 8.0 * PX } else { 4.0 * PX };
        let side = picture.map_or(0.0, |p| self.painter.picture_side(p, is_large));
        let gap = if picture.is_some() && !label.is_empty() {
            gap
        } else {
            0.0
        };
        let room = area.width - side - gap;
        let fits = self.painter.measure(label, size) <= room + 0.01;
        let size = if fits { size } else { Size::Small };
        let text = self.painter.shorten(label, size, room);
        let width = side + gap + self.painter.measure(&text, size);
        let left = area.x + (area.width - width) * align.share();
        let y = area.middle()[1];
        if let Some(picture) = picture {
            let at = [left + side * 0.5, y];
            self.painter.picture(picture, at, is_large, 1.0);
        }
        let at = [left + side + gap, y];
        self.painter.text(&text, at, size, Align::Left, color);
    }
}

/// An entry of a list that can be clicked.
///
/// ```ignore
/// if Item::new(&point.name).detail("120 m").chosen(is_target).show(ui) {
///     go_to(point);
/// }
/// ```
#[must_use = "it is only there after `show`"]
pub struct Item<'a> {
    label: &'a str,
    detail: Cow<'a, str>,
    picture: Option<Picture>,
    color: Option<Color>,
    is_chosen: bool,
}

impl<'a> Item<'a> {
    /// Height of an entry, in points.
    pub const HEIGHT: f32 = 22.0 * PX;

    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            detail: "".into(),
            picture: None,
            color: None,
            is_chosen: false,
        }
    }

    /// What is written at its right end.
    pub fn detail(mut self, detail: impl Into<Cow<'a, str>>) -> Self {
        self.detail = detail.into();
        self
    }

    pub fn icon(mut self, picture: Picture) -> Self {
        self.picture = Some(picture);
        self
    }

    /// A dot of this color in place of an icon.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    pub fn chosen(mut self, is_chosen: bool) -> Self {
        self.is_chosen = is_chosen;
        self
    }

    /// Returns whether it was clicked.
    pub fn show(self, ui: &mut Ui) -> bool {
        let area = ui.divided_row(Self::HEIGHT);
        let id = ui.id(self.label);
        let response = ui.interact(id, area);
        let surface = ui.surface();
        let behind = ui.behind_row(area);
        let strength = if self.is_chosen { 1.0 } else { response.glow };
        ui.fill(behind, theme::faded(surface.hover, strength));
        if self.is_chosen {
            let mark = Rect {
                width: 2.0 * PX,
                ..behind
            };
            ui.fill(mark, surface.accent);
        }
        let y = area.middle()[1];
        let mut left = area.x;
        if let Some(picture) = self.picture {
            let side = ui.painter.picture_side(picture, false);
            ui.painter
                .picture(picture, [left + side * 0.5, y], false, 1.0);
            left += side + 5.0 * PX;
        }
        if let Some(color) = self.color {
            let side = 6.0 * PX;
            let dot = Rect::around([left + side * 0.5, y], [side; 2]);
            ui.painter.rect(dot, sample(color, surface));
            left += side + 6.0 * PX;
        }
        let painter = &mut ui.painter;
        let end = [area.right(), y];
        painter.text(&self.detail, end, Size::Small, Align::Right, surface.dim);
        let detail = painter.measure(&self.detail, Size::Small);
        let room = end[0] - detail - theme::GAP - left;
        let label = painter.shorten(self.label, Size::Body, room);
        painter.text(&label, [left, y], Size::Body, Align::Left, surface.text);
        ui.mark_focus(&response, area);
        let is_pressed = response.is_clicked || response.is_activated;
        if is_pressed {
            ui.answer(Feedback::Pressed);
        }
        is_pressed
    }
}

/// A square for a thing, as in an inventory. It is as wide as its part of a
/// [`View::grid`](crate::View::grid), and has a fixed size elsewhere.
///
/// ```ignore
/// Slot::new().icon(icons::GEM).count(12).key("1").chosen(i == hand).show(ui);
/// ```
#[must_use = "it is only there after `show`"]
#[derive(Default)]
pub struct Slot<'a> {
    picture: Option<Picture>,
    count: usize,
    key: &'a str,
    is_chosen: bool,
}

impl<'a> Slot<'a> {
    /// Width and height, in points.
    pub const SIDE: f32 = 30.0 * PX;

    pub fn new() -> Self {
        Self::default()
    }

    pub fn icon(mut self, picture: impl Into<Option<Picture>>) -> Self {
        self.picture = picture.into();
        self
    }

    /// How many of it there are. Shown from 2 on.
    pub fn count(mut self, count: usize) -> Self {
        self.count = count;
        self
    }

    /// The key that chooses it, in its corner.
    pub fn key(mut self, key: &'a str) -> Self {
        self.key = key;
        self
    }

    pub fn chosen(mut self, is_chosen: bool) -> Self {
        self.is_chosen = is_chosen;
        self
    }

    /// Returns whether it was clicked.
    pub fn show(self, ui: &mut Ui) -> bool {
        let area = ui.place(Wide::Fixed(Self::SIDE), Self::SIDE);
        let id = ui.id("slot");
        let response = ui.interact(id, area);
        let surface = theme::GLASS;
        let fill = Fill {
            color: theme::mix(surface.fill.color, theme::BONE, 0.15 * response.glow),
            border: if self.is_chosen {
                surface.text
            } else {
                surface.line
            },
            border_width: PX,
            ..Fill::default()
        };
        if self.is_chosen {
            // Dark around the outline, or it would be lost on sand.
            ui.fill(area.inset(-PX), theme::INK);
        }
        ui.painter.rect(area, fill);
        if let Some(picture) = self.picture {
            ui.painter.picture(picture, area.middle(), true, 1.0);
        }
        let painter = &mut ui.painter;
        let corner = [area.x + 4.0 * PX, area.y + 6.0 * PX];
        painter.text(self.key, corner, Size::Small, Align::Left, surface.dim);
        if self.count > 1 {
            let at = [area.right() - 3.0 * PX, area.bottom() - 6.0 * PX];
            let count = self.count.to_string();
            // With an outline, as it lies over the picture.
            for [x, y] in [[-PX, 0.0], [PX, 0.0], [0.0, -PX], [0.0, PX]] {
                let at = [at[0] + x, at[1] + y];
                painter.text(&count, at, Size::Body, Align::Right, theme::INK);
            }
            painter.text(&count, at, Size::Body, Align::Right, surface.text);
        }
        ui.mark_focus(&response, area);
        let is_pressed = response.is_clicked || response.is_activated;
        if is_pressed {
            ui.answer(Feedback::Pressed);
        }
        is_pressed
    }
}

/// Shows a color, with an edge so that it can be seen on any surface.
fn sample(color: Color, on: Surface) -> Fill {
    Fill {
        color,
        border: theme::faded(on.text, 0.18),
        border_width: PX,
        ..Fill::default()
    }
}

/// A color to choose. Meant for a [`View::grid`](crate::View::grid) with many of them.
#[must_use = "it is only there after `show`"]
pub struct Swatch {
    color: Color,
    is_chosen: bool,
}

impl Swatch {
    pub fn new(color: Color) -> Self {
        Self {
            color,
            is_chosen: false,
        }
    }

    pub fn chosen(mut self, is_chosen: bool) -> Self {
        self.is_chosen = is_chosen;
        self
    }

    /// Returns whether it was clicked.
    pub fn show(self, ui: &mut Ui) -> bool {
        let area = ui.place(Wide::Fixed(16.0 * PX), 14.0 * PX);
        let id = ui.id("swatch");
        let response = ui.interact_with_mouse(id, area);
        if self.is_chosen || response.is_hovered {
            // A ring with a gap, so that it can be told from any color.
            let ring = Fill {
                border: ui.surface().text,
                border_width: PX,
                ..Fill::default()
            };
            ui.painter.rect(area.inset(-2.0 * PX), ring);
        }
        let surface = ui.surface();
        ui.painter.rect(area, sample(self.color, surface));
        if response.is_clicked {
            ui.answer(Feedback::Pressed);
        }
        response.is_clicked
    }
}
