//! What all components share: what the user does, what is remembered from frame to frame, and which
//! control the mouse or the keyboard is at.

use crate::layout::Layout;
use crate::painter::{Color, Fill, Painter, Rect, Vec2};
use crate::theme::{self, Look, PX, Surface};
use brick_core::png::Image;
use brick_gpu::{Commands, Device, Texture};
use std::collections::HashMap;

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
    /// Moved a slider or a curve, and let go of it. Not for every step on the way, as that would
    /// rattle.
    Moved,
}

/// Tells components apart. Made from the name of a component and from what it is in.
pub(crate) type Id = u64;

/// What is remembered about a component.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Memory {
    /// When it was last shown.
    frame: u64,
    /// Values that move smoothly: how much it is lit, and what else moves in it.
    motion: [Option<f32>; 2],
    /// For containers, see `layout.rs`: how large everything in them was, the free room that a
    /// spring took, and what came below a part that takes all the room there is.
    pub size: Option<Vec2>,
    pub spring: f32,
    pub below: Option<f32>,
    /// How far it is scrolled, and where that is headed.
    pub scrolled: f32,
    pub goal: f32,
}

/// A list that lies over everything else until something is chosen.
#[derive(Clone, Copy)]
pub(crate) struct Popup {
    pub owner: Id,
    pub area: Rect,
    /// The entry that the keyboard is at.
    pub marked: usize,
}

/// What happened to a control.
pub(crate) struct Response {
    pub id: Id,
    pub is_hovered: bool,
    /// Whether the mouse went down on it in this frame.
    pub is_clicked: bool,
    /// Whether the mouse was let go over it, after it went down on it.
    pub is_released: bool,
    /// Whether the mouse went down on it and has not been released yet.
    pub is_held: bool,
    pub is_focused: bool,
    pub wants_reset: bool,
    /// Steps to change the value by.
    pub change: i32,
    /// Whether it was chosen with the keyboard.
    pub is_activated: bool,
    /// 0 to 1, for lighting it up smoothly.
    pub glow: f32,
}

pub struct Ui {
    pub painter: Painter,
    /// The colors of menus: [`theme::NIGHT`] or [`theme::DAY`].
    pub look: Look,
    /// Pixels per point of the screen that the window is on.
    pub density: f32,
    pub(crate) input: Input,
    pub(crate) last: Input,
    /// Of the window, in points.
    size: Vec2,
    pub(crate) seconds: f32,
    /// Seconds since the start, for what moves all the time.
    pub(crate) clock: f32,
    frame: u64,
    memory: HashMap<Id, Memory>,
    /// Whether the mouse or the keyboard was at a control since [`Ui::take_pointed`].
    pointed: bool,
    /// What can be reached with the keyboard, from top to bottom.
    order: Vec<Id>,
    /// The control that the mouse went down on.
    pub(crate) active: Option<Id>,
    /// The control that the keyboard changes, once it has been used.
    focus: Option<Id>,
    /// From the middle of a slider's handle to where the mouse grabbed it.
    pub(crate) grab: f32,
    pub(crate) popup: Option<Popup>,
    /// The containers that the next component is in, from the outermost to the innermost.
    pub(crate) layouts: Vec<Layout>,
    pub(crate) surfaces: Vec<Surface>,
    /// The scrolled parts that the next component is in, and what can be seen and clicked of them.
    pub(crate) scrolls: Vec<(Id, Rect)>,
    /// Where the container is that ended last.
    pub(crate) last_area: Rect,
    /// Whether something was shown whose size is not known yet. See `layout.rs`.
    pub(crate) is_unknown: bool,
    feedback: Option<Feedback>,
    /// Whether the mouse has moved a value since it was pressed.
    has_moved: bool,
    /// How many seconds ago a value was last moved without the mouse.
    since_move: f32,
    /// The name of what the mouse is over, and the middle of its lower edge.
    pub(crate) tip: Option<(String, Vec2)>,
}

/// Whoever holds an arrow key goes on moving a value. After so many seconds without a step, it is
/// a new movement.
const PAUSE: f32 = 0.5;
/// How quickly things light up and slide, per second.
const SPEED: f32 = 20.0;
/// Forgets what is no longer shown when there is more than this.
const MOST_MEMORIES: usize = 4000;

fn hash(parent: Id, name: &[u8]) -> Id {
    let mut hash = parent ^ 0xCBF2_9CE4_8422_2325;
    for byte in name {
        hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01B3);
    }
    hash ^ hash >> 29
}

