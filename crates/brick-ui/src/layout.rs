//! Where things go: rows, columns, and parts that scroll.
//!
//! Components are shown one after the other, before anybody knows how large those are that come
//! later. So a container remembers how large it was in the last frame, and moves what it has
//! already drawn if that was wrong. A container that is new and whose contents depend on its size
//! is hidden for one frame.

use crate::painter::{Align, Fill, Rect, Vec2};
use crate::theme::{self, PX, Surface};
use crate::ui::{Id, Ui};

/// The place in the window that something is attached to.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    TopLeft,
    Top,
    TopRight,
    Left,
    Center,
    Right,
    BottomLeft,
    Bottom,
    BottomRight,
}

impl Anchor {
    /// Which share of the free room is to the left, and above.
    fn shares(self) -> Vec2 {
        let x = match self {
            Self::TopLeft | Self::Left | Self::BottomLeft => 0.0,
            Self::Top | Self::Center | Self::Bottom => 0.5,
            Self::TopRight | Self::Right | Self::BottomRight => 1.0,
        };
        let y = match self {
            Self::TopLeft | Self::Top | Self::TopRight => 0.0,
            Self::Left | Self::Center | Self::Right => 0.5,
            Self::BottomLeft | Self::Bottom | Self::BottomRight => 1.0,
        };
        [x, y]
    }
}

/// How wide something wants to be.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Wide {
    Fixed(f32),
    /// As wide as a column, or as this in a row.
    Fill(f32),
}

/// How high a container is.
#[derive(Clone, Copy, Debug)]
pub(crate) enum High {
    /// As its contents.
    Fit,
    /// The same, but no more than this.
    AtMost(f32),
    Fixed(f32),
}

/// A child of a row, for centering it when the height of the row is known.
struct Child {
    /// The number of its first rectangle.
    first: usize,
    height: f32,
    y: f32,
}

pub(crate) struct Layout {
    pub id: Id,
    is_row: bool,
    /// Where children go. Endless at the bottom if nothing limits it.
    area: Rect,
    gap: f32,
    align: Align,
    /// How far something may go on at the sides, up to the edge of the surface it is on.
    bleed: f32,
    /// Into how many equal parts a row is divided. 0 for as wide as each child is. After so many
    /// children, the next row begins.
    parts: usize,
    /// Where the current row begins.
    top: f32,
    /// Where the next child goes, and how many there are.
    pen: f32,
    count: usize,
    /// Of the largest child, across the direction of the layout.
    across: f32,
    children: Vec<Child>,
    /// What has a spring in front of it: the number of its first rectangle, and how long the spring
    /// was taken to be.
    spring: Option<(usize, f32)>,
    /// A part that takes all the room there is, and where it ends.
    greedy: Option<(Id, f32)>,
    /// Whether that part is only as high as its contents if those are small.
    is_loose: bool,
    /// Whether it is as wide as its contents, but nobody knows yet how wide that is.
    is_new: bool,
}

impl Layout {
    pub fn window([width, height]: Vec2) -> Self {
        Self {
            id: 0,
            is_row: false,
            area: Rect::new(0.0, 0.0, width, height),
            gap: 0.0,
            align: Align::Left,
            bleed: 0.0,
            parts: 0,
            top: 0.0,
            pen: 0.0,
            count: 0,
            across: 0.0,
            children: Vec::new(),
            spring: None,
            greedy: None,
            is_loose: false,
            is_new: false,
        }
    }

    /// The start of the next child, along the direction of the layout.
    fn next(&self) -> f32 {
        self.pen + if self.pen > 0.0 { self.gap } else { 0.0 }
    }

    fn part_width(&self) -> f32 {
        let parts = self.parts as f32;
        (self.area.width - self.gap * (parts - 1.0)) / parts
    }
}

/// Everything about a container.
#[derive(Clone, Copy)]
pub(crate) struct Shape {
    pub is_row: bool,
    pub gap: f32,
    /// Left, top, right, bottom.
    pub pad: [f32; 4],
    /// `None` is as wide as there is room, or as its contents if it fits them.
    pub width: Option<f32>,
    pub fits: bool,
    pub height: High,
    pub align: Align,
    pub parts: usize,
    pub at: Option<At>,
    pub surface: Option<Surface>,
    pub has_shadow: bool,
}

