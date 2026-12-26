//! Controls that stack from top to bottom inside a panel.

use crate::theme::{Materials, Theme};
use crate::{Align, Color, Fill, Label, Painter, Pattern, Picture, Rect, Style, Vec2, theme};
use brick_core::png::Image;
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
    /// 1 for values that lie evenly on the slider. Above, small ones have more room, for ranges that go
    /// from one to many thousands. Those are rounded to two digits.
    pub bend: f32,
}

impl Slider<'_> {
    /// Where a value is, from 0 to 1.
    fn share(&self, value: f32) -> f32 {
        let (min, max) = self.range;
        ((value - min) / (max - min))
            .clamp(0.0, 1.0)
            .powf(1.0 / self.bend)
    }

    fn value(&self, share: f32) -> f32 {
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
}

/// How far a panel is scrolled.
#[derive(Clone, Copy, Default)]
struct Scroll {
    now: f32,
    /// Where it is headed. The view follows smoothly.
    goal: f32,
    /// Height of everything in the panel, as of the last frame.
    content: f32,
}

/// Something that grows on turf.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plant {
    pub picture: Picture,
    /// How common it is, compared to the others.
    pub share: f32,
}

/// A board of [`Ui::signpost`].
pub struct Entry<'a> {
    pub label: &'a str,
    pub picture: Picture,
    /// Whether it points to where one came from.
    pub is_back: bool,
}

/// Width and height of a slider's handle, and height of what it moves in.
const HANDLE: (f32, f32) = (12.0, 18.0);
const GROOVE: f32 = 9.0;
/// Width of a picture that stands for itself, without a name next to it.
const LARGE_PICTURE: f32 = 9.0 * 2.0;
/// Between a picture and the name next to it.
const PICTURE_GAP: f32 = 7.5;
/// Points between the places where a plant may stand.
const PLANT_STEP: f32 = 7.5;
/// How quickly everything takes on the look of another place.
const CHANGE_SPEED: f32 = 1.5;

/// Width of a picture next to text. Its pixels are as large as those of the letters, or it would
/// look coarse and too large. Only the smallest text would make it hard to see.
fn picture_side(style: Style) -> f32 {
    9.0 * style.pixel().max(Style::Body.pixel())
}

/// A random number from 0 to 1.
fn random(a: u32, b: u32) -> f32 {
    let mut h = a.wrapping_mul(0x9E37_79B1) ^ b.wrapping_mul(0x85EB_CA77);
    h = (h ^ h >> 15).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ h >> 12).wrapping_mul(0x297A_2D39);
    ((h ^ h >> 15) & 0xFFFF) as f32 / 65535.0
}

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
    /// Colors that belong to the place. The others are in [`theme`].
    pub theme: Theme,
    /// What `theme` is turning into. `None` before anything was chosen.
    goal: Option<Materials>,
    plants: Vec<Plant>,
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
    /// Of every panel, in the order in which they are shown, and which of them comes next.
    scrolls: Vec<Scroll>,
    panel: usize,
    /// From the middle of a slider's handle to where the mouse grabbed it.
    grab: f32,
    feedback: Option<Feedback>,
    /// The name of what the mouse is over, and the middle of its upper edge. Lies over all else.
    tip: Option<(String, Vec2)>,
}

impl Ui {
    /// `pictures` are what a [`Picture`] can stand for, in this order.
    pub fn new(device: &Device, pictures: &[Image]) -> Result<Self, String> {
        Ok(Self {
            painter: Painter::new(device, pictures)?,
            theme: Theme::new(Materials::default()),
            goal: None,
            plants: Vec::new(),
            input: Input::default(),
            last: Input::default(),
            seconds: 0.0,
            count: 0,
            active: None,
            focus: None,
            motion: Vec::new(),
            row: Rect::default(),
            view: Rect::default(),
            scrolls: Vec::new(),
            panel: 0,
            grab: 0.0,
            feedback: None,
            tip: None,
        })
    }

    /// Says what everything is built from, and what grows on it. If that was something else before,
    /// it changes slowly.
    pub fn build_from(&mut self, materials: Materials, plants: &[Plant]) {
        if self.goal.is_none() {
            self.theme = Theme::new(materials);
        }
        self.goal = Some(materials);
        self.plants.clear();
        self.plants.extend_from_slice(plants);
    }