impl Ui {
    /// `pictures` are what a [`Picture`](crate::Picture) can stand for, in this order.
    pub fn new(device: &Device, pictures: &[Image]) -> Result<Self, String> {
        Ok(Self {
            painter: Painter::new(device, pictures)?,
            look: theme::NIGHT,
            density: 1.0,
            input: Input::default(),
            last: Input::default(),
            size: [0.0; 2],
            seconds: 0.0,
            clock: 0.0,
            // Nothing was shown in the frame before.
            frame: 1,
            memory: HashMap::new(),
            pointed: false,
            order: Vec::new(),
            active: None,
            focus: None,
            grab: 0.0,
            popup: None,
            layouts: Vec::new(),
            surfaces: Vec::new(),
            scrolls: Vec::new(),
            last_area: Rect::default(),
            is_unknown: false,
            feedback: None,
            has_moved: false,
            since_move: PAUSE,
            tip: None,
        })
    }

    /// The closest number of pixels per point with which a pixel of the interface covers whole
    /// ones of the screen. With any other, letters would be blurred.
    pub fn sharp_scale(pixels_per_point: f32) -> f32 {
        (pixels_per_point * PX).round().max(1.0) / PX
    }

    /// Starts a new frame in a window of the given size in points. `scale` is the number of pixels
    /// per point, `seconds` the time passed.
    pub fn begin(&mut self, input: Input, size: Vec2, scale: f32, seconds: f32) {
        self.painter.begin(scale);
        self.last = std::mem::replace(&mut self.input, input);
        self.size = size;
        self.seconds = seconds;
        self.clock += seconds;
        self.tip = None;
        self.pointed = false;
        self.is_unknown = false;
        self.since_move += seconds;
        if !self.input.pressed && std::mem::take(&mut self.has_moved) {
            self.answer(Feedback::Moved);
        }
        if !self.input.pressed && !self.last.pressed {
            // Also if what it was is gone.
            self.active = None;
        }
        self.surfaces.clear();
        self.scrolls.clear();
        self.layouts.clear();
        self.layouts.push(Layout::window(size));
        let shown = self.frame;
        self.frame += 1;
        if self.memory.len() > MOST_MEMORIES {
            self.memory.retain(|_, memory| memory.frame == shown);
        }
        let was_shown = |id: Id| self.memory.get(&id).is_some_and(|m| m.frame == shown);
        self.popup = self.popup.filter(|popup| was_shown(popup.owner));
        if self.popup.is_none() && input.move_focus != 0 && !self.order.is_empty() {
            let count = self.order.len() as isize;
            let place = self
                .focus
                .and_then(|focus| self.order.iter().position(|id| *id == focus));
            // At first, from outside: the first one from above, or the last one from below.
            let outside = if input.move_focus > 0 { 0 } else { -1 };
            let next = place.map_or(outside, |i| i as isize + input.move_focus as isize);
            self.focus = Some(self.order[next.rem_euclid(count) as usize]);
        }
        self.order.clear();
    }

    /// Of the window, in points.
    pub fn size(&self) -> Vec2 {
        self.size
    }

    /// Where the [`View`](crate::View), [`Card`](crate::Card) or [`Group`](crate::Group) is that
    /// was shown last.
    pub fn last_area(&self) -> Rect {
        self.last_area
    }

    /// Forgets which control was selected. For when other controls take their place.
    pub fn forget_focus(&mut self) {
        self.focus = None;
        self.active = None;
        self.popup = None;
    }

    /// Closes the list that is open, if there is one. Returns whether there was.
    pub fn close_popup(&mut self) -> bool {
        self.popup.take().is_some()
    }

    /// Whether the main mouse button is held.
    pub fn is_pressed(&self) -> bool {
        self.input.pressed
    }

    /// What the user did since the last call.
    pub fn take_feedback(&mut self) -> Option<Feedback> {
        self.feedback.take()
    }

    /// Whether the mouse or the keyboard was at one of the controls that were shown since the
    /// last call. For saying what it does.
    pub fn take_pointed(&mut self) -> bool {
        std::mem::take(&mut self.pointed)
    }

    pub(crate) fn answer(&mut self, feedback: Feedback) {
        self.feedback = Some(feedback);
    }

    /// Answers if something was pressed or chosen, and returns whether it was.
    pub(crate) fn pressed(&mut self, is_pressed: bool) -> bool {
        if is_pressed {
            self.answer(Feedback::Pressed);
        }
        is_pressed
    }

    /// Answers that a value was moved by a step, but only once for a whole movement: when the
    /// mouse lets go, or at the first step without it.
    pub(crate) fn answer_move(&mut self) {
        if self.input.pressed {
            self.has_moved = true;
            return;
        }
        if self.since_move >= PAUSE {
            self.answer(Feedback::Moved);
        }
        self.since_move = 0.0;
    }