#[derive(Clone, Copy)]
pub(crate) enum At {
    Area(Rect),
    Anchor(Anchor, Vec2),
}

impl Default for Shape {
    fn default() -> Self {
        Self {
            is_row: false,
            gap: theme::GAP,
            pad: [0.0; 4],
            width: None,
            fits: false,
            height: High::Fit,
            align: Align::Left,
            parts: 0,
            at: None,
            surface: None,
            has_shadow: false,
        }
    }
}

impl Ui {
    fn layout(&mut self) -> &mut Layout {
        self.layouts.last_mut().expect("the window is always there")
    }

    /// Takes room for something and returns where it goes.
    pub(crate) fn place(&mut self, width: Wide, height: f32) -> Rect {
        let first = self.painter.count();
        let id = self.layout().id;
        let known = self.memory(id).size;
        let layout = self.layout();
        if layout.parts > 0 && layout.count > 0 && layout.count.is_multiple_of(layout.parts) {
            layout.top += layout.across + layout.gap;
            (layout.pen, layout.across) = (0.0, 0.0);
        }
        let start = layout.next();
        layout.count += 1;
        if layout.is_row {
            let room = (layout.area.width - start).max(0.0);
            let wanted = match width {
                _ if layout.parts > 0 => layout.part_width(),
                Wide::Fixed(width) | Wide::Fill(width) => width,
            };
            let width = wanted.min(room);
            let row = if layout.area.height.is_finite() {
                layout.area.height
            } else {
                known.map_or(height, |[_, y]| y).max(height)
            };
            let y = if layout.parts > 0 {
                layout.area.y + layout.top
            } else {
                layout.area.y + (row - height) * 0.5
            };
            layout.children.push(Child { first, height, y });
            // Also what does not fit, or a spring would never know that it is too long.
            layout.pen = start + wanted;
            layout.across = layout.across.max(height);
            let place = Rect::new(layout.area.x + start, y, width, height);
            self.is_unknown |= self.layout().is_new && self.layout().parts > 0;
            place
        } else {
            let fills = matches!(width, Wide::Fill(_));
            let (width, wanted) = match width {
                Wide::Fixed(width) => (width.min(layout.area.width), width),
                Wide::Fill(wanted) => (layout.area.width, wanted),
            };
            layout.pen = start + height;
            layout.across = layout.across.max(wanted);
            let x = layout.area.x + (layout.area.width - width) * layout.align.share();
            let place = Rect::new(x, layout.area.y + start, width, height);
            self.is_unknown |= self.layout().is_new && fills;
            place
        }
    }

    /// Takes up a line of the given height and returns where it is, for drawing something of one's
    /// own with [`Ui::painter`]. It cannot be clicked.
    pub fn reserve(&mut self, height: f32) -> Rect {
        self.place(Wide::Fill(0.0), height)
    }

    /// The same for something of a fixed width.
    pub fn reserve_area(&mut self, [width, height]: Vec2) -> Rect {
        self.place(Wide::Fixed(width), height)
    }

    /// Room for components in the current container, in points.
    pub fn width(&self) -> f32 {
        self.layouts.last().map_or(0.0, |l| l.area.width)
    }

    /// Whether the next component is the first one in its container.
    pub(crate) fn is_first(&self) -> bool {
        self.layouts.last().is_none_or(|layout| layout.count == 0)
    }

    /// Takes up a line that is set apart from the one above.
    pub(crate) fn divided_row(&mut self, height: f32) -> Rect {
        let is_first = self.is_first();
        let area = self.place(Wide::Fill(0.0), height);
        if !is_first {
            let line = self.surface().line;
            self.fill(Rect { height: PX, ..area }, line);
        }
        area
    }

    /// A line and what is at its sides, for lighting all of it up.
    pub(crate) fn behind_row(&self, area: Rect) -> Rect {
        let bleed = self.layouts.last().map_or(0.0, |layout| layout.bleed);
        Rect {
            x: area.x - bleed,
            width: area.width + 2.0 * bleed,
            ..area
        }
    }