    /// Starts a new frame. `scale` is the number of pixels per point, `seconds` the time passed.
    pub fn begin(&mut self, input: Input, scale: f32, seconds: f32) {
        self.painter.begin(scale);
        self.last = std::mem::replace(&mut self.input, input);
        self.seconds = seconds;
        self.tip = None;
        self.panel = 0;
        if let Some(goal) = self.goal.filter(|goal| *goal != self.theme.materials) {
            let share = 1.0 - (-seconds * CHANGE_SPEED).exp();
            self.theme = Theme::new(self.theme.materials.towards(&goal, share));
        }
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

    /// Whether the main mouse button is held.
    pub fn is_pressed(&self) -> bool {
        self.input.pressed
    }

    /// What the user did since the last call.
    pub fn take_feedback(&mut self) -> Option<Feedback> {
        self.feedback.take()
    }

    /// Records drawing the interface over `target`.
    pub fn render(&self, commands: &mut Commands, target: &Texture) {
        self.painter.render(commands, target);
    }

    /// A panel with a title. Its contents scroll if they do not fit.
    pub fn panel(&mut self, title: &str, hint: &str, area: Rect, contents: impl FnOnce(&mut Self)) {
        self.panel_with_foot(title, hint, area, contents, 0.0, |_| {});
    }

    /// How high a panel has to be for controls that are this high together.
    pub fn panel_height(contents: f32) -> f32 {
        theme::TITLE + contents + 0.75 * theme::RAGGED + theme::GAP
    }

    /// The same with something at the bottom that always stays in place, and is `foot` high.
    pub fn panel_with_foot(
        &mut self,
        title: &str,
        hint: &str,
        area: Rect,
        contents: impl FnOnce(&mut Self),
        foot: f32,
        foot_contents: impl FnOnce(&mut Self),
    ) {
        self.land(area, 1.0);
        let middle = area.y + theme::TURF + (theme::TITLE - theme::TURF) * 0.5;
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

        let below = theme::RAGGED * 0.75 + foot;
        self.view = Rect::new(
            area.x,
            area.y + theme::TITLE,
            area.width,
            area.height - theme::TITLE - below,
        );
        let panel = self.panel;
        self.panel += 1;
        if self.scrolls.len() <= panel {
            self.scrolls.resize(panel + 1, Scroll::default());
        }
        let scroll = &mut self.scrolls[panel];
        if self.view.contains(self.input.cursor) {
            scroll.goal -= self.input.scroll;
        }
        // Limit it before drawing, or the panel would jump back at its ends.
        let hidden = (scroll.content - self.view.height).max(0.0);
        scroll.goal = scroll.goal.clamp(0.0, hidden);
        scroll.now += (scroll.goal - scroll.now) * (1.0 - (-self.seconds * 22.0).exp());
        scroll.now = scroll.now.clamp(0.0, hidden);
        let scrolled = scroll.now;
        self.row = Rect::new(left, self.view.y - scrolled, right - left, theme::ROW);
        let start = self.row.y;
        self.painter.set_clip(Some(self.view));
        contents(self);
        self.painter.set_clip(None);

        let height = self.row.y - start;
        self.scrolls[panel].content = height;
        if hidden > 0.0 {
            let share = self.view.height / height;
            let y = self.view.y + self.view.height * scrolled / height;
            let bar = Rect::new(
                area.x + area.width - 10.5,
                y,
                2.0 * theme::BLOCK,
                self.view.height * share,
            );
            self.fill(bar, self.theme.raised_hover);
        }
        if foot > 0.0 {
            let y = self.view.y + self.view.height;
            self.view = Rect::new(area.x, y, area.width, foot);
            self.row = Rect::new(left, y, right - left, theme::ROW);
            foot_contents(self);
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
        let face = self.board(area, 0.0, 0.0, 3);
        self.caption(face, &text, Style::Body, theme::TEXT);
    }

    /// A piece of land with turf and plants on it: the background of a panel, without anything on
    /// it.
    pub fn land(&mut self, area: Rect, opacity: f32) {
        let seed = area.height as u32;
        self.grow(area, opacity, seed);
        let shadow = Rect::new(area.x, area.y + theme::VOXEL, area.width, area.height);
        let ragged = theme::RAGGED;
        let shadow_fill = Fill {
            ragged,
            seed,
            ..self.theme.shadow
        };
        self.painter.rect(shadow, shadow_fill.faded(opacity));
        let land = Fill {
            ragged,
            seed,
            ..self.theme.panel
        };
        self.painter.rect(area, land.faded(opacity));
        self.turf(area, opacity, seed);
    }

    /// Turf along the upper edge of something. It reaches a little beyond the sides.
    fn turf(&mut self, area: Rect, opacity: f32, seed: u32) {
        let turf = Rect::new(
            area.x - 2.0 * theme::BLOCK,
            area.y - 2.0 * theme::BLOCK,
            area.width + 4.0 * theme::BLOCK,
            theme::TURF + 2.0 * theme::VOXEL,
        );
        let fill = Fill {
            seed,
            ..self.theme.turf
        };
        self.painter.rect(turf, fill.faded(opacity));
    }

    /// Plants that stand on the upper edge of something.
    fn grow(&mut self, area: Rect, opacity: f32, seed: u32) {
        let total: f32 = self.plants.iter().map(|plant| plant.share).sum();
        let places = ((area.width - 2.0 * PLANT_STEP) / PLANT_STEP) as u32;
        if total <= 0.0 {
            return;
        }
        for i in 0..places {
            // They stand in groups, with gaps in between.
            let group = random(seed, i / 6 + 1000);
            if random(seed, i) > 0.15 + 0.7 * group * group {
                continue;
            }
            let mut pick = random(seed, i + 2000) * total;
            let plant = self.plants.iter().find(|plant| {
                pick -= plant.share;
                pick <= 0.0
            });
            let Some(plant) = plant.or(self.plants.last()) else {
                continue;
            };
            let x = area.x + PLANT_STEP * (i as f32 + 1.0 + random(seed, i + 3000));
            let shade = 0.85 + 0.2 * random(seed, i + 4000);
            let at = [x, area.y];
            self.painter.stand(plant.picture, at, shade, opacity);
        }
    }

    /// A dark board for what is there all the time, and should not draw attention.
    pub fn backdrop(&mut self, area: Rect) {
        let shadow = Rect::new(area.x, area.y + 2.0 * theme::BLOCK, area.width, area.height);
        self.painter.rect(shadow, self.theme.shadow);
        self.painter.rect(area, self.theme.sign);
    }

    /// A board of wood that can be pressed. `glow` and `press` go from 0 to 1. Returns its front,
    /// which moves when it is pressed.
    fn board(&mut self, area: Rect, glow: f32, press: f32, seed: u32) -> Rect {
        let side = Fill {
            seed,
            ..self.theme.raised_side
        };
        self.painter.rect(area, side);
        let face = Rect {
            y: area.y + theme::THICK * press,
            height: area.height - theme::THICK,
            ..area
        };
        let fill = Fill {
            color: mix(self.theme.raised.color, self.theme.raised_hover, glow),
            seed,
            ..self.theme.raised
        };
        self.painter.rect(face, fill);
        face
    }

    /// Light around something that is on. `strength` goes from 0 to 1.
    fn glow(&mut self, around: Rect, strength: f32) {
        const REACH: f32 = 9.0;
        if strength <= 0.01 {
            return;
        }
        let fill = Fill {
            color: self.theme.accent,
            radius: REACH,
            pattern: Pattern::Glow,
            ..Fill::default()
        };
        self.painter
            .rect(around.inset(-REACH), fill.faded(0.45 * strength));
    }

    /// A key of the keyboard with its name on it, with its left end at `x` and its middle at `y`.
    /// Returns how wide it is.
    pub fn key(&mut self, name: &str, [x, y]: Vec2, opacity: f32) -> f32 {
        let width = self.key_width(name);
        let area = Rect::new(x, y - 10.5, width, 21.0);
        self.painter
            .rect(area, self.theme.raised_side.faded(opacity));
        let face = Rect {
            height: area.height - theme::THICK,
            ..area
        };
        self.painter.rect(face, self.theme.raised.faded(opacity));
        let at = [x + width * 0.5, face.y + face.height * 0.5];
        let color = [theme::TEXT[0], theme::TEXT[1], theme::TEXT[2], opacity];
        self.painter
            .text(name, at, Style::Body, Align::Center, color);
        width
    }

    pub fn key_width(&self, name: &str) -> f32 {
        (self.painter.measure(name, Style::Body) + 13.5).max(21.0)
    }

    /// A word made of large blocks, with turf and plants on it. Its upper left corner is at `at`,
    /// and `pixel` is the size of the blocks.
    pub fn blocks_of_text(&mut self, text: &str, at: Vec2, pixel: f32, color: Color) {
        let pixels = self.painter.pixels_of(text);
        let place = |[x, y]: [usize; 2]| {
            let corner = [at[0] + x as f32 * pixel, at[1] + y as f32 * pixel];
            Rect::new(corner[0], corner[1], pixel, pixel)
        };
        let seed = text.len() as u32;
        let around = 2.0 * theme::BLOCK;
        let thick = pixel * 0.75;
        // Each layer lies over all of the last one: the outline, the side, and the front.
        for (spot, _) in &pixels {
            let mut outline = place(*spot).inset(-around);
            outline.height += thick;
            self.fill(outline, self.theme.sunk.border);
        }
        for (spot, _) in &pixels {
            let mut side = place(*spot);
            side.y += thick;
            let dark = mix(color, [0.0, 0.0, 0.0, 1.0], 0.55);
            self.fill(side, dark);
        }
        for ([x, y], is_top) in &pixels {
            let front = Fill {
                color,
                pattern: Pattern::Voxels,
                grain: 0.22,
                seed: seed + (x * 16 + y) as u32,
                ..Fill::default()
            };
            let spot = place([*x, *y]);
            self.painter.rect(spot, front);
            if *is_top {
                let edge = Rect {
                    height: theme::BLOCK,
                    ..spot
                };
                self.fill(edge, [1.0, 1.0, 1.0, 0.35]);
            }
        }
    }

    /// The width of [`Ui::blocks_of_text`].
    pub fn width_of_blocks(&self, text: &str, pixel: f32) -> f32 {
        let pixels = self.painter.pixels_of(text);
        let columns = pixels.iter().map(|([x, _], _)| x + 1).max();
        columns.unwrap_or(0) as f32 * pixel
    }

    /// Boards on a post, for a menu with only a few entries. The post starts at the upper edge of
    /// the area and reaches down to `ground`. Takes the place of a panel. Returns the number of the
    /// board that was clicked.
    pub fn signpost(&mut self, area: Rect, ground: f32, entries: &[Entry]) -> Option<usize> {
        const POST: f32 = 18.0;
        const TIP: f32 = 18.0;
        // They move closer together where there is little room.
        let room = (ground - area.y - 24.0) / entries.len().max(1) as f32;
        let step = room.clamp(30.0, 57.0);
        let high = step * 0.84;
        self.view = area;
        self.scrolls.clear();
        self.row = area;
        let middle = area.x + area.width * 0.5;
        let post = Rect::new(middle - POST * 0.5, area.y, POST, ground - area.y);
        let wood = Fill {
            pattern: Pattern::UprightWood,
            color: mix(self.theme.raised_side.color, self.theme.raised.color, 0.3),
            ..self.theme.raised
        };
        self.painter.rect(post, wood);
        self.space(15.0);
        let mut chosen = None;
        for (i, entry) in entries.iter().enumerate() {
            let id = self.count;
            let response = self.respond(step, [0.0; 4], [0.0; 4]);
            let press = self.approach(id, 1, f32::from(response.held));
            let way = if entry.is_back { -1.0 } else { 1.0 };
            // Nobody nails them on perfectly straight, and the one under the mouse comes forward.
            let aside = [0.0, 4.5, -3.0, 0.0][i % 4] + way * (7.5 * response.glow);
            let board = Rect::new(area.x + aside, response.row.y, area.width, high);
            let shape = Fill {
                tip: way * TIP,
                seed: i as u32,
                ..self.theme.raised_side
            };
            let shadow = Fill {
                tip: shape.tip,
                ..self.theme.shadow
            };
            let below = Rect {
                y: board.y + 2.0 * theme::THICK,
                ..board
            };
            self.painter.rect(below, shadow);
            self.painter.rect(board, shape);
            let face = Rect {
                y: board.y + theme::THICK * press,
                height: high - theme::THICK,
                ..board
            };
            let color = mix(
                self.theme.raised.color,
                self.theme.raised_hover,
                response.glow,
            );
            let front = Fill {
                color,
                bevel: self.theme.raised.bevel,
                ..shape
            };
            self.painter.rect(face, front);
            let center = face.y + face.height * 0.5;
            // Nails, where the post is.
            for x in [middle - 6.0, middle + 3.0] {
                for y in [face.y + 6.0, face.y + face.height - 9.0] {
                    let nail = Rect::new(x, y, 2.0 * theme::BLOCK, 2.0 * theme::BLOCK);
                    self.fill(nail, [0.0, 0.0, 0.0, 0.28]);
                }
            }
            let side = picture_side(Style::Title);
            let left = face.x + if entry.is_back { TIP + 6.0 } else { 16.5 };
            let picture = Rect::new(left, center - side * 0.5, side, side);
            self.painter.picture(entry.picture, picture, 1.0);
            let at = [left + side + 12.0, center];
            self.painter
                .text(entry.label, at, Style::Title, Align::Left, theme::TEXT);
            if response.clicked || response.activated {
                self.feedback = Some(Feedback::Pressed);
                chosen = Some(i);
            }
        }
        chosen
    }

    fn fill(&mut self, rect: Rect, color: Color) {
        let fill = Fill {
            color,
            ..Fill::default()
        };
        self.painter.rect(rect, fill);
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
        let side = picture_side(style);
        let aside = picture.map_or(0.0, |_| side + PICTURE_GAP);
        let room = area.width - 2.0 * theme::GAP - aside;
        let text = self.painter.shorten(label.name(), style, room);
        let width = aside + self.painter.measure(&text, style);
        let left = area.x + (area.width - width) * 0.5;
        let middle = area.y + area.height * 0.5;
        if let Some(picture) = picture {
            let place = Rect::new(left, middle - side * 0.5, side, side);
            self.painter.picture(picture, place, 1.0);
        }
        let at = [left + aside, middle];
        self.painter.text(&text, at, style, Align::Left, color);
    }

    /// The larger style if all of these fit into a width with it, together with their pictures.
    fn style_for(&self, labels: &[impl Label], width: f32) -> Style {
        let fits = |label: &_| {
            let aside =
                Label::picture(label).map_or(0.0, |_| picture_side(Style::Body) + PICTURE_GAP);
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
                border: self.theme.accent,
                border_width: 2.0 * theme::BLOCK,
                ..self.theme.sunk
            }
        } else {
            self.theme.sunk
        };
        self.painter.rect(area, fill);
        area.inset(4.0 * theme::BLOCK)
    }

    /// Leaves some room.
    pub fn space(&mut self, height: f32) {
        self.reserve(height);
    }

    /// Takes up a row of the given height and returns where it is, for drawing something of one's
    /// own with [`Ui::painter`]. It cannot be clicked.
    pub fn reserve(&mut self, height: f32) -> Rect {
        let row = Rect { height, ..self.row };
        self.row.y += height;
        row
    }

    /// Two pieces of text at the ends of a row.
    pub fn line(&mut self, left: &str, right: &str) {
        let row = self.reserve(24.0);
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

    /// What a key does, with the key at the right end of the row.
    pub fn key_line(&mut self, action: &str, key: &str) {
        let row = self.reserve(27.0);
        let y = row.y + row.height * 0.5;
        let at = [row.x, y];
        self.painter
            .text(action, at, Style::Body, Align::Left, theme::TEXT);
        let width = self.key_width(key);
        self.key(key, [row.x + row.width - width, y], 1.0);
    }

    /// A title for the controls below it.
    pub fn heading(&mut self, text: &str) {
        let row = self.reserve(38.0);
        let middle = row.y + 24.0;
        let accent = self.theme.accent;
        self.painter
            .text(text, [row.x, middle], Style::Body, Align::Left, accent);
        // Voxels up to the other side, fewer and fewer.
        let start = row.x + self.painter.measure(text, Style::Body) + 9.0;
        let count = ((row.x + row.width - start) / theme::VOXEL).max(0.0) as u32;
        for i in 0..count {
            let far = i as f32 / count as f32;
            if random(i, text.len() as u32) < far * 1.1 {
                continue;
            }
            let x = start + i as f32 * theme::VOXEL;
            let voxel = Rect::new(x, middle - theme::BLOCK, theme::VOXEL, 2.0 * theme::BLOCK);
            let [r, g, b, _] = self.theme.turf.color;
            self.fill(voxel, [r, g, b, 0.55 * (1.0 - far)]);
        }
    }

    /// Handles the mouse and keyboard for a control that fills a row, and highlights it.
    fn control(&mut self) -> Response {
        self.control_of_height(theme::ROW)
    }

    fn control_of_height(&mut self, height: f32) -> Response {
        self.respond(height, theme::HOVER, theme::FOCUS)
    }

    /// For what is made of blocks from one side to the other. The mouse lights those up, so that
    /// only the keyboard has to highlight all of it.
    fn blocks_of_height(&mut self, height: f32) -> Response {
        self.respond(height, [0.0; 4], theme::FOCUS)
    }

    /// `hover` is the color behind it while the mouse is over it, and `focus` after the keyboard
    /// has selected it.
    fn respond(&mut self, height: f32, hover: Color, focus: Color) -> Response {
        let id = self.count;
        self.count += 1;
        if self.motion.len() <= id {
            // Starts where it belongs: a negative value is replaced below or by the control.
            self.motion.resize(id + 1, [0.0, -1.0]);
        }
        let row = self.reserve(height);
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
            if let Some(scroll) = self.scrolls.get_mut(self.panel.saturating_sub(1)) {
                scroll.goal = scroll.now + below.max(0.0) - above.max(0.0);
            }
        }
        let held = self.active == Some(id);
        let lit = hovered || held || focused;
        let glow = self.approach(id, 0, f32::from(lit));
        let light = if focused { focus } else { hover };
        let around = Fill {
            color: light,
            radius: self.theme.raised.radius,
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

        let center = |value: f32| track.x + track.width * slider.share(value);
        if response.clicked {
            // Grabbing the handle off its middle must not move it.
            let gap = self.input.cursor[0] - center(*value);
            self.grab = if gap.abs() < HANDLE.0 { gap } else { 0.0 };
        }
        let mut wanted = None;
        if response.reset {
            wanted = Some(slider.default);
        } else if response.change != 0 {
            wanted = Some(*value + response.change as f32 * slider.step_at(*value));
        } else if response.held && (response.clicked || self.input.cursor != self.last.cursor) {
            let share = (self.input.cursor[0] - self.grab - track.x) / track.width;
            // Clicking on the label only selects the control.
            if share > -0.06 || !response.clicked {
                wanted = Some(slider.value(share));
            }
        }
        if let Some(wanted) = wanted {
            let step = slider.step_at(wanted);
            let steps = ((wanted - min) / step).round();
            let before = std::mem::replace(value, (min + steps * step).clamp(min, max));
            if *value != before {
                self.feedback = Some(Feedback::Moved);
            }
        }

        self.label(row, slider.label, track.x - row.x - 2.0 * theme::GAP);
        let share = slider.share(*value);
        self.painter.rect(track, self.theme.sunk);
        let inside = track.inset(theme::BLOCK);
        let filled = Rect {
            width: inside.width * share,
            ..inside
        };
        let light = Fill {
            radius: 0.0,
            border_width: 0.0,
            grain: 0.14,
            ..self.theme.chosen
        };
        self.painter.rect(filled, light);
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
            color: mix(self.theme.handle.color, [1.0; 4], glow),
            ..self.theme.handle
        };
        self.painter.rect(area, fill);
    }

    /// Bars side by side from 0 up to `most`, which are drawn with the mouse, all in one go. For
    /// something that changes over time.
    pub fn bars(&mut self, label: &str, values: &mut [f32], most: f32, default: f32) {
        const HEIGHT: f32 = 66.0;
        const STEPS: f32 = 20.0;
        let response = self.control_of_height(HEIGHT);
        let row = response.row;
        self.label(row, label, row.width * 0.42 - 2.0 * theme::GAP);
        let left = row.x + row.width * 0.42;
        let hole = Rect::new(
            left,
            row.y + 4.0,
            row.x + row.width - left,
            row.height - 8.0,
        );
        let inside = hole.inset(2.0 * theme::BLOCK);
        let wide = inside.width / values.len() as f32;
        let mut wanted = None;
        if response.reset {
            values.fill(default);
            self.feedback = Some(Feedback::Moved);
        } else if response.held && (response.clicked || self.input.cursor != self.last.cursor) {
            let [x, y] = self.input.cursor;
            if x >= hole.x || !response.clicked {
                // The mouse may be faster than the frames, so everything on its way counts.
                let bar = |x: f32| {
                    let bar = ((x - inside.x) / wide).max(0.0) as usize;
                    bar.min(values.len() - 1)
                };
                let from = if response.clicked {
                    x
                } else {
                    self.last.cursor[0]
                };
                let (a, b) = (bar(from), bar(x));
                let share = ((inside.y + inside.height - y) / inside.height).clamp(0.0, 1.0);
                wanted = Some((a.min(b)..=a.max(b), (share * STEPS).round() / STEPS * most));
            }
        }
        if let Some((bars, value)) = wanted {
            for bar in &mut values[bars] {
                if *bar != value {
                    *bar = value;
                    self.feedback = Some(Feedback::Moved);
                }
            }
        }
        self.painter.rect(hole, self.theme.sunk);
        for (i, value) in values.iter().enumerate() {
            let height = inside.height * (value / most).clamp(0.0, 1.0);
            let bar = Rect::new(
                inside.x + wide * i as f32,
                inside.y + inside.height - height,
                wide - theme::BLOCK,
                height,
            );
            let light = Fill {
                radius: 0.0,
                border_width: 0.0,
                grain: 0.14,
                ..self.theme.chosen
            };
            self.painter.rect(bar, light);
        }
    }

    /// Colors to choose from, `across` of them in each row. Returns the one that was clicked.
    pub fn swatches(
        &mut self,
        colors: &[Color],
        across: usize,
        chosen: Option<usize>,
    ) -> Option<usize> {
        const GAP: f32 = 0.5 * theme::GAP;
        if colors.is_empty() {
            return None;
        }
        let line = Self::flush(self.row);
        let width = (line.width + GAP) / across as f32;
        let height = width.min(30.0);
        let rows = colors.len().div_ceil(across);
        let response = self.blocks_of_height(height * rows as f32 + theme::GAP);
        let mut clicked = None;
        for (i, color) in colors.iter().enumerate() {
            let place = Rect::new(
                line.x + width * (i % across) as f32,
                response.row.y + height * (i / across) as f32 + theme::GAP * 0.5,
                width - GAP,
                height - GAP,
            );
            let hovered = place.contains(self.input.cursor) && response.glow > 0.0;
            if response.clicked && hovered {
                clicked = Some(i);
                self.feedback = Some(Feedback::Pressed);
            }
            let is_chosen = chosen == Some(i);
            let fill = Fill {
                color: *color,
                border: if is_chosen || hovered {
                    theme::TEXT
                } else {
                    self.theme.sunk.border
                },
                border_width: if is_chosen { 2.0 } else { 1.0 } * theme::BLOCK,
                ..self.theme.chosen
            };
            self.painter.rect(place, fill);
        }
        clicked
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
            let side = picture_side(Style::Body);
            let top = row.y + (row.height - side) * 0.5;
            let place = Rect::new(row.x, top, side, side);
            self.painter.picture(picture, place, 1.0);
            let aside = side + 1.5 * theme::GAP;
            (text.x, text.width) = (text.x + aside, text.width - aside);
        }
        self.label(text, label.name(), text.width);
        let track = Rect::new(
            row.x + row.width + theme::BLOCK - width,
            row.y + (row.height - height) * 0.5,
            width,
            height,
        );
        // A lamp that is pushed out of its hole.
        self.painter.rect(track, self.theme.sunk);
        let lamp = Rect {
            x: track.x + (width - height) * slide,
            width: height,
            ..track
        };
        self.glow(lamp, slide);
        let off = mix(self.theme.panel.under, [1.0, 1.0, 1.0, 1.0], 0.22);
        let color = mix(off, self.theme.accent, slide);
        let fill = Fill {
            color: mix(color, [1.0; 4], 0.25 * response.glow),
            ..self.theme.chosen
        };
        self.painter.rect(lamp, fill);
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
        self.choose(&response, track, options.len(), chosen, default);
        let slide = self.approach(id, 1, *chosen as f32);
        self.segments(track, options, *chosen, slide);
    }

