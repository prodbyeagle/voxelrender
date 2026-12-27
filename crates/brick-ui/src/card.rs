//! The windows of the interface: cards with a wall of bricks at the top, and groups on them.

use crate::labels::Heading;
use crate::layout::{Anchor, At, High, Shape};
use crate::painter::{Align, Fill, Picture, Rect};
use crate::text::Size;
use crate::theme::{self, INK, PADDING, PX, WALL};
use crate::ui::{Feedback, Ui};
use std::borrow::Cow;

/// A window with a title. What is in it goes from top to bottom.
///
/// ```ignore
/// Card::new("Einstellungen").icon(icons::GEAR).tabs(&PAGES, &mut page).at(area).show(ui, |ui| {
///     Scroll::new().show(ui, |ui| show_page(ui, page));
///     is_done = Button::new("Fertig").primary().show(ui);
/// });
/// ```
#[must_use = "it is only there after `show`"]
pub struct Card<'a> {
    title: Cow<'a, str>,
    hint: Cow<'a, str>,
    picture: Option<Picture>,
    tabs: Option<(&'a [(&'a str, Picture)], &'a mut usize)>,
    shape: Shape,
}

const TITLE: f32 = 30.0 * PX;
const TAB: f32 = 21.0 * PX;

impl<'a> Card<'a> {
    pub fn new(title: impl Into<Cow<'a, str>>) -> Self {
        Self {
            title: title.into(),
            hint: "".into(),
            picture: None,
            tabs: None,
            shape: Shape {
                has_shadow: true,
                gap: theme::GAP,
                ..Shape::default()
            },
        }
    }

    /// Next to the title.
    pub fn icon(mut self, picture: Picture) -> Self {
        self.picture = Some(picture);
        self
    }

    /// A short note at the end of the title.
    pub fn hint(mut self, hint: impl Into<Cow<'a, str>>) -> Self {
        self.hint = hint.into();
        self
    }

    /// Pages to choose from. Without room for their names, there are only pictures, and a name
    /// shows up under the mouse.
    pub fn tabs(mut self, pages: &'a [(&'a str, Picture)], chosen: &'a mut usize) -> Self {
        self.tabs = Some((pages, chosen));
        self
    }

    /// In points. As wide as there is room for if this is not given.
    pub fn width(mut self, width: f32) -> Self {
        self.shape.width = Some(width);
        self
    }

    /// In points. As high as the contents if this is not given.
    pub fn height(mut self, height: f32) -> Self {
        self.shape.height = High::Fixed(height);
        self
    }

    /// As high as its contents, but not more than this. A [`Scroll`](crate::Scroll) in it gets
    /// smaller then.
    pub fn at_most(mut self, height: f32) -> Self {
        self.shape.height = High::AtMost(height);
        self
    }

    /// Attaches it to a place in the window, so many points away from the edges.
    pub fn anchor(mut self, anchor: Anchor, margin: f32) -> Self {
        self.shape.at = Some(At::Anchor(anchor, [margin; 2]));
        self
    }

    /// Puts it into an area of the window. A height of 0 is as high as the contents.
    pub fn at(mut self, area: Rect) -> Self {
        self.shape.at = Some(At::Area(area));
        self
    }

    pub fn show<R>(mut self, ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
        let tabs = if self.tabs.is_some() { TAB } else { 0.0 };
        let head = TITLE + tabs;
        let foot = PADDING + theme::CARD_DEPTH;
        self.shape.surface = Some(ui.look.card);
        self.shape.pad = [PADDING, head + PADDING, PADDING, foot];
        ui.contain("card", self.shape, |ui, area| {
            let head = Rect {
                height: head,
                ..area
            };
            self.show_head(ui, head);
            contents(ui)
        })
    }

    fn show_head(self, ui: &mut Ui, head: Rect) {
        // The wall goes on below, where it is cut off, so that only its upper corners are round.
        ui.painter.set_clip(Some(head));
        let wall = Rect {
            height: head.height + 2.0 * WALL.fill.radius,
            ..head
        };
        ui.painter.rect(wall, WALL.fill);
        let y = head.y + TITLE * 0.5 + PX;
        let mut left = head.x + PADDING;
        if let Some(picture) = self.picture {
            let side = ui.painter.picture_side(picture, true);
            let at = [left + side * 0.5, y];
            ui.painter.picture(picture, at, true, 1.0);
            left += side + 6.0 * PX;
        }
        let end = head.right() - PADDING;
        let painter = &mut ui.painter;
        let room = end - left;
        let title = painter.shorten(&self.title, Size::Large, room);
        painter.text(&title, [left, y], Size::Large, Align::Left, WALL.text);
        let room = room - painter.measure(&title, Size::Large) - 2.0 * theme::GAP;
        if painter.measure(&self.hint, Size::Small) <= room {
            painter.text(&self.hint, [end, y], Size::Small, Align::Right, WALL.dim);
        }
        if let Some((pages, chosen)) = self.tabs {
            let area = Rect::new(
                head.x + 5.0 * PX,
                head.bottom() - TAB,
                head.width - 10.0 * PX,
                TAB,
            );
            show_tabs(ui, area, pages, chosen);
        } else {
            let edge = Rect::new(head.x, head.bottom() - PX, head.width, PX);
            ui.fill(edge, INK);
        }
        let outer = ui.scrolls.last().map(|(_, view)| *view);
        ui.painter.set_clip(outer);
    }
}

