//! What is only there to be seen: text, icons, keys and bars.

use crate::layout::Wide;
use crate::painter::{Align, Color, Fill, Picture, Rect, Vec2};
use crate::text::Size;
use crate::theme::{self, PX, WHITE_BRICK};
use crate::ui::Ui;
use std::borrow::Cow;

/// Text, in one line or in several.
///
/// ```ignore
/// Text::new("Angekommen").size(Size::Large).color(theme::GOLD).show(ui);
/// Text::new(description).dim().wrap().show(ui);
/// ```
#[must_use = "it is only there after `show`"]
pub struct Text<'a> {
    text: Cow<'a, str>,
    size: Size,
    color: Option<Color>,
    is_dim: bool,
    align: Align,
    wraps: bool,
}

impl<'a> Text<'a> {
    pub fn new(text: impl Into<Cow<'a, str>>) -> Self {
        Self {
            text: text.into(),
            size: Size::Body,
            color: None,
            is_dim: false,
            align: Align::Left,
            wraps: false,
        }
    }

    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    pub fn bold(self) -> Self {
        self.size(Size::Bold)
    }

    /// The color of the surface it is on if this is not given.
    pub fn color(mut self, color: Color) -> Self {
        self.color = Some(color);
        self
    }

    /// For what matters less.
    pub fn dim(mut self) -> Self {
        self.is_dim = true;
        self
    }

    /// Where it is in the width of its column.
    pub fn align(mut self, align: Align) -> Self {
        self.align = align;
        self
    }

    /// Goes on in the next line if there is not enough room. It is cut off otherwise.
    pub fn wrap(mut self) -> Self {
        self.wraps = true;
        self
    }

    pub fn show(self, ui: &mut Ui) {
        let surface = ui.surface();
        let usual = if self.is_dim {
            surface.dim
        } else {
            surface.text
        };
        let color = self.color.unwrap_or(usual);
        let lines = if self.wraps {
            ui.painter.wrap(&self.text, self.size, ui.width())
        } else {
            vec![self.text.into_owned()]
        };
        let height = self.size.line();
        for line in lines {
            let width = ui.painter.measure(&line, self.size);
            let wide = if self.align == Align::Left {
                Wide::Fixed(width)
            } else {
                Wide::Fill(width)
            };
            let area = ui.place(wide, height);
            let line = ui.painter.shorten(&line, self.size, area.width);
            let at = [
                area.x + area.width * self.align.share(),
                area.y + height * 0.5,
            ];
            ui.painter.text(&line, at, self.size, self.align, color);
        }
    }
}

/// A picture with an outline.
#[must_use = "it is only there after `show`"]
pub struct Icon {
    picture: Picture,
    is_large: bool,
    opacity: f32,
}

impl Icon {
    pub fn new(picture: Picture) -> Self {
        Self {
            picture,
            is_large: false,
            opacity: 1.0,
        }
    }

    /// Twice as large.
    pub fn large(mut self) -> Self {
        self.is_large = true;
        self
    }

    /// From 0 to 1.
    pub fn opacity(mut self, opacity: f32) -> Self {
        self.opacity = opacity;
        self
    }

    pub fn show(self, ui: &mut Ui) {
        let side = ui.painter.picture_side(self.picture, self.is_large);
        let area = ui.place(Wide::Fixed(side), side);
        ui.painter
            .picture(self.picture, area.middle(), self.is_large, self.opacity);
    }
}

/// A key of the keyboard, and what it does if there is a second text.
///
/// ```ignore
/// Key::new("Esc").action("Zurück").show(ui);
/// ```
#[must_use = "it is only there after `show`"]
pub struct Key<'a> {
    name: &'a str,
    action: &'a str,
}

const KEY_HEIGHT: f32 = 15.0 * PX;

impl<'a> Key<'a> {
    pub fn new(name: &'a str) -> Self {
        Self { name, action: "" }
    }

    pub fn action(mut self, action: &'a str) -> Self {
        self.action = action;
        self
    }