    /// Changes which of `count` options side by side in `track` is chosen.
    fn choose(
        &mut self,
        response: &Response,
        track: Rect,
        count: usize,
        chosen: &mut usize,
        default: usize,
    ) {
        let before = *chosen;
        if response.clicked && track.contains(self.input.cursor) {
            let share = (self.input.cursor[0] - track.x) / track.width;
            *chosen = (share * count as f32) as usize;
        }
        *chosen = chosen.saturating_add_signed(response.change.signum() as isize);
        if response.reset {
            *chosen = default;
        }
        *chosen = (*chosen).min(count - 1);
        self.note_choice(before, *chosen);
    }

    /// Options side by side in a groove, with a block on the chosen one. `slide` is where that is
    /// right now.
    fn segments(&mut self, track: Rect, names: &[impl Label], chosen: usize, slide: f32) {
        self.painter.rect(track, self.theme.sunk);
        let width = track.width / names.len() as f32;
        let part = |i: f32| Rect::new(track.x + width * i, track.y, width, track.height);
        self.mark(part(slide), 1.0);
        let style = self.style_for(names, width - 2.0 * theme::GAP);
        for (i, name) in names.iter().enumerate() {
            let part = part(i as f32);
            let hovered = self.view.contains(self.input.cursor)
                && part.contains(self.input.cursor)
                && self.active.is_none();
            let color = if i == chosen || hovered {
                theme::TEXT
            } else {
                theme::TEXT_DIM
            };
            self.caption(part, name, style, color);
        }
    }