    /// Shows a container and what is in it, and returns what `contents` returns.
    pub(crate) fn contain<R>(
        &mut self,
        name: &str,
        shape: Shape,
        contents: impl FnOnce(&mut Self, Rect) -> R,
    ) -> R {
        let id = self.id(name);
        let known = self.memory(id).size;
        let [left, top, right, bottom] = shape.pad;
        let first = self.painter.count();
        let guess = known.map_or([0.0; 2], |[x, y]| [x + left + right, y + top + bottom]);
        let parent = self.layout();
        let room = match shape.at {
            Some(At::Area(area)) => area.width,
            Some(At::Anchor(_, margin)) => self.size()[0] - 2.0 * margin[0],
            None if parent.parts > 0 => parent.part_width(),
            None if parent.is_row => parent.area.width - parent.next(),
            None => parent.area.width,
        };
        let fits = shape.fits && shape.width.is_none();
        let width = match shape.width {
            Some(width) => width.min(room),
            // Those that fit their contents start as wide as they were.
            None if fits && known.is_some() => guess[0].min(room),
            None => room,
        };
        let height = match (shape.at, shape.height) {
            (Some(At::Area(area)), High::Fit) if area.height > 0.0 => area.height,
            (_, High::Fixed(height)) => height,
            (_, High::AtMost(most)) => guess[1].min(most),
            _ => guess[1],
        };
        let is_fixed = matches!(shape.height, High::Fixed(_))
            || matches!(shape.at, Some(At::Area(area)) if area.height > 0.0);
        let outer = match shape.at {
            Some(At::Area(area)) => Rect::new(area.x, area.y, width, height),
            Some(At::Anchor(anchor, margin)) => self.attach(anchor, margin, [width, height]),
            None => {
                let is_wide = !fits && shape.width.is_none();
                self.is_unknown |= self.layout().is_new && is_wide;
                let across = self.layout().across;
                let place = self.place(Wide::Fixed(width), height);
                if !self.layout().is_row {
                    // How wide it wants to be shows at its end.
                    self.layout().across = across;
                }
                place
            }
        };
        let backs = usize::from(shape.surface.is_some()) * 2;
        let back = self.painter.reserve(backs);
        let most = match shape.height {
            High::AtMost(most) => most,
            _ if is_fixed => height,
            _ => f32::INFINITY,
        };
        let area = Rect::new(
            outer.x + left,
            outer.y + top,
            (width - left - right).max(0.0),
            most - top - bottom,
        );
        self.layouts.push(Layout {
            id,
            is_row: shape.is_row,
            // A row that fits its contents is centered in what it was.
            area: if is_fixed || !shape.is_row {
                area
            } else {
                Rect {
                    height: f32::INFINITY,
                    ..area
                }
            },
            gap: shape.gap,
            align: shape.align,
            bleed: shape
                .surface
                .map_or(0.0, |surface| left - surface.fill.border_width),
            parts: shape.parts,
            is_loose: !is_fixed,
            is_new: known.is_none() && fits,
            ..Layout::window([0.0; 2])
        });
        if let Some(surface) = shape.surface {
            self.surfaces.push(surface);
        }
        let result = contents(self, outer);
        if shape.surface.is_some() {
            self.surfaces.pop();
        }
        let size = self.finish(is_fixed);
        if fits && !shape.is_row {
            // Children were centered in the width that it was taken to have.
            let by = (size[0] - area.width) * shape.align.share();
            let end = self.painter.count();
            self.painter.shift(first..end, [by, 0.0]);
        }
        let real = [
            if fits { size[0] + left + right } else { width },
            if is_fixed {
                height
            } else {
                (size[1] + top + bottom).min(most)
            },
        ];
        let wanted = shape.width.unwrap_or(size[0] + left + right);
        let outer = self.settle(shape, outer, (real, wanted), first);
        if let Some(surface) = shape.surface {
            if shape.has_shadow {
                let below = Rect {
                    y: outer.y + 3.0 * PX,
                    ..outer
                };
                self.painter.rect_at(back, below, theme::SHADOW);
            }
            self.painter.rect_at(back + 1, outer, surface.fill);
        }
        // Everything in the outermost container appears at once.
        let is_outermost = shape.at.is_some() || self.layouts.len() == 1;
        if is_outermost && std::mem::take(&mut self.is_unknown) {
            self.painter.hide(first);
        }
        self.last_area = outer;
        result
    }