    /// How wide it is, in points.
    pub fn width(&self, ui: &Ui) -> f32 {
        let action = match self.action {
            "" => 0.0,
            action => theme::GAP + ui.painter.measure(action, Size::Body),
        };
        Self::cap(ui, self.name) + action
    }

    fn cap(ui: &Ui, name: &str) -> f32 {
        (ui.painter.measure(name, Size::Body) + 9.0 * PX).max(KEY_HEIGHT)
    }

    pub fn show(self, ui: &mut Ui) {
        let area = ui.place(Wide::Fixed(self.width(ui)), KEY_HEIGHT);
        let cap = Rect {
            width: Self::cap(ui, self.name),
            ..area
        };
        ui.painter.rect(cap, WHITE_BRICK.fill(0.0, 0.0, 2.0 * PX));
        let [x, y] = cap.middle();
        let at = [x, y - PX];
        ui.painter
            .text(self.name, at, Size::Body, Align::Center, theme::INK);
        let at = [cap.right() + theme::GAP, y - PX];
        let color = ui.surface().text;
        ui.painter
            .text(self.action, at, Size::Body, Align::Left, color);
    }
}

/// A short note on dark glass, such as the name of a place in the world.
///
/// ```ignore
/// Badge::new("120 m").at([x, y]).show(ui);
/// ```
#[must_use = "it is only there after `show`"]
pub struct Badge<'a> {
    text: &'a str,
    picture: Option<Picture>,
    size: Size,
    at: Option<Vec2>,
}

impl<'a> Badge<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            text,
            picture: None,
            size: Size::Small,
            at: None,
        }
    }

    pub fn icon(mut self, picture: Picture) -> Self {
        self.picture = Some(picture);
        self
    }

    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    /// The middle of it, anywhere in the window.
    pub fn at(mut self, at: Vec2) -> Self {
        self.at = Some(at);
        self
    }

    /// How large it is, in points.
    pub fn area(&self, ui: &Ui) -> Vec2 {
        let mut width = ui.painter.measure(self.text, self.size) + 10.0 * PX;
        let mut height = self.size.line() + 4.0 * PX;
        if let Some(picture) = self.picture {
            let side = ui.painter.picture_side(picture, false);
            width += side + 4.0 * PX;
            height = height.max(side + 4.0 * PX);
        }
        [width, height]
    }

    pub fn show(self, ui: &mut Ui) {
        let size = self.area(ui);
        let area = match self.at {
            Some(at) => Rect::around(at, size),
            None => ui.place(Wide::Fixed(size[0]), size[1]),
        };
        ui.painter.rect(area, theme::GLASS.fill);
        let [_, y] = area.middle();
        if let Some(picture) = self.picture {
            let side = ui.painter.picture_side(picture, false);
            let at = [area.x + 4.0 * PX + side * 0.5, y];
            ui.painter.picture(picture, at, false, 1.0);
        }
        let at = [area.right() - 5.0 * PX, y];
        ui.painter
            .text(self.text, at, self.size, Align::Right, theme::WHITE);
    }
}

/// Two pieces of text at the ends of a line: what something is called, and what it is.
#[must_use = "it is only there after `show`"]
pub struct Fact<'a> {
    name: &'a str,
    value: Cow<'a, str>,
    size: Size,
}

impl<'a> Fact<'a> {
    pub fn new(name: &'a str, value: impl Into<Cow<'a, str>>) -> Self {
        Self {
            name,
            value: value.into(),
            size: Size::Body,
        }
    }

    pub fn size(mut self, size: Size) -> Self {
        self.size = size;
        self
    }

    pub fn show(self, ui: &mut Ui) {
        let painter = &ui.painter;
        let between = 2.0 * theme::GAP;
        let widths = |size| {
            [self.name, &self.value]
                .map(|text| painter.measure(text, size))
                .iter()
                .sum()
        };
        let wanted: f32 = widths(self.size);
        let wanted = wanted + between;
        let size = if wanted <= ui.width() {
            self.size
        } else {
            Size::Small
        };
        let height = (self.size.line() + 5.0 * PX).round();
        let area = ui.place(Wide::Fill(wanted), height);
        let (surface, y) = (ui.surface(), area.middle()[1]);
        let painter = &mut ui.painter;
        // The value matters more, so the name makes way first.
        let value = painter.shorten(&self.value, size, area.width);
        let room = area.width - painter.measure(&value, size) - between;
        let name = painter.shorten(self.name, size, room);
        painter.text(&name, [area.x, y], size, Align::Left, surface.dim);
        let end = [area.right(), y];
        painter.text(&value, end, size, Align::Right, surface.text);
    }
}