    /// The board on what is chosen, with light at its lower edge.
    pub fn mark(&mut self, area: Rect, opacity: f32) {
        self.painter.rect(area, self.theme.raised.faded(opacity));
        let light = Rect::new(
            area.x + theme::BLOCK,
            area.y + area.height - 3.0 * theme::BLOCK,
            area.width - 2.0 * theme::BLOCK,
            2.0 * theme::BLOCK,
        );
        let [r, g, b, a] = self.theme.accent;
        self.fill(light, [r, g, b, a * opacity]);
    }

    fn note_choice(&mut self, before: usize, after: usize) {
        if before != after {
            self.feedback = Some(Feedback::Pressed);
        }
    }

    /// Like [`Ui::choice`] over the whole width, without a label.
    pub fn options(&mut self, options: &[&str], chosen: &mut usize) {
        let (track, slide) = self.choose_tab(theme::ROW + 4.0, options.len(), chosen);
        self.segments(track, options, *chosen, slide);
    }

    /// Chooses between pages of controls.
    pub fn tabs(&mut self, names: &[impl Label], chosen: &mut usize) {
        let (track, slide) = self.choose_tab(40.0, names.len(), chosen);
        self.segments(track, names, *chosen, slide);
    }

    /// The same with a picture for each page, for more pages than there is room for names. The name
    /// shows up when the mouse is over one.
    pub fn picture_tabs(&mut self, pages: &[(&str, Picture)], chosen: &mut usize) {
        let id = self.count;
        let (track, slide) = self.choose_tab(46.0, pages.len(), chosen);
        self.picture_segments(id, track, pages, *chosen, slide);
    }