    /// Ends the innermost layout: puts its children in the middle, and stretches its spring. Returns
    /// how large its contents are.
    fn finish(&mut self, is_fixed: bool) -> Vec2 {
        let end = self.painter.count();
        let layout = self.layouts.pop().expect("a layout is open");
        let mut pen = layout.pen;
        if let Some((from, used)) = layout.spring {
            let room = if layout.is_row {
                layout.area.width
            } else if is_fixed {
                layout.area.height
            } else {
                0.0
            };
            let free = (room - (pen - used)).max(0.0);
            pen += free - used;
            let by = if layout.is_row {
                [free - used, 0.0]
            } else {
                [0.0, free - used]
            };
            self.painter.shift(from..end, by);
            self.memory(layout.id).spring = free;
        }
        if layout.is_row && layout.parts == 0 {
            let height = if is_fixed {
                layout.area.height
            } else {
                layout.across
            };
            for (i, child) in layout.children.iter().enumerate() {
                let by = layout.area.y + (height - child.height) * 0.5 - child.y;
                if by != 0.0 {
                    let next = layout.children.get(i + 1).map_or(end, |next| next.first);
                    self.painter.shift(child.first..next, [0.0, by]);
                }
            }
        }
        if let Some((part, after)) = layout.greedy {
            self.memory(part).below = Some(pen - after);
        }
        let size = if layout.is_row {
            [pen, layout.top + layout.across]
        } else {
            [layout.across, pen]
        };
        self.memory(layout.id).size = Some(size);
        size
    }

    /// Corrects where a container is now that its real size is known. `wanted` is how wide its
    /// contents are.
    fn settle(
        &mut self,
        shape: Shape,
        outer: Rect,
        ([width, height], wanted): (Vec2, f32),
        first: usize,
    ) -> Rect {
        let end = self.painter.count();
        let mut real = Rect {
            width,
            height,
            ..outer
        };
        match shape.at {
            Some(At::Anchor(anchor, margin)) => real = self.attach(anchor, margin, [width, height]),
            Some(At::Area(_)) => {}
            None => {
                let layout = self.layout();
                if layout.is_row {
                    layout.across = layout.across.max(height);
                    if layout.parts == 0 {
                        layout.pen += width - outer.width;
                    }
                    if let Some(child) = layout.children.last_mut() {
                        child.height = height;
                    }
                } else {
                    layout.pen += height - outer.height;
                    layout.across = layout.across.max(wanted);
                    real.x += (outer.width - width) * layout.align.share();
                }
            }
        }
        let by = [real.x - outer.x, real.y - outer.y];
        if by != [0.0; 2] {
            self.painter.shift(first..end, by);
        }
        real
    }

    fn attach(&self, anchor: Anchor, margin: Vec2, size: Vec2) -> Rect {
        let window = self.size();
        let shares = anchor.shares();
        let [x, y] = std::array::from_fn(|a| {
            margin[a] + (window[a] - 2.0 * margin[a] - size[a]) * shares[a]
        });
        Rect::new(x, y, size[0], size[1])
    }

    /// Scrolls just far enough to show an area.
    pub(crate) fn scroll_to(&mut self, area: Rect) {
        let Some((id, view)) = self.scrolls.last().copied() else {
            return;
        };
        let above = (view.y - area.y).max(0.0);
        let below = (area.bottom() - view.bottom()).max(0.0);
        let memory = self.memory(id);
        memory.goal = memory.scrolled + below - above;
    }
}

/// A container for other components, one below or next to the other.
///
/// ```ignore
/// View::row().gap(6.0).pad(12.0).surface(theme::GLASS).anchor(Anchor::Top, 18.0).show(ui, |ui| {
///     Icon::new(icons::GEM).show(ui);
///     Text::new("250").show(ui);
/// });
/// ```
#[derive(Clone, Copy)]
#[must_use = "it is only there after `show`"]
pub struct View {
    shape: Shape,
}