    /// Records drawing the interface over `target`.
    pub fn render(&mut self, commands: &mut Commands, target: &Texture) {
        if let Some((text, at)) = self.tip.take() {
            self.show_tip(&text, at);
        }
        self.painter.render(commands, target);
    }

    /// What the next component lies on, with the colors that go with it. The open world if nothing
    /// else.
    pub fn surface(&self) -> Surface {
        self.surfaces.last().copied().unwrap_or(theme::GLASS)
    }

    /// Shows everything in `contents` this opaque, from 0 to 1.
    pub fn faded<R>(&mut self, opacity: f32, contents: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.painter.set_opacity(1.0);
        self.painter.set_opacity(before * opacity);
        let result = contents(self);
        self.painter.set_opacity(before);
        result
    }

    /// A number for a component, which is the same in the next frame. `name` only has to differ
    /// from those of others in the same container. If it does not, their order tells them apart.
    pub(crate) fn id(&mut self, name: &str) -> Id {
        let parent = self.layouts.last().map_or(0, |layout| layout.id);
        let mut id = hash(parent, name.as_bytes());
        let is_taken = |id: &Id| self.memory.get(id).is_some_and(|m| m.frame == self.frame);
        while is_taken(&id) {
            id = hash(id, b"again");
        }
        let memory = self.memory.entry(id).or_default();
        if memory.frame + 1 != self.frame {
            // It comes back as it should look, and does not continue where it was.
            memory.motion = [None; 2];
        }
        memory.frame = self.frame;
        id
    }

    pub(crate) fn memory(&mut self, id: Id) -> &mut Memory {
        self.memory.entry(id).or_default()
    }

    /// Moves one of a component's values smoothly towards a goal and returns it. The first time, it
    /// is there at once.
    pub(crate) fn approach(&mut self, id: Id, which: usize, goal: f32) -> f32 {
        let share = 1.0 - (-self.seconds * SPEED).exp();
        let value = self.memory(id).motion[which].get_or_insert(goal);
        *value += (goal - *value) * share;
        if (goal - *value).abs() < 0.002 {
            *value = goal;
        }
        *value
    }

    /// Whether the mouse is over something that can be clicked.
    pub(crate) fn is_over(&self, area: Rect) -> bool {
        let cursor = self.input.cursor;
        let is_seen = |(_, view): &(Id, Rect)| view.contains(cursor);
        area.contains(cursor) && self.scrolls.iter().all(is_seen)
    }

    /// Handles the mouse and the keyboard for a control.
    pub(crate) fn interact(&mut self, id: Id, area: Rect) -> Response {
        self.order.push(id);
        let is_focused = self.focus == Some(id);
        if is_focused && self.input.move_focus != 0 {
            self.scroll_to(area);
        }
        let mut response = self.interact_with_mouse(id, area);
        let owns_popup = self.popup.is_some_and(|popup| popup.owner == id);
        if is_focused && (self.popup.is_none() || owns_popup) {
            response.is_focused = true;
            response.wants_reset |= self.input.reset;
            response.change = self.input.change;
            response.is_activated = self.input.activate;
        }
        self.pointed |= response.is_hovered || response.is_held || response.is_focused;
        response
    }

    /// The same for something that the keyboard passes over, because there are many of them.
    pub(crate) fn interact_with_mouse(&mut self, id: Id, area: Rect) -> Response {
        // A list that is open keeps the mouse to itself.
        let is_free = self.popup.is_none() && self.active.is_none_or(|active| active == id);
        let is_hovered = is_free && self.is_over(area);
        let is_clicked = is_hovered && self.input.pressed && !self.last.pressed;
        if is_clicked {
            self.active = Some(id);
            self.focus = None;
        }
        let is_mine = self.active == Some(id);
        let is_held = is_mine && self.input.pressed;
        if is_mine && !self.input.pressed {
            self.active = None;
        }
        let glow = self.approach(id, 0, f32::from(is_hovered || is_held));
        Response {
            id,
            is_hovered,
            is_clicked,
            is_released: is_mine && !self.input.pressed && is_hovered,
            is_held,
            is_focused: false,
            wants_reset: is_hovered && self.input.reset_pressed && !self.last.reset_pressed,
            change: 0,
            is_activated: false,
            glow,
        }
    }

    /// A line around what the keyboard is at.
    pub(crate) fn mark_focus(&mut self, response: &Response, around: Rect) {
        if response.is_focused {
            let ring = Fill {
                border: self.surface().accent,
                border_width: PX,
                ..Fill::default()
            };
            self.painter.rect(around.inset(-2.0 * PX), ring);
        }
    }

    pub(crate) fn fill(&mut self, area: Rect, color: Color) {
        if color[3] > 0.0 {
            self.painter.rect(area, Fill::plain(color));
        }
    }
}