    /// Like [`Ui::choice`], with a picture for each option. The name of the chosen one is next to
    /// the label.
    pub fn picture_choice(
        &mut self,
        label: &str,
        options: &[(&str, Picture)],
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
        self.choose(&response, track, options.len(), chosen, default);
        self.label(first, label, row.width * 0.6);
        let end = [row.x + row.width, first.y + first.height * 0.5];
        let dim = theme::TEXT_DIM;
        self.painter
            .text(options[*chosen].0, end, Style::Body, Align::Right, dim);
        let slide = self.approach(id, 1, *chosen as f32);
        self.picture_segments(id, track, options, *chosen, slide);
    }

    /// Pictures side by side in a groove, with a frame around the chosen one. They belong to the
    /// control with the number `id`.
    fn picture_segments(
        &mut self,
        id: usize,
        track: Rect,
        options: &[(&str, Picture)],
        chosen: usize,
        slide: f32,
    ) {
        self.painter.rect(track, self.theme.sunk);
        let width = track.width / options.len() as f32;
        let part = |i: f32| Rect::new(track.x + width * i, track.y, width, track.height);
        self.mark(part(slide), 1.0);
        // Not while something else is being dragged.
        let is_free = self.active.is_none_or(|active| active == id);
        for (i, (name, picture)) in options.iter().enumerate() {
            let part = part(i as f32);
            let hovered = is_free
                && self.view.contains(self.input.cursor)
                && part.contains(self.input.cursor);
            if hovered {
                let below = [part.x + width * 0.5, part.y + part.height + theme::GAP];
                self.tip = Some(((*name).into(), below));
            }
            let place = Rect::new(
                part.x + (width - LARGE_PICTURE) * 0.5,
                part.y + (part.height - LARGE_PICTURE) * 0.5,
                LARGE_PICTURE,
                LARGE_PICTURE,
            );
            let opacity = if hovered || i == chosen { 1.0 } else { 0.65 };
            self.painter.picture(*picture, place, opacity);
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
        let id = self.count;
        let response = self.blocks_of_height(46.0);
        let row = response.row;
        let press = self.approach(id, 1, f32::from(response.held));
        let area = Rect::new(row.x, row.y + 4.0, row.width, row.height - 8.0);
        let face = self.board(Self::flush(area), response.glow, press, id as u32);
        self.caption(face, &label, Style::Body, theme::TEXT);
        let pressed = response.clicked || response.activated;
        if pressed {
            self.feedback = Some(Feedback::Pressed);
        }
        pressed
    }

    /// An entry of a list, with room for a picture at its left end. Returns where that goes, and
    /// whether the entry was clicked.
    pub fn item(&mut self, label: &str, detail: &str, is_marked: bool) -> (Rect, bool) {
        let response = self.control_of_height(theme::ITEM);
        let row = response.row;
        let middle = row.y + row.height * 0.5;
        let color = if is_marked {
            self.theme.accent
        } else {
            theme::TEXT
        };
        let end = [row.x + row.width, middle];
        let dim = theme::TEXT_DIM;
        self.painter
            .text(detail, end, Style::Small, Align::Right, dim);
        let side = picture_side(Style::Body);
        let left = row.x + side + 1.5 * theme::GAP;
        let room = end[0] - self.painter.measure(detail, Style::Small) - theme::GAP - left;
        let label = self.painter.shorten(label, Style::Body, room);
        self.painter
            .text(&label, [left, middle], Style::Body, Align::Left, color);
        let pressed = response.clicked || response.activated;
        if pressed {
            self.feedback = Some(Feedback::Pressed);
        }
        let picture = Rect::new(row.x, middle - side * 0.5, side, side);
        (picture, pressed)
    }

    /// One of several pictures, `across` of them in each row.
    pub fn pictures(&mut self, pictures: &[Picture], across: usize, chosen: &mut usize) {
        const GAP: f32 = theme::GAP;
        let line = Self::flush(self.row);
        let width = (line.width + GAP) / across as f32;
        let rows = pictures.len().div_ceil(across);
        let response = self.blocks_of_height(width * rows as f32);
        let before = *chosen;
        for (i, picture) in pictures.iter().enumerate() {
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
            if i == *chosen {
                self.glow(place, 0.8);
            }
            let inside = self.slot(place, i == *chosen);
            if hovered {
                self.fill(inside.inset(-2.0 * theme::BLOCK), theme::FOCUS);
            }
            let away = (place.width - LARGE_PICTURE) * 0.5;
            self.painter.picture(*picture, place.inset(away), 1.0);
        }
        if response.change != 0 {
            let next = *chosen as isize + response.change.signum() as isize;
            *chosen = next.rem_euclid(pictures.len().max(1) as isize) as usize;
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
                self.theme.accent
            } else {
                self.theme.sunk.border
            },
            ..self.theme.sunk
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
            self.fill(caret, self.theme.accent);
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
        let id = self.count as u32;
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
            let button = Rect::new(x, row.y + 2.0, width, row.height - 4.0);
            let hovered = button.contains(self.input.cursor) && response.glow > 0.0;
            if response.clicked && hovered {
                clicked = Some(i);
            }
            let press = f32::from(hovered && response.held);
            let glow = f32::from(hovered) * response.glow;
            let face = self.board(button, glow, press, id * 8 + i as u32);
            self.caption(face, label, style, theme::TEXT);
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
