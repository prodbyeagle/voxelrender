//! The windows of the interface: cards with a title, and groups on them.

use crate::labels::Heading;
use crate::layout::{Anchor, At, High, Shape};
use crate::painter::{Align, Picture, Rect};
use crate::text::Size;
use crate::theme::{self, PADDING, PX};
use crate::ui::{Feedback, Ui};
use std::borrow::Cow;

/// A window with a title. What is in it goes from top to bottom.
///
/// ```ignore
/// Card::new("Einstellungen").tabs(&PAGES, &mut page).at(area).show(ui, |ui| {
///     Scroll::new().show(ui, |ui| show_page(ui, page));
///     is_done = Button::new("Fertig").primary().show(ui);
/// });
/// ```
#[must_use = "it is only there after `show`"]
pub struct Card<'a> {
    title: Cow<'a, str>,
    hint: Cow<'a, str>,
    picture: Option<Picture>,
    tabs: Option<(&'a [&'a str], &'a mut usize)>,
    shape: Shape,
}

const TITLE: f32 = 34.0 * PX;
const TAB: f32 = 19.0 * PX;

impl<'a> Card<'a> {
    pub fn new(title: impl Into<Cow<'a, str>>) -> Self {
        Self {
            title: title.into(),
            hint: "".into(),
            picture: None,
            tabs: None,
            shape: Shape {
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

    /// Pages to choose from. Without room for their names, those are cut off, and a whole one shows
    /// up under the mouse.
    pub fn tabs(mut self, pages: &'a [&'a str], chosen: &'a mut usize) -> Self {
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
        self.shape.surface = Some(ui.look.card);
        self.shape.pad = [PADDING, head + PADDING, PADDING, PADDING];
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
        let surface = ui.surface();
        let y = head.y + TITLE * 0.5 + PX;
        let (mut left, end) = (head.x + PADDING, head.right() - PADDING);
        let painter = &mut ui.painter;
        if let Some(picture) = self.picture {
            let side = painter.picture_side(picture, true);
            painter.picture(picture, [left + side * 0.5, y], true, 1.0);
            left += side + 6.0 * PX;
        }
        let room = end - left;
        let title = painter.shorten(&self.title, Size::Large, room);
        painter.text(&title, [left, y], Size::Large, Align::Left, surface.text);
        let room = room - painter.measure(&title, Size::Large) - 2.0 * theme::GAP;
        if painter.measure(&self.hint, Size::Small) <= room {
            let at = [end, y + 2.0 * PX];
            painter.text(&self.hint, at, Size::Small, Align::Right, surface.dim);
        }
        let edge = Rect::new(head.x + PX, head.bottom() - PX, head.width - 2.0 * PX, PX);
        ui.fill(edge, surface.line);
        if let Some((pages, chosen)) = self.tabs {
            let width = head.width - 2.0 * PADDING;
            let area = Rect::new(head.x + PADDING, head.bottom() - TAB, width, TAB);
            show_tabs(ui, area, pages, chosen);
        }
    }
}

/// Names next to each other, with a line below the chosen one.
fn show_tabs(ui: &mut Ui, area: Rect, pages: &[&str], chosen: &mut usize) {
    const WIDEST: f32 = 16.0 * PX;
    const CLOSEST: f32 = 5.0 * PX;
    let id = ui.id("tabs");
    let response = ui.interact(id, area);
    let count = pages.len() as f32;
    let widths = |size| -> Vec<f32> {
        let names = pages.iter();
        names.map(|name| ui.painter.measure(name, size)).collect()
    };
    let gap = |widths: &[f32]| (area.width - widths.iter().sum::<f32>()) / (count - 1.0).max(1.0);
    let (mut size, mut wide) = (Size::Body, widths(Size::Body));
    if gap(&wide) < CLOSEST {
        (size, wide) = (Size::Small, widths(Size::Small));
    }
    // Without room for that either, names are cut off and all are equally wide.
    let is_tight = gap(&wide) < CLOSEST;
    if is_tight {
        wide.fill((area.width + CLOSEST) / count - CLOSEST);
    }
    let gap = gap(&wide).min(WIDEST);
    let mut left = area.x;
    let tabs: Vec<Rect> = wide
        .into_iter()
        .map(|width| {
            let tab = Rect::new(left, area.y, width, area.height);
            left += width + gap;
            tab
        })
        .collect();
    let cursor = ui.input.cursor;
    let is_over = |tab: &Rect| {
        let around = Rect::new(tab.x - gap * 0.5, tab.y, tab.width + gap, tab.height);
        around.contains(cursor)
    };
    let before = *chosen;
    if response.is_clicked
        && let Some(tab) = tabs.iter().position(is_over)
    {
        *chosen = tab;
    }
    let step = response.change.signum() as isize;
    *chosen = chosen.saturating_add_signed(step).min(pages.len() - 1);
    if *chosen != before {
        ui.answer(Feedback::Pressed);
    }
    let surface = ui.surface();
    for (i, (name, tab)) in pages.iter().zip(&tabs).enumerate() {
        let is_lit = response.is_hovered && is_over(tab);
        let color = if i == *chosen || is_lit {
            surface.text
        } else {
            surface.dim
        };
        let shown = ui.painter.shorten(name, size, tab.width);
        let at = [tab.x, tab.middle()[1] - PX];
        ui.painter.text(&shown, at, size, Align::Left, color);
        if is_lit && is_tight {
            ui.tip = Some(((*name).into(), [tab.middle()[0], tab.bottom() + 2.0 * PX]));
        }
    }
    let goal = tabs[*chosen];
    let mark = Rect {
        x: ui.approach(id, 1, goal.x - area.x) + area.x,
        y: area.bottom() - 2.0 * PX,
        width: goal.width,
        height: 2.0 * PX,
    };
    ui.fill(mark, surface.accent);
    if response.is_focused {
        let around = Rect::new(
            goal.x - 2.0 * PX,
            goal.y + PX,
            goal.width + 4.0 * PX,
            goal.height - 5.0 * PX,
        );
        ui.mark_focus(&response, around);
    }
}

/// Rows that belong together, with a title above.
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
            bleed: theme::BLEED,
            gap: 0.0,
            ..Shape::default()
        };
        ui.contain(self.title, shape, |ui, _| contents(ui))
    }
}