impl View {
    /// One below the other.
    pub fn column() -> Self {
        Self {
            shape: Shape::default(),
        }
    }

    /// Next to each other, centered on one line.
    pub fn row() -> Self {
        Self {
            shape: Shape {
                is_row: true,
                ..Shape::default()
            },
        }
    }

    /// Rows of this many, with an equal share of the width for each.
    pub fn grid(parts: usize) -> Self {
        Self {
            shape: Shape {
                is_row: true,
                parts,
                ..Shape::default()
            },
        }
    }

    /// Between the components.
    pub fn gap(mut self, gap: f32) -> Self {
        self.shape.gap = gap;
        self
    }

    /// Around the components, on all sides.
    pub fn pad(self, pad: f32) -> Self {
        self.pads(pad, pad)
    }

    /// Around the components: at the sides, and above and below.
    pub fn pads(mut self, aside: f32, above: f32) -> Self {
        self.shape.pad = [aside, above, aside, above];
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

    /// Makes it only as wide as its contents.
    pub fn fit(mut self) -> Self {
        self.shape.fits = true;
        self
    }

    /// Where components of a column go that are not as wide as it.
    pub fn align(mut self, align: Align) -> Self {
        self.shape.align = align;
        self
    }

    /// What it is made of. Components in it choose their colors to go with it. Without one, it
    /// cannot be seen.
    pub fn surface(mut self, surface: Surface) -> Self {
        self.shape.surface = Some(surface);
        self
    }

    /// Attaches it to a place in the window, so many points away from the edges. It no longer takes
    /// up room where it is written. Only as wide as its contents, unless it has a width.
    pub fn anchor(mut self, anchor: Anchor, margin: f32) -> Self {
        self.shape.at = Some(At::Anchor(anchor, [margin; 2]));
        self.fit()
    }

    /// Puts it into an area of the window. A height of 0 is as high as the contents.
    pub fn at(mut self, area: Rect) -> Self {
        self.shape.at = Some(At::Area(area));
        self
    }

    pub fn show<R>(self, ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
        ui.contain("view", self.shape, |ui, _| contents(ui))
    }
}

/// Empty room between two components.
pub struct Space;

impl Space {
    /// So many points.
    pub fn show(size: f32, ui: &mut Ui) {
        let layout = ui.layout();
        layout.pen += size;
    }

    /// All that is left, so that what comes next is at the end. Works once in each container: in
    /// rows, and in columns with a fixed height.
    pub fn fill(ui: &mut Ui) {
        let from = ui.painter.count();
        let id = ui.layout().id;
        let free = ui.memory(id).spring;
        let layout = ui.layout();
        layout.pen += free;
        layout.spring = Some((from, free));
    }
}

/// A part that scrolls if there is not enough room. Takes all the height that is left in a
/// container with a fixed height, also if something comes below it.
///
/// ```ignore
/// Scroll::new().show(ui, |ui| rows.iter().for_each(|row| Text::new(row).show(ui)));
/// ```
#[derive(Clone, Copy)]
#[must_use = "it is only there after `show`"]
pub struct Scroll<'a> {
    name: &'a str,
    gap: f32,
}

impl Default for Scroll<'_> {
    fn default() -> Self {
        Self::new()
    }
}

/// Of the bar at the side: how wide it is, and how far it is from the contents.
const BAR: f32 = 4.0 * PX;
const BAR_GAP: f32 = 4.0 * PX;

impl<'a> Scroll<'a> {
    pub fn new() -> Self {
        Self {
            name: "scroll",
            gap: theme::GAP,
        }
    }

    /// Between the components.
    pub fn gap(mut self, gap: f32) -> Self {
        self.gap = gap;
        self
    }

    /// Keeps apart how far different contents are scrolled that take turns in the same place.
    pub fn name(mut self, name: &'a str) -> Self {
        self.name = name;
        self
    }