/// Tabs like those of folders: the chosen one belongs to the page below.
fn show_tabs(ui: &mut Ui, area: Rect, pages: &[(&str, Picture)], chosen: &mut usize) {
    let id = ui.id("tabs");
    let response = ui.interact(id, area);
    let gap = 2.0 * PX;
    let width = (area.width + gap) / pages.len() as f32;
    let cursor = ui.input.cursor;
    let before = *chosen;
    if response.is_clicked {
        *chosen = ((cursor[0] - area.x) / width) as usize;
    }
    let step = response.change.signum() as isize;
    *chosen = chosen.saturating_add_signed(step).min(pages.len() - 1);
    if *chosen != before {
        ui.answer(Feedback::Pressed);
    }
    let has_room = |(name, picture): &(&str, Picture)| {
        let side = ui.painter.picture_side(*picture, false);
        ui.painter.measure(name, Size::Bold) + side + 12.0 * PX <= width - gap
    };
    let has_names = pages.iter().all(has_room);
    let look = ui.look;
    let edge = area.bottom() - PX;
    ui.fill(
        Rect::new(area.x - 5.0 * PX, edge, area.width + 10.0 * PX, PX),
        INK,
    );
    for (i, (name, picture)) in pages.iter().enumerate() {
        let is_chosen = i == *chosen;
        let tab = Rect::new(area.x + width * i as f32, area.y, width - gap, TAB);
        let is_lit = response.is_hovered && tab.contains(cursor);
        let lower = if is_chosen { 0.0 } else { 2.0 * PX };
        let (color, light, text) = if is_chosen {
            (look.card.fill.color, look.chosen_tab, look.card.text)
        } else if is_lit {
            (theme::rgb(0x5C6A9C), theme::rgb(0x7D8BBC), WALL.text)
        } else {
            (look.tab[0], look.tab[1], WALL.dim)
        };
        let face = Fill {
            color,
            radius: 3.0 * PX,
            border: INK,
            border_width: PX,
            light,
            ..Fill::default()
        };
        // Its lower end is hidden: behind the page, or behind the line above it.
        let shape = Rect {
            y: tab.y + lower,
            height: TAB + 6.0 * PX,
            ..tab
        };
        ui.painter.rect(shape, face);
        if !is_chosen {
            ui.fill(Rect::new(tab.x, edge, tab.width, PX), INK);
        }
        let label = Rect {
            y: tab.y + lower,
            height: TAB - lower,
            ..tab
        };
        let size = if is_chosen { Size::Bold } else { Size::Body };
        let shown = if has_names { name } else { "" };
        ui.caption(label, shown, Some(*picture), size, Align::Center, text);
        if is_lit && !has_names {
            ui.tip = Some(((*name).into(), [tab.middle()[0], tab.bottom() + 2.0 * PX]));
        }
    }
    if response.is_focused {
        let y = area.bottom() - 4.0 * PX;
        let mark = Rect::new(
            area.x + width * *chosen as f32 + 3.0 * PX,
            y,
            width - gap - 6.0 * PX,
            2.0 * PX,
        );
        ui.fill(mark, theme::SKY);
    }
}

/// Rows that belong together, on a darker part of a card, with a title above.
///
/// ```ignore
/// Group::new("Licht").show(ui, |ui| {
///     Toggle::new("Schatten", &mut has_shadows).show(ui);
///     Slider::new("Sonne", &mut sun, (0.0, 2.0)).show(ui);
/// });
/// ```
#[must_use = "it is only there after `show`"]
pub struct Group<'a> {
    title: &'a str,
}

impl<'a> Group<'a> {
    /// There is no title if it is empty.
    pub fn new(title: &'a str) -> Self {
        Self { title }
    }

    pub fn show<R>(self, ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
        if !self.title.is_empty() {
            Heading::new(self.title).show(ui);
        }
        let shape = Shape {
            surface: Some(ui.look.group),
            pad: [8.0 * PX, PX, 8.0 * PX, PX],
            gap: 0.0,
            ..Shape::default()
        };
        ui.contain(self.title, shape, |ui, _| contents(ui))
    }
}