/// A title for what comes below it.
#[must_use = "it is only there after `show`"]
pub struct Heading<'a> {
    text: &'a str,
}

impl<'a> Heading<'a> {
    pub fn new(text: &'a str) -> Self {
        Self { text }
    }

    pub fn show(self, ui: &mut Ui) {
        // Closer to what it belongs to than to what comes before.
        let above = if ui.is_first() { 0.0 } else { 6.0 * PX };
        let wanted = ui.painter.measure(self.text, Size::Bold);
        let area = ui.place(Wide::Fill(wanted), Size::Bold.line() + above);
        let text = ui.painter.shorten(self.text, Size::Bold, area.width);
        let at = [area.x + PX, area.bottom() - Size::Bold.line() * 0.5];
        let color = ui.surface().accent;
        ui.painter.text(&text, at, Size::Bold, Align::Left, color);
    }
}

/// A line between things.
pub struct Line;

impl Line {
    pub fn show(ui: &mut Ui) {
        let area = ui.place(Wide::Fill(0.0), PX);
        let color = ui.surface().line;
        ui.fill(area, color);
    }
}

/// How much there is of something: health, or how far something is done.
///
/// ```ignore
/// Progress::new(health).color(theme::BRICK).steps(10).show(ui);
/// ```
#[must_use = "it is only there after `show`"]
pub struct Progress {
    share: f32,
    color: Color,
    height: f32,
    width: Option<f32>,
    steps: usize,
}

impl Progress {
    /// `share` goes from 0 to 1.
    pub fn new(share: f32) -> Self {
        Self {
            share: share.clamp(0.0, 1.0),
            color: theme::GOLD,
            height: 8.0 * PX,
            width: None,
            steps: 0,
        }
    }

    pub fn color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    /// In points. As wide as there is room for if this is not given.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// In points.
    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    /// Divides it into so many parts.
    pub fn steps(mut self, steps: usize) -> Self {
        self.steps = steps;
        self
    }

    pub fn show(self, ui: &mut Ui) {
        let wide = self.width.map_or(Wide::Fill(60.0 * PX), Wide::Fixed);
        let area = ui.place(wide, self.height);
        ui.painter.rect(area, ui.look.groove());
        ui.painter.pour(area, self.share, self.color);
        let inside = area.inset(PX);
        for step in 1..self.steps {
            let x = inside.x + inside.width * step as f32 / self.steps as f32;
            let line = Rect::new((x / PX).round() * PX, inside.y, PX, inside.height);
            ui.fill(line, theme::faded(theme::INK, 0.55));
        }
    }
}

impl crate::Painter {
    /// Fills a groove with a color, up to a share of its width.
    pub(crate) fn pour(&mut self, groove: Rect, share: f32, color: Color) {
        let inside = groove.inset(PX);
        let fill = Fill {
            color,
            radius: PX,
            light: theme::mix(color, theme::WHITE, 0.55),
            shade: theme::mix(color, theme::INK, 0.25),
            ..Fill::default()
        };
        let filled = Rect {
            width: inside.width * share,
            ..inside
        };
        self.rect(filled, fill);
    }
}

impl Ui {
    /// A small sign with its upper edge at a point, over everything else.
    pub(crate) fn show_tip(&mut self, text: &str, [x, y]: Vec2) {
        let badge = Badge::new(text).size(Size::Body);
        let [width, height] = badge.area(self);
        let side = width * 0.5 + theme::GAP;
        let x = x.clamp(side, (self.size()[0] - side).max(side));
        self.painter.raise(true);
        self.painter.set_clip(None);
        badge.at([x, y + height * 0.5]).show(self);
        self.painter.raise(false);
    }
}