    pub fn show<R>(self, ui: &mut Ui, contents: impl FnOnce(&mut Ui) -> R) -> R {
        let id = ui.id(self.name);
        let memory = *ui.memory(id);
        let content = memory.size.map_or(0.0, |[_, height]| height);
        let layout = ui.layout();
        let room = layout.area.height - layout.next() - memory.below.unwrap_or(0.0);
        let height = if layout.is_loose {
            room.min(content)
        } else {
            room
        }
        .max(0.0);
        ui.is_unknown |= memory.below.is_none() || memory.size.is_none();
        let view = ui.place(Wide::Fill(0.0), height);
        let layout = ui.layout();
        layout.greedy = Some((id, layout.pen));

        // What cannot be seen of the contents.
        let hidden = (content - height).max(0.0);
        // Outlines of what is at the edges may lie a little outside.
        let seen = Rect::new(
            view.x - 3.0 * PX,
            view.y - 2.0 * PX,
            view.width + 6.0 * PX,
            view.height + 3.0 * PX,
        );
        let bar = (hidden > 0.0).then(|| ui.scroll_bar(id, view, content));
        if ui.popup.is_none() && ui.is_over(seen) {
            ui.memory(id).goal -= ui.input.scroll;
        }
        let share = 1.0 - (-ui.seconds * 22.0).exp();
        let memory = ui.memory(id);
        // Limit it before drawing, or it would jump back at its ends.
        memory.goal = memory.goal.clamp(0.0, hidden);
        memory.scrolled += (memory.goal - memory.scrolled) * share;
        memory.scrolled = memory.scrolled.clamp(0.0, hidden);
        let scrolled = memory.scrolled;

        let clip = ui
            .scrolls
            .last()
            .map_or(seen, |(_, outer)| outer.overlap(&seen));
        ui.scrolls.push((id, clip));
        ui.painter.set_clip(Some(clip));
        ui.layouts.push(Layout {
            id,
            area: Rect {
                y: view.y - scrolled,
                width: view.width - bar.map_or(0.0, |_| BAR + BAR_GAP),
                height: f32::INFINITY,
                ..view
            },
            gap: self.gap,
            ..Layout::window([0.0; 2])
        });
        let result = contents(ui);
        let end = ui.finish(false);
        ui.scrolls.pop();
        let outer = ui.scrolls.last().map(|(_, view)| *view);
        ui.painter.set_clip(outer);

        // A line where something goes on.
        let line = ui.surface().line;
        for (is_cut, y) in [
            (scrolled > 0.5, view.y),
            (end[1] - scrolled > height + 0.5, view.bottom() - PX),
        ] {
            if is_cut {
                ui.fill(Rect::new(view.x, y, view.width, PX), line);
            }
        }
        result
    }
}

impl Ui {
    /// The bar next to something that scrolls, which can be dragged.
    fn scroll_bar(&mut self, owner: Id, view: Rect, content: f32) {
        let id = self.id("scroll bar");
        let share = view.height / content;
        let track = Rect {
            x: view.right() - BAR,
            width: BAR,
            ..view
        };
        // Easier to hit than it looks.
        let response = self.interact_with_mouse(id, track.inset(-2.0 * PX));
        let height = (track.height * share).max(16.0 * PX);
        let room = track.height - height;
        let hidden = content - view.height;
        let scrolled = self.memory(owner).scrolled;
        let y = track.y + room * scrolled / hidden;
        let cursor = self.input.cursor[1];
        if response.is_clicked {
            let on_bar = (y..y + height).contains(&cursor);
            self.grab = if on_bar { cursor - y } else { height * 0.5 };
        }
        if response.is_held {
            let goal = (cursor - self.grab - track.y) / room.max(1.0) * hidden;
            let memory = self.memory(owner);
            (memory.goal, memory.scrolled) = (goal, goal.clamp(0.0, hidden));
        }
        let surface = self.surface();
        self.painter
            .rect(track, Fill::round(surface.line, 2.0 * PX));
        let y = track.y + room * self.memory(owner).scrolled.clamp(0.0, hidden) / hidden;
        let color = theme::mix(surface.dim, surface.text, response.glow);
        let bar = Rect::new(track.x, y, BAR, height);
        self.painter.rect(bar, Fill::round(color, 2.0 * PX));
    }
}
