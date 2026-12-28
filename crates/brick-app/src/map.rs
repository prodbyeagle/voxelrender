//! The map that M opens: how it is moved and turned, the waypoints on it, and what is written
//! around it. `brick-map` draws the land.

use crate::input::{BACKSPACE, Input, key};
use crate::look::{shortest_turn, walk_direction};
use crate::waypoints::{self, KINDS, LONGEST_NAME, Waypoint, Waypoints};
use brick_core::{Vec3, error, files, math::smoothstep};
use brick_gen::{Terrain, WaterKind};
use brick_gpu::{Commands, Device, Texture};
use brick_map::{Block, Explored, Lens, Light, Map, Scene, View, WIDTHS};
use brick_render::Camera;
use brick_ui::theme::PX;
use brick_ui::{
    Align, Badge, Button, Card, Choice, Color, Field, Fill, Item, Rect, Scroll, Size, Swatch, Ui,
    View as Panel, theme,
};
use std::f32::consts::TAU;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Width of the land when the map is opened for the first time, in meters.
const FIRST_WIDTH: f64 = 700.0;
/// How steeply the eye looks down on a little land, and on a lot.
const PITCHES: (f32, f32) = (0.68, 1.02);
const STEEPEST: f32 = 1.50;
const FLATTEST: f32 = 0.38;
/// How quickly the view follows, per second.
const FOLLOW: f32 = 11.0;
/// What scrolling by one point changes, and pressing a key for a second.
const SCROLL: f64 = 0.0042;
/// macOS counts many notches for one quick turn of a wheel. No frame takes more points than this.
const MOST_SCROLL: f64 = 130.0;
const KEY_PAN: f64 = 0.75;
const KEY_TURN: f32 = 1.9;
/// Radians for each point that the mouse moves.
const DRAG_TURN: (f32, f32) = (0.0065, 0.0050);
/// The mouse may move this many points while it is pressed, and still clicks.
const CLICK_REACH: f64 = 5.0;
const DOUBLE_CLICK: f32 = 0.36;
/// Seconds until the background covers the world, and until the land has risen.
const COVER: f32 = 0.22;
const RISE: f32 = 1.25;
/// The same for closing the map. Short, as the player goes on right away.
const UNCOVER: f32 = 0.30;
const SINK: f32 = 0.42;
/// Seconds that fog takes to clear up over land that is newly explored.
const CLEAR: f32 = 1.4;
/// How far the player sees from the ground at sea level, in meters. Every meter higher adds one,
/// up to a limit, so that mountains are worth climbing.
const SIGHT: f64 = 44.0;
const FARTHEST_SIGHT: f64 = 140.0;
/// How far the player walks until the surroundings are looked at again, in meters.
const SIGHT_STEP: f64 = 4.0;
/// Seconds between saves of what is explored, while there is something new.
const SAVE_EVERY: f32 = 60.0;
/// The mark under the mouse is this many blocks wide, and stays on a grid of them.
const MARK_BLOCKS: f64 = 2.0;
/// Seconds for flying down to a place before the player is taken there.
const DIVE: f32 = 0.85;
/// Seconds that a new waypoint falls for.
const FALL: f32 = 0.45;

/// Sizes on the map as a share of the width of the land, so that they stay the same on screen.
const MARK_BLOCK: f64 = 0.0041;
const MARK_HEIGHT: f64 = 0.058;
/// How many blocks the marks of waypoints reach from their middle.
const MARK_REACH: i32 = 4;
const MARK_EDGE: [f32; 3] = [0.06, 0.06, 0.07];
const ARROW_PIXEL: f64 = 0.0062;
const TRAIL_GAP: f64 = 0.011;
const ROUTE_GAP: f64 = 0.021;
/// How far the player walks between two marks of the trail, in meters, and how many are kept.
const TRAIL_STEP: f64 = 3.0;
const TRAIL_MARKS: usize = 3000;

const PANEL_WIDTH: f32 = 196.0 * PX;
const MARGIN: f32 = theme::MARGIN;
/// From the middle of the compass to its edge.
const COMPASS: f32 = 21.0 * PX;
/// The switch between the two kinds of map.
const MODES: [&str; 2] = ["Survival", "Creative"];
const MODES_SIZE: (f32, f32) = (126.0 * PX, 20.0 * PX);

/// Which way the player looks, seen from above. The tip is at the top.
const ARROW: [&str; 7] = [
    "...#...", "...#...", "..###..", "..###..", ".#####.", ".##.##.", ".#...#.",
];
const ARROW_COLOR: [f32; 3] = [0.94, 0.92, 0.87];

/// What the player chose to do on the map.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Request {
    Close,
    /// Go to a place right now, in meters.
    Travel([f64; 2]),
    /// Show all land, or only what is explored.
    SetCreative(bool),
}

/// Everything about the game that the map shows.
pub struct Around {
    pub terrain: Arc<Terrain>,
    pub camera: Camera,
    /// Where the sun is.
    pub sun: Vec3,
    /// Whether the map shows all land, and not only what is explored.
    pub is_creative: bool,
}

impl Around {
    /// Where the player is, in meters.
    pub fn player(&self) -> [f64; 2] {
        let meters = f64::from(self.terrain.settings().scale.meters());
        [0, 2].map(|a| self.camera.position[a] * meters)
    }

    /// How far the player sees, in meters.
    fn sight(&self) -> f64 {
        let meters = f64::from(self.terrain.settings().scale.meters());
        (SIGHT + (self.camera.position[1] * meters).max(0.0)).min(FARTHEST_SIGHT)
    }
}

/// What the mouse is doing while a button is held.
#[derive(Clone, Copy)]
enum Hold {
    /// Pressed, but not moved yet. Where, for the mouse and in the image.
    Pressed {
        from: (f64, f64),
        at: [f32; 2],
    },
    /// Pulls a place of the land along.
    Pull {
        place: [f64; 2],
        height: f32,
    },
    Turn,
}

pub struct MapScreen {
    map: Map,
    /// The world that it shows. `None` until it is opened for the first time.
    world: Option<Arc<Terrain>>,
    view: View,
    goal: View,
    /// What the player added to the usual slope.
    tilt: f32,
    /// What the tilt was before flying down to a place, to be restored.
    kept_tilt: Option<f32>,
    is_open: bool,
    /// How much the background covers the world, how far the land has risen, and how far fog has
    /// cleared up over new land. All from 0 to 1.
    cover: f32,
    risen: f32,
    cleared: f32,
    /// Meters of land to show when it is opened again.
    kept_width: f64,
    seconds: f32,
    hold: Option<Hold>,
    was_pressed: bool,
    /// Where the last click was, and when.
    last_click: Option<((f64, f64), f32)>,
    /// The place under the mouse, and the middle of the mark there, which follows quickly.
    hover: Option<[f64; 2]>,
    mark: Option<[f64; 2]>,
    selected: Option<usize>,
    is_naming: bool,
    /// Whether a name was changed since waypoints were saved.
    is_unsaved: bool,
    /// The newest waypoint, and when it was made.
    fresh: Option<(usize, f32)>,
    /// Where the player is taken, and since when.
    dive: Option<([f64; 2], f32)>,
    trail: Vec<[f64; 2]>,
    /// Where the surroundings were last looked at, and how far.
    looked: Option<([f64; 2], f64)>,
    /// Where what is explored is kept, and for how long there has been something new. `None` keeps
    /// it only as long as the game runs.
    explored_path: Option<PathBuf>,
    unsaved_for: Option<f32>,
    /// Where parts of the interface are, which the mouse does not reach through.
    covered: Vec<Rect>,
    size: (f32, f32),
}

impl MapScreen {
    pub fn new(device: &Device) -> Result<Self, String> {
        let view = View {
            focus: [0.0; 2],
            height: 0.0,
            width: FIRST_WIDTH,
            yaw: 0.0,
            pitch: slope(FIRST_WIDTH),
        };
        Ok(Self {
            map: Map::new(device)?,
            world: None,
            view,
            goal: view,
            tilt: 0.0,
            kept_tilt: None,
            is_open: false,
            cover: 0.0,
            risen: 0.0,
            cleared: 0.0,
            kept_width: FIRST_WIDTH,
            seconds: 0.0,
            hold: None,
            was_pressed: false,
            last_click: None,
            hover: None,
            mark: None,
            selected: None,
            is_naming: false,
            is_unsaved: false,
            fresh: None,
            dive: None,
            trail: Vec::new(),
            looked: None,
            explored_path: None,
            unsaved_for: None,
            covered: Vec::new(),
            size: (1.0, 1.0),
        })
    }

    pub fn set_materials(&mut self, table: &[brick_world::Material]) {
        self.map.set_materials(table);
    }

    /// For another world: forgets the last one, and reads what is explored of this one. Keeps that
    /// in its folder from now on, unless there is none, or what is there cannot be read. Returns
    /// whether it was read.
    pub fn set_world(&mut self, folder: Option<&Path>) -> bool {
        self.save_explored();
        self.trail.clear();
        self.selected = None;
        self.fresh = None;
        self.looked = None;
        self.map.explored = Explored::default();
        self.unsaved_for = None;
        self.explored_path = None;
        let Some(path) = folder.map(|folder| folder.join("explored.map")) else {
            return true;
        };
        let explored = files::read(&path).and_then(|bytes| match bytes {
            Some(bytes) => {
                Explored::from_bytes(&bytes).map_err(|e| format!("{}: {e}", path.display()))
            }
            None => Ok(Explored::default()),
        });
        match explored {
            Ok(explored) => {
                self.map.explored = explored;
                self.explored_path = Some(path);
                true
            }
            Err(e) => {
                error!("what is explored was not read, and will not be saved: {e}");
                false
            }
        }
    }

    /// Writes down what is explored, if anything is new.
    pub fn save_explored(&mut self) {
        if self.unsaved_for.take().is_none() {
            return;
        }
        let Some(path) = &self.explored_path else {
            return;
        };
        if let Err(e) = files::write(path, self.map.explored.to_bytes()) {
            error!("what is explored was not saved: {e}");
            // Tries again later.
            self.unsaved_for = Some(0.0);
        }
    }

    /// Whether any of it can be seen.
    fn is_visible(&self) -> bool {
        self.is_open || self.cover > 0.0 || self.risen > 0.0
    }

    pub fn open(&mut self, around: &Around) {
        let is_new = |world: &Arc<Terrain>| !Arc::ptr_eq(world, &around.terrain);
        if self.world.as_ref().is_none_or(is_new) {
            self.world = Some(around.terrain.clone());
            self.map.set_terrain(around.terrain.clone());
        }
        self.map.set_fog(!around.is_creative);
        // Whoever changes their mind while it closes goes on where it is.
        let is_back = self.is_visible();
        self.is_open = true;
        self.hold = None;
        self.dive = None;
        self.is_naming = false;
        self.selected = None;
        self.goal.width = self.kept_width;
        self.tilt = self.kept_tilt.take().unwrap_or(self.tilt);
        // Comes from where the player is and looks, so that nobody has to search.
        self.goal.focus = around.player();
        self.goal.yaw = around.camera.yaw;
        if is_back {
            return;
        }
        (self.risen, self.cleared) = (0.0, 0.0);
        self.mark = None;
        self.view = View {
            width: self.goal.width * 0.55,
            pitch: slope(self.goal.width) - 0.18,
            ..self.goal
        };
    }

    /// The land sinks again, over the world, in which the player already moves on.
    pub fn close(&mut self) {
        if !self.is_open {
            return;
        }
        if self.dive.is_none() {
            self.kept_width = self.goal.width;
        }
        self.is_open = false;
        self.is_naming = false;
        self.hold = None;
        self.dive = None;
        self.mark = None;
        self.goal.width = (self.view.width * 0.72).max(WIDTHS.0);
        self.goal.focus = self.view.focus;
        self.save_explored();
    }

    /// Closes it without showing how, for when something else covers it.
    pub fn close_at_once(&mut self) {
        self.close();
        (self.cover, self.risen) = (0.0, 0.0);
    }

    /// Whether nothing of the world can be seen.
    pub fn covers_all(&self) -> bool {
        self.cover >= 1.0
    }

    /// Whether keys are letters of a name now.
    pub fn is_naming(&self) -> bool {
        self.is_naming
    }

    /// Leaves whatever the player is in the middle of. Returns whether there was anything.
    pub fn step_back(&mut self) -> bool {
        if self.is_naming {
            self.is_naming = false;
            return true;
        }
        self.selected.take().is_some()
    }

    /// Remembers where the player went, and what they saw on the way.
    pub fn follow_player(&mut self, around: &Around, seconds: f32) {
        let at = around.player();
        let sight = around.sight();
        let is_new = |(last, reach): ([f64; 2], f64)| {
            distance(last, at) > SIGHT_STEP || sight > reach + SIGHT_STEP
        };
        if self.looked.is_none_or(is_new) {
            self.looked = Some((at, sight));
            if self.map.explored.reveal(at, sight) {
                self.unsaved_for.get_or_insert(0.0);
            }
        }
        if let Some(waited) = &mut self.unsaved_for {
            *waited += seconds;
            if *waited > SAVE_EVERY {
                self.save_explored();
            }
        }
        if self
            .trail
            .last()
            .is_none_or(|last| distance(*last, at) > TRAIL_STEP)
        {
            // A new place far away is not a way that anyone walked.
            if self
                .trail
                .last()
                .is_some_and(|last| distance(*last, at) > 60.0)
            {
                self.trail.clear();
            }
            self.trail.push(at);
            if self.trail.len() > TRAIL_MARKS {
                self.trail.drain(..TRAIL_MARKS / 4);
            }
        }
    }

    /// Saves the waypoints if a name was typed since they were saved.
    pub fn save_names(&mut self, points: &Waypoints) {
        if std::mem::take(&mut self.is_unsaved) {
            points.save();
        }
    }

    /// Lets time pass, and moves the view. `size` is that of the window in points of the
    /// interface, and `cursor` the mouse in them.
    pub fn update(
        &mut self,
        input: &Input,
        (size, cursor): ((f32, f32), [f32; 2]),
        around: &Around,
        points: &mut Waypoints,
        seconds: f32,
    ) -> Option<Request> {
        self.size = size;
        self.seconds += seconds;
        if !self.is_naming {
            self.save_names(points);
        }
        self.map.set_fog(!around.is_creative);
        if !self.is_visible() {
            return None;
        }
        if self.is_open {
            self.cover = (self.cover + seconds / COVER).min(1.0);
            if self.map.is_ready() {
                self.risen = (self.risen + seconds / RISE).min(1.0);
            }
            if self.risen > 0.7 {
                self.cleared = (self.cleared + seconds / CLEAR).min(1.0);
            }
        } else {
            self.cover = (self.cover - seconds / UNCOVER).max(0.0);
            self.risen = (self.risen - seconds / SINK).max(0.0);
            if !self.is_visible() {
                // What came to light this time is known the next.
                self.map.explored.settle();
                self.map.rest();
                return None;
            }
        }
        let mut request = None;
        if let Some((place, since)) = self.dive {
            if self.seconds - since > DIVE {
                request = Some(Request::Travel(place));
            }
        } else if self.is_open {
            self.type_name(input, points);
            self.steer(input, cursor, around, points, seconds);
        }
        self.glide(seconds);
        self.map.update(&self.view, &self.goal, seconds);
        request
    }

    /// Moves the view towards its goal.
    fn glide(&mut self, seconds: f32) {
        let share = 1.0 - (-FOLLOW * if self.dive.is_some() { 0.45 } else { 1.0 } * seconds).exp();
        let (view, goal) = (&mut self.view, &mut self.goal);
        goal.width = goal.width.clamp(WIDTHS.0, WIDTHS.1);
        goal.pitch = (slope(goal.width) + self.tilt).clamp(FLATTEST, STEEPEST);
        // Every step of zooming feels the same, however much land there is.
        let width = view.width * (goal.width / view.width).powf(f64::from(share));
        // The place that the view zooms towards stays where it is on screen, if the middle moves
        // along with the width.
        let left = goal.width - view.width;
        let moved = if left.abs() > view.width * 1e-3 {
            (width - view.width) / left
        } else {
            f64::from(share)
        };
        for (from, to) in view.focus.iter_mut().zip(goal.focus) {
            *from += (to - *from) * moved;
        }
        view.width = width;
        view.yaw += shortest_turn(goal.yaw - view.yaw) * share;
        view.pitch += (goal.pitch - view.pitch) * share;
        // Mountains lift the view slowly, as it should not bump over every rock. In the fog, the
        // view does not tell what is below.
        let known = self.map.known(view.focus);
        let height = (view.height + (self.map.ground(view.focus) - view.height) * known).max(0.0);
        let rise = 1.0 - (-3.0 * seconds).exp();
        view.height += (height - view.height) * rise;
        goal.height = view.height;
    }

    fn lens(&self) -> Lens {
        self.view.lens(self.size.0 / self.size.1)
    }

    fn share(&self, cursor: [f32; 2]) -> [f32; 2] {
        [cursor[0] / self.size.0, cursor[1] / self.size.1]
    }

    /// Where a place in meters is in the window, in points, some way above the land.
    fn on_screen(&self, at: [f64; 2], above: f64) -> Option<[f32; 2]> {
        let y = f64::from(self.map.height(at)) + above;
        let [u, v] = self.lens().project([at[0], y, at[1]])?;
        Some([u * self.size.0, v * self.size.1])
    }

    /// The land's edge in the direction of a place, or the place itself if the map shows it.
    fn within(&self, at: [f64; 2]) -> ([f64; 2], bool) {
        let [x, z] = [0, 1].map(|a| at[a] - self.view.focus[a]);
        let away = x.hypot(z);
        let most = self.view.width * 0.44;
        if away <= most {
            return (at, true);
        }
        let share = most / away;
        let focus = self.view.focus;
        ([focus[0] + x * share, focus[1] + z * share], false)
    }

    /// The waypoint whose picture is under the mouse.
    fn point_at(&self, cursor: [f32; 2], points: &Waypoints) -> Option<usize> {
        let near = |(i, point): (usize, &Waypoint)| {
            let (at, _) = self.within(point.at);
            let [x, y] = self.on_screen(at, self.view.width * MARK_HEIGHT)?;
            let away = (x - cursor[0]).hypot(y - cursor[1]);
            (away < 26.0).then_some((i, away))
        };
        let found = points.all().iter().enumerate().filter_map(near);
        found.min_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    }

    fn type_name(&mut self, input: &Input, points: &mut Waypoints) {
        if !self.is_naming {
            return;
        }
        let Some(point) = self.selected.and_then(|i| points.get_mut(i)) else {
            self.is_naming = false;
            return;
        };
        self.is_unsaved |= !input.typed.is_empty();
        for letter in input.typed.chars() {
            if letter == BACKSPACE {
                point.name.pop();
            } else if point.name.chars().count() < LONGEST_NAME {
                point.name.push(letter);
            }
        }
        if input.pressed(key::RETURN) {
            self.is_naming = false;
        }
    }

    fn steer(
        &mut self,
        input: &Input,
        cursor: [f32; 2],
        around: &Around,
        points: &mut Waypoints,
        seconds: f32,
    ) {
        let at = self.share(cursor);
        let is_free = !self.covered.iter().any(|area| area.contains(cursor));
        let lens = self.lens();
        self.hover = if is_free {
            self.map.pick(&self.view, &lens, at)
        } else {
            None
        };
        self.move_mark(seconds);

        if is_free && input.scroll != 0.0 {
            let scroll = input.scroll.clamp(-MOST_SCROLL, MOST_SCROLL);
            self.zoom((-scroll * SCROLL).exp(), at);
        }
        if !self.is_naming {
            self.steer_with_keys(input, around, seconds);
            if input.pressed(key::N) {
                self.add_waypoint(self.hover.unwrap_or(self.view.focus), around, points);
            }
        }

        let is_pressed = input.buttons & 1 != 0;
        let is_turning = input.buttons & 2 != 0;
        let has_pressed = is_pressed && !self.was_pressed;
        self.was_pressed = is_pressed;
        if has_pressed && is_free {
            self.is_naming = false;
            self.hold = Some(Hold::Pressed {
                from: input.cursor,
                at,
            });
        }
        let compass = self.compass();
        if has_pressed && self.covered.contains(&compass) && compass.contains(cursor) {
            self.goal.yaw = 0.0;
        }
        if is_turning && is_free && self.hold.is_none() {
            self.hold = Some(Hold::Turn);
        }
        match self.hold {
            Some(Hold::Pressed { from, at }) => {
                let (dx, dy) = (input.cursor.0 - from.0, input.cursor.1 - from.1);
                if !is_pressed {
                    self.hold = None;
                    self.click(cursor, from, around, points);
                } else if dx.hypot(dy) > CLICK_REACH {
                    // What is grabbed is where the mouse went down, at its own height.
                    let place = self.map.pick(&self.view, &lens, at);
                    let height = place.map_or(self.view.height, |p| self.map.height(p));
                    let place = place.or_else(|| lens.meets(at, height));
                    self.hold = place.map(|place| Hold::Pull { place, height });
                }
            }
            Some(Hold::Pull { place, height }) => {
                if !is_pressed {
                    self.hold = None;
                } else if let Some(now) = lens.meets(at, height) {
                    for (a, now) in now.into_iter().enumerate() {
                        // Not further than the land that is there, or it would run away.
                        let most = self.view.width * 0.5;
                        let by = (place[a] - now).clamp(-most, most);
                        self.view.focus[a] += by;
                        self.goal.focus[a] = self.view.focus[a];
                    }
                }
            }
            Some(Hold::Turn) => {
                if is_turning {
                    let (dx, dy) = input.mouse_delta;
                    self.goal.yaw += dx as f32 * DRAG_TURN.0;
                    self.tilt += dy as f32 * DRAG_TURN.1;
                    self.limit_tilt();
                } else {
                    self.hold = None;
                }
            }
            None => {}
        }
    }

    /// The middle of the blocks at a place that the mark covers.
    fn snap(&self, at: [f64; 2]) -> [f64; 2] {
        let width = self.map.cell() * MARK_BLOCKS;
        at.map(|c| ((c / width).floor() + 0.5) * width)
    }

    /// Lets the mark glide from one place on its grid to the next.
    fn move_mark(&mut self, seconds: f32) {
        let Some(goal) = self.hover.map(|at| self.snap(at)) else {
            self.mark = None;
            return;
        };
        let near = self.map.cell() * 24.0;
        let share = f64::from(1.0 - (-38.0 * seconds).exp());
        self.mark = Some(match self.mark {
            Some(mark) if distance(mark, goal) < near => {
                let moved = [0, 1].map(|a| mark[a] + (goal[a] - mark[a]) * share);
                // At rest, it is exactly on the grid.
                if distance(moved, goal) < self.map.cell() * 0.04 {
                    goal
                } else {
                    moved
                }
            }
            _ => goal,
        });
    }

    fn limit_tilt(&mut self) {
        let slope = slope(self.goal.width);
        self.tilt = self.tilt.clamp(FLATTEST - slope, STEEPEST - slope);
    }

    fn steer_with_keys(&mut self, input: &Input, around: &Around, seconds: f32) {
        let axis =
            |positive, negative| f32::from(input.held(positive)) - f32::from(input.held(negative));
        let (ahead, aside) = (axis(key::W, key::S), axis(key::D, key::A));
        if ahead != 0.0 || aside != 0.0 {
            let way = walk_direction(self.view.yaw, ahead, aside);
            let fast = if input.held(key::SHIFT) { 2.5 } else { 1.0 };
            let by = self.view.width * KEY_PAN * fast * f64::from(seconds);
            self.goal.focus[0] += f64::from(way.x) * by;
            self.goal.focus[1] += f64::from(way.z) * by;
        }
        self.goal.yaw += axis(key::E, key::Q) * KEY_TURN * seconds;
        if input.pressed(key::SPACE) {
            self.goal.focus = around.player();
            self.goal.yaw = around.camera.yaw;
        }
    }

    /// Changes how much land there is, and keeps what is in one point of the window where it is.
    fn zoom(&mut self, factor: f64, at: [f32; 2]) {
        let aspect = self.size.0 / self.size.1;
        let height = self.view.height;
        let before = self.goal.lens(aspect).meets(at, height);
        self.goal.width = (self.goal.width * factor).clamp(WIDTHS.0, WIDTHS.1);
        // The slope follows the width. The place is kept for the slope at the end.
        self.goal.pitch = (slope(self.goal.width) + self.tilt).clamp(FLATTEST, STEEPEST);
        let after = self.goal.lens(aspect).meets(at, height);
        if let (Some(before), Some(after)) = (before, after) {
            for a in 0..2 {
                let most = self.goal.width * 0.6;
                self.goal.focus[a] += (before[a] - after[a]).clamp(-most, most);
            }
        }
    }

    fn click(&mut self, cursor: [f32; 2], at: (f64, f64), around: &Around, points: &mut Waypoints) {
        if let Some(i) = self.point_at(cursor, points) {
            self.selected = Some(i);
            let (_, is_near) = self.within(points.all()[i].at);
            if !is_near {
                self.goal.focus = points.all()[i].at;
            }
            self.last_click = None;
            return;
        }
        let is_second = self.last_click.is_some_and(|(last, when)| {
            self.seconds - when < DOUBLE_CLICK && (last.0 - at.0).hypot(last.1 - at.1) < 8.0
        });
        if let (true, Some(place)) = (is_second, self.hover) {
            self.last_click = None;
            self.add_waypoint(place, around, points);
        } else {
            self.last_click = Some((at, self.seconds));
            self.selected = None;
        }
    }

    /// Makes a waypoint in the middle of the mark.
    fn add_waypoint(&mut self, place: [f64; 2], around: &Around, points: &mut Waypoints) {
        let place = self.snap(place);
        // Its name must not tell what is under the fog.
        let point = if self.is_known(place) {
            waypoints::suggest(&around.terrain, place, points.all())
        } else {
            waypoints::suggest_unknown(place, points.all())
        };
        let i = points.add(point);
        points.save();
        self.selected = Some(i);
        self.fresh = Some((i, self.seconds));
    }

    /// Whether one can see the land at a place.
    fn is_known(&self, place: [f64; 2]) -> bool {
        self.map.known(place) > 0.5
    }

    /// Flies down to a place, before the player is taken there.
    fn dive_to(&mut self, place: [f64; 2]) {
        self.kept_width = self.goal.width;
        self.kept_tilt = Some(self.tilt);
        self.dive = Some((place, self.seconds));
        self.goal.focus = place;
        self.goal.width = WIDTHS.0;
        self.tilt = -0.15;
        self.limit_tilt();
    }

    /// Records drawing the map over what is in `target`.
    pub fn draw(
        &mut self,
        commands: &mut Commands,
        target: &Texture,
        around: &Around,
        points: &Waypoints,
    ) {
        if !self.is_visible() {
            return;
        }
        let mut models = Models::default();
        if self.risen > 0.5 && self.map.is_ready() {
            self.add_trail(&mut models);
            self.add_route(&mut models, around, points);
            self.add_player(&mut models, around);
            self.add_waypoints(&mut models, points);
            self.add_cursor(&mut models);
        }
        let scene = Scene {
            view: self.view,
            light: Light::new(around.sun),
            seconds: self.seconds,
            risen: self.risen,
            backdrop: smoothstep(0.0, 1.0, self.cover),
            cleared: smoothstep(0.0, 1.0, self.cleared),
            blocks: &models.blocks,
            beams: &models.beams,
        };
        self.map.draw(commands, target, &scene);
    }

    /// Things appear once the land is there.
    fn grown(&self) -> f32 {
        smoothstep(0.55, 0.95, self.risen)
    }

    fn add_trail(&self, models: &mut Models) {
        let gap = self.view.width * TRAIL_GAP;
        let size = (self.view.width * 0.0015) as f32 * self.grown();
        let mut last: Option<[f64; 2]> = None;
        // The newest marks are the brightest.
        for (age, at) in self.trail.iter().rev().enumerate() {
            let (_, is_near) = self.within(*at);
            if !is_near || last.is_some_and(|last| distance(last, *at) < gap) {
                continue;
            }
            last = Some(*at);
            let y = f64::from(self.map.height(*at)) + self.view.width * 0.003;
            let fade = 0.35 + 0.65 * (-(age as f32) / 700.0).exp();
            models.blocks.push(Block {
                at: [at[0], y, at[1]],
                size: [size; 3],
                yaw: 0.0,
                color: linear([0.98 * fade, 0.94 * fade, 0.86 * fade]),
                glow: 0.8,
            });
            if models.blocks.len() > 600 {
                break;
            }
        }
    }

    /// An arc of marching blocks from the player to where they are going.
    fn add_route(&self, models: &mut Models, around: &Around, points: &Waypoints) {
        let Some(target) = points.target() else {
            return;
        };
        let (start, _) = self.within(around.player());
        let (end, _) = self.within(target.at);
        let length = distance(start, end);
        let gap = self.view.width * ROUTE_GAP;
        if length < gap * 2.0 {
            return;
        }
        let [from, to] = [start, end].map(|at| f64::from(self.map.height(at)));
        let count = (length / gap) as usize;
        let phase = f64::from(self.seconds * 1.4) % 1.0;
        // Bright on dark, or it would get lost over a forest of the same color.
        let color = linear(KINDS[target.kind].color.map(|c| 0.35 * c + 0.65));
        let yaw = ((end[0] - start[0]) as f32).atan2(-(end[1] - start[1]) as f32);
        for i in 0..count {
            let t = (i as f64 + phase) / count as f64;
            let arc = 4.0 * t * (1.0 - t) * (length * 0.20).min(self.view.width * 0.13);
            // Small where it starts and ends.
            let ends = (t.min(1.0 - t) * count as f64 * 0.5).min(1.0) as f32;
            let size = (self.view.width * 0.0031) as f32 * ends * self.grown();
            let at = [
                start[0] + (end[0] - start[0]) * t,
                from + (to - from) * t + arc + self.view.width * 0.012,
                start[1] + (end[1] - start[1]) * t,
            ];
            let below = f64::from(size) * 1.1;
            let dark = [0.02, 0.02, 0.05, 1.0];
            for (below, wide, color, glow) in [(0.0, 1.0, color, 1.0), (below, 1.55, dark, 0.0)] {
                models.blocks.push(Block {
                    at: [at[0], at[1] - below, at[2]],
                    size: [size * wide, size * 0.6, size * 1.5 * wide],
                    yaw,
                    color,
                    glow,
                });
            }
        }
    }

    fn add_player(&self, models: &mut Models, around: &Around) {
        let (at, is_near) = self.within(around.player());
        let width = self.view.width;
        let ground = f64::from(self.map.height(at));
        let bob = f64::from((self.seconds * 2.4).sin()) * width * 0.0022;
        let y = ground + width * 0.034 + bob;
        let size = width * ARROW_PIXEL * f64::from(self.grown()) * if is_near { 1.0 } else { 0.6 };
        let yaw = around.camera.yaw;
        let (sin, cos) = (f64::from(yaw.sin()), f64::from(yaw.cos()));
        for (row, line) in ARROW.iter().enumerate() {
            for column in line.bytes().enumerate().filter(|(_, b)| *b == b'#') {
                let aside = (column.0 as f64 - 3.0) * size;
                let ahead = (3.0 - row as f64) * size;
                let half = size as f32 * 0.5;
                // Wider dark blocks below make an outline.
                for (below, wide, color) in [(0.0, 1.0, ARROW_COLOR), (size * 0.9, 2.1, MARK_EDGE)]
                {
                    models.blocks.push(Block {
                        at: [
                            at[0] + aside * cos + ahead * sin,
                            y - below,
                            at[1] + aside * sin - ahead * cos,
                        ],
                        size: [half * wide, half, half * wide],
                        yaw,
                        color: linear(color),
                        glow: 0.8,
                    });
                }
            }
        }
        // A ring that spreads on the ground.
        let t = (self.seconds * 0.7) % 1.0;
        self.add_ring(
            models,
            at,
            width * (0.012 + 0.030 * f64::from(t)),
            1.0 - t,
            ARROW_COLOR,
        );
        models
            .beams
            .push(beam(at, ground, y - ground, size * 0.35, ARROW_COLOR, 0.8));
    }

    /// A square of thin bars on the ground.
    fn add_ring(
        &self,
        models: &mut Models,
        at: [f64; 2],
        reach: f64,
        strength: f32,
        color: [f32; 3],
    ) {
        let thin = (self.view.width * 0.0013) as f32 * strength * self.grown();
        if thin <= 0.0 {
            return;
        }
        let y = f64::from(self.map.height(at)) + self.view.width * 0.004;
        models.add_square([at[0], y, at[1]], reach, thin, linear(color));
    }

    fn add_waypoints(&self, models: &mut Models, points: &Waypoints) {
        let width = self.view.width;
        for (i, point) in points.all().iter().enumerate() {
            let color = KINDS[point.kind].color;
            let (at, is_near) = self.within(point.at);
            let is_target = points.target_index() == Some(i);
            let is_marked = self.selected == Some(i);
            let ground = f64::from(self.map.height(at));
            // New ones fall from the sky, and bounce once.
            let age = match self.fresh {
                Some((fresh, since)) if fresh == i => (self.seconds - since) / FALL,
                _ => 9.0,
            };
            let fall = match age {
                0.0..1.0 => (1.0 - age * age) * 0.32,
                1.0..1.7 => {
                    let t = (age - 1.0) / 0.7;
                    t * (1.0 - t) * 0.09
                }
                _ => 0.0,
            };
            let float = f64::from((self.seconds * 1.7 + i as f32 * 1.9).sin()) * 0.0026;
            let grow = match () {
                () if !is_near => 0.55,
                () if is_marked => 1.3,
                () if is_target => 1.12,
                () => 1.0,
            };
            let size = width * MARK_BLOCK * grow * f64::from(self.grown());
            let y = ground + width * (MARK_HEIGHT + f64::from(fall) + float);
            // Faces the eye, and sways a little. The chosen one does so more.
            let sway = if is_marked {
                (self.seconds * 2.2).sin() * 0.7
            } else {
                (self.seconds * 0.9 + i as f32).sin() * 0.35
            };
            let yaw = self.view.yaw + sway;
            let (sin, cos) = (f64::from(yaw.sin()), f64::from(yaw.cos()));
            let half = size as f32 * 0.5;
            // A square on its corner, with a dark line around it.
            for i in 0..(2 * MARK_REACH + 1).pow(2) {
                let [column, row] = [i % (2 * MARK_REACH + 1), i / (2 * MARK_REACH + 1)];
                let [aside, up] = [column - MARK_REACH, MARK_REACH - row];
                let color = match aside.abs() + up.abs() {
                    MARK_REACH => MARK_EDGE,
                    0..MARK_REACH => color,
                    _ => continue,
                };
                let aside = f64::from(aside) * size;
                models.blocks.push(Block {
                    at: [
                        at[0] + aside * cos,
                        y + f64::from(up) * size,
                        at[1] + aside * sin,
                    ],
                    size: [half, half, half * 1.7],
                    yaw,
                    color: linear(color),
                    glow: if is_marked || is_target { 0.72 } else { 0.5 },
                });
            }
            if age < 1.0 {
                continue;
            }
            // A thread of light down to the exact place, and a tall one for where the player goes.
            let below = width * (MARK_HEIGHT + float) - size * f64::from(MARK_REACH);
            let thin = width * 0.0011;
            models
                .beams
                .push(beam(at, ground, below.max(thin), thin, color, 0.95));
            if is_target {
                let tall = width * 0.30;
                models
                    .beams
                    .push(beam(at, ground, tall, thin * 3.2, color, 0.55));
            }
            if is_marked || is_target {
                let t = (self.seconds * 0.55 + i as f32 * 0.37) % 1.0;
                let reach = width * (0.008 + 0.028 * f64::from(t));
                self.add_ring(models, at, reach, 1.0 - t, color);
            }
            if age < 2.2 {
                let t = (age - 1.0) / 1.2;
                let reach = width * (0.01 + 0.07 * f64::from(t));
                self.add_ring(models, at, reach, 1.5 * (1.0 - t), color);
            }
        }
    }

    /// Frames the blocks under the mouse.
    fn add_cursor(&self, models: &mut Models) {
        let is_idle = !matches!(self.hold, Some(Hold::Pull { .. } | Hold::Turn));
        let Some(at) = self.mark.filter(|_| is_idle && self.dive.is_none()) else {
            return;
        };
        let half = self.map.cell() * MARK_BLOCKS * 0.5;
        // On top of the highest of them.
        let inside = half * 0.5;
        let corners = [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)];
        let top = corners
            .map(|(x, z)| self.map.height([at[0] + x * inside, at[1] + z * inside]))
            .into_iter()
            .fold(f32::MIN, f32::max);
        let thin = (self.view.width * 0.0011) as f32;
        let y = f64::from(top + thin);
        models.add_square([at[0], y, at[1]], half, thin, [1.0; 4]);
    }

    /// Everything around the map: names, the waypoint that was chosen, and where one is. `top` is
    /// where there is room for the list of waypoints.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        around: &Around,
        points: &mut Waypoints,
        top: f32,
    ) -> Option<Request> {
        self.covered.clear();
        let opacity = self.cover * self.grown();
        if let Some((_, since)) = self.dive {
            // Into the light, where the loading screen takes over.
            let t = ((self.seconds - since) / DIVE).clamp(0.0, 1.0);
            let dark = Fill::plain([0.035, 0.04, 0.06, t * t * t]);
            let all = Rect::new(0.0, 0.0, self.size.0, self.size.1);
            ui.painter.rect(all, dark);
            return None;
        }
        if opacity < 0.05 || !self.is_open {
            return None;
        }
        ui.faded(opacity, |ui| {
            self.show_names(ui, points);
            self.show_place(ui, around);
            self.show_compass(ui);
            self.show_scale(ui);
            self.show_keys(ui);
            let request = self.show_modes(ui, around);
            if points.all().is_empty() || opacity < 0.9 {
                return request;
            }
            request.or(self.show_panel(ui, around, points, top))
        })
    }

    fn show_names(&self, ui: &mut Ui, points: &Waypoints) {
        let is_marked = |i: usize| self.selected == Some(i) || points.target_index() == Some(i);
        let mut order: Vec<usize> = (0..points.all().len()).collect();
        // Those that matter come first. Names that would lie over others are left out.
        order.sort_by_key(|i| (!is_marked(*i), self.selected != Some(*i)));
        let mut taken: Vec<Rect> = Vec::new();
        for i in order {
            let point = &points.all()[i];
            let (at, is_near) = self.within(point.at);
            if point.name.is_empty() || !is_marked(i) && !is_near {
                continue;
            }
            let above = self.view.width * (MARK_HEIGHT * 1.75);
            let Some([x, y]) = self.on_screen(at, above) else {
                continue;
            };
            let badge = Badge::new(&point.name).at([x, y]);
            let size = badge.area(ui).map(|side| side + theme::GAP);
            let area = Rect::around([x, y], size);
            let overlaps = |other: &Rect| {
                area.x < other.x + other.width
                    && other.x < area.x + area.width
                    && area.y < other.y + other.height
                    && other.y < area.y + area.height
            };
            if taken.iter().any(overlaps) {
                continue;
            }
            taken.push(area);
            let strength = if is_marked(i) { 1.0 } else { 0.75 };
            ui.faded(strength, |ui| badge.show(ui));
        }
    }

    /// What lies under the mouse, or where the player is.
    fn show_place(&self, ui: &mut Ui, around: &Around) {
        let terrain = &around.terrain;
        let player = around.player();
        let at = self.hover.unwrap_or(player);
        let meters = terrain.settings().scale.meters();
        let [x, z] = at.map(|c| (c / f64::from(meters)) as i32);
        let site = terrain.site(x, z, 0.0);
        let is_known = self.is_known(at);
        let name = match site.water {
            _ if !is_known => "Unerforscht",
            Some(WaterKind::Sea) => "Meer",
            Some(WaterKind::Lake) => "See",
            Some(WaterKind::River) => "Fluss",
            None => &terrain.biomes()[site.biome].name,
        };
        let height = site.height as f32 * meters;
        // Without water, the beds of seas lie open.
        let height = if height < 0.0 {
            format!("{:.0} m tief", -height)
        } else {
            format!("{height:.0} m hoch")
        };
        let text = match self.hover {
            Some(_) if !is_known => {
                format!("{} entfernt", describe_distance(distance(at, player)))
            }
            Some(_) => format!(
                "{height}  ·  {} entfernt",
                describe_distance(distance(at, player))
            ),
            None => format!("{height}  ·  hier bist du"),
        };
        let (left, bottom) = (MARGIN, self.size.1 - MARGIN);
        for (text, up, size, color) in [
            (name, 27.0 * PX, Size::Large, theme::BONE),
            (&text, 6.0 * PX, Size::Body, theme::GLASS.dim),
        ] {
            let at = [left, bottom - up];
            ui.painter.text(text, at, size, Align::Left, color);
        }
    }

    /// A round dial whose N is where north is. A click turns the map there.
    fn show_compass(&mut self, ui: &mut Ui) {
        let area = self.compass();
        let [x, y] = area.middle();
        self.covered.push(area);
        let dial = Fill {
            radius: COMPASS,
            ..theme::GLASS.fill
        };
        ui.painter.rect(area, dial);
        for (i, name) in ["N", "", "O", "", "S", "", "W", ""].iter().enumerate() {
            let angle = i as f32 * TAU / 8.0 - self.view.yaw;
            let (sin, cos) = angle.sin_cos();
            let reach = COMPASS - 7.0 * PX;
            let at = [x + sin * reach, y - cos * reach];
            if name.is_empty() {
                let dot = Rect::around(at, [PX; 2]);
                ui.painter.rect(dot, Fill::plain(theme::GLASS.dim));
                continue;
            }
            let (size, color) = if i == 0 {
                (Size::Bold, theme::BRASS)
            } else {
                (Size::Small, theme::GLASS.dim)
            };
            ui.painter.text(name, at, size, Align::Center, color);
        }
    }

    fn modes(&self) -> Rect {
        let (width, height) = MODES_SIZE;
        let compass = self.compass();
        let y = compass.y + (compass.height - height) * 0.5;
        Rect::new(compass.x - theme::WIDE_GAP - width, y, width, height)
    }

    /// Which of the two maps is shown.
    fn show_modes(&mut self, ui: &mut Ui, around: &Around) -> Option<Request> {
        let area = self.modes();
        self.covered.push(area);
        let mut mode = usize::from(around.is_creative);
        Panel::column().at(area).show(ui, |ui| {
            Choice::new("", &MODES, &mut mode).show(ui);
        });
        let wants_creative = mode == 1;
        (wants_creative != around.is_creative).then_some(Request::SetCreative(wants_creative))
    }

    /// Two lines about what the map is doing, for the statistics.
    pub fn describe(&self) -> [String; 2] {
        let status = self.map.status();
        let cell = if status.cell < 1.0 {
            format!("{:.0} cm", status.cell * 100.0)
        } else {
            format!("{:.1} m", status.cell).replace('.', ",")
        };
        let width = describe_distance(self.view.width);
        [
            format!("{width} Land, Stufe {}, Block {cell}", status.level),
            format!(
                "Kacheln: {} da, {} geladen, {} offen",
                status.shown, status.loaded, status.missing
            ),
        ]
    }

    fn compass(&self) -> Rect {
        let side = COMPASS * 2.0;
        Rect::new(self.size.0 - MARGIN - side, MARGIN, side, side)
    }

    /// How long a line of round length is.
    fn show_scale(&self, ui: &mut Ui) {
        let middle = self.view.focus;
        let (sin, cos) = self.view.yaw.sin_cos();
        // Meters for each point, in the middle of the window.
        let far = self.view.width * 0.1;
        let aside = [
            middle[0] + f64::from(cos) * far,
            middle[1] + f64::from(sin) * far,
        ];
        let lens = self.lens();
        let height = f64::from(self.view.height);
        let [a, b] = [middle, aside].map(|at| lens.project([at[0], height, at[1]]));
        let (Some(a), Some(b)) = (a, b) else { return };
        let points = (b[0] - a[0]) * self.size.0;
        if points < 1.0 {
            return;
        }
        let per_point = far / f64::from(points);
        let lengths = [
            5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0,
        ];
        let length = lengths
            .into_iter()
            .rfind(|length| length / per_point < 130.0)
            .unwrap_or(lengths[0]);
        let width = (length / per_point) as f32;
        let (right, y) = (self.size.0 - MARGIN, self.size.1 - MARGIN);
        for line in [
            Rect::new(right - width, y - 2.0 * PX, width, 2.0 * PX),
            Rect::new(right - width, y - 5.0 * PX, 2.0 * PX, 5.0 * PX),
            Rect::new(right - 2.0 * PX, y - 5.0 * PX, 2.0 * PX, 5.0 * PX),
        ] {
            ui.painter.rect(line, Fill::plain(theme::BONE));
        }
        let at = [right - width * 0.5, y - 10.0 * PX];
        let text = describe_distance(length);
        ui.painter
            .text(&text, at, Size::Small, Align::Center, theme::BONE);
    }

    fn show_keys(&self, ui: &mut Ui) {
        const KEYS: [(&str, &str); 5] = [
            ("Ziehen", "Bewegen"),
            ("Rad", "Zoom"),
            ("Rechts ziehen", "Drehen"),
            ("Doppelklick", "Wegpunkt"),
            ("Leertaste", "Zu dir"),
        ];
        // Not over the name of the place and what is below it. Those change with the mouse, so
        // this is about long ones, or the keys would come and go.
        let longest = [
            ("Unerforscht", Size::Large),
            ("100 m hoch  ·  10,0 km entfernt", Size::Body),
        ];
        let widths = longest.map(|(text, size)| ui.painter.measure(text, size));
        let taken = MARGIN + widths[0].max(widths[1]) + theme::WIDE_GAP;
        let left = (self.size.0 - crate::stats::keys_width(ui, &KEYS)) * 0.5;
        if left > taken {
            crate::stats::show_keys(ui, &KEYS, 1.0);
        }
    }

    /// The list of waypoints, or everything about the one that was chosen.
    fn show_panel(
        &mut self,
        ui: &mut Ui,
        around: &Around,
        points: &mut Waypoints,
        top: f32,
    ) -> Option<Request> {
        let player = around.player();
        // Not over the name of the place at the bottom.
        let most = (self.size.1 - top - MARGIN - 44.0 * PX).max(90.0 * PX);
        let card = |title: &'static str| {
            let area = Rect::new(MARGIN, top, PANEL_WIDTH, 0.0);
            Card::new(title).at(area).at_most(most)
        };
        let Some(i) = self.selected else {
            let mut order: Vec<(usize, f64)> = points
                .all()
                .iter()
                .enumerate()
                .map(|(i, point)| (i, distance(point.at, player)))
                .collect();
            order.sort_by(|a, b| a.1.total_cmp(&b.1));
            let mut chosen = None;
            card("Wegpunkte").show(ui, |ui| {
                Scroll::new().gap(0.0).show(ui, |ui| {
                    for (i, away) in order {
                        let point = &points.all()[i];
                        let item = Item::new(&point.name)
                            .color(KINDS[point.kind].paint())
                            .detail(describe_distance(away))
                            .chosen(points.target_index() == Some(i));
                        if item.show(ui) {
                            chosen = Some(i);
                        }
                    }
                });
            });
            self.covered.push(ui.last_area());
            if let Some(i) = chosen {
                self.selected = Some(i);
                self.goal.focus = points.all()[i].at;
            }
            return None;
        };

        let point = points.all()[i].clone();
        let is_target = points.target_index() == Some(i);
        let away = describe_distance(distance(point.at, player));
        let mut kind = point.kind;
        let (mut wants_walk, mut wants_travel, mut wants_removal) = (false, false, false);
        // Nobody travels to where they have never been.
        let is_known = self.is_known(point.at);
        let is_naming = self.is_naming;
        let mut clicked_name = false;
        card("Wegpunkt").hint(away).show(ui, |ui| {
            clicked_name = Field::new(&point.name)
                .editing(is_naming)
                .hint("Name")
                .show(ui);
            Panel::grid(6).gap(5.0 * PX).show(ui, |ui| {
                for (i, choice) in KINDS.iter().enumerate() {
                    let swatch = Swatch::new(choice.paint());
                    if swatch.chosen(i == kind).show(ui) {
                        kind = i;
                    }
                }
            });
            wants_walk = if is_target {
                Button::new("Ziel aufheben").show(ui)
            } else {
                Button::new("Hinlaufen").primary().show(ui)
            };
            Panel::grid(2).show(ui, |ui| {
                wants_travel = Button::new("Hinreisen").disabled(!is_known).show(ui);
                wants_removal = Button::new("Löschen").danger().show(ui);
            });
        });
        self.covered.push(ui.last_area());
        if clicked_name {
            self.is_naming = true;
        }
        if kind != point.kind {
            if let Some(point) = points.get_mut(i) {
                point.kind = kind;
            }
            points.save();
        }
        if wants_removal {
            points.remove(i);
            points.save();
            self.selected = None;
            self.is_naming = false;
            self.fresh = None;
        } else if wants_travel {
            self.is_naming = false;
            self.dive_to(point.at);
        } else if wants_walk {
            points.set_target((!is_target).then_some(i));
            points.save();
            // Whoever sets out wants to walk, and not to look at the map.
            return (!is_target).then_some(Request::Close);
        }
        None
    }

    /// Goes on until the map looks as it will stay, for images without a window. Shows this many
    /// meters of land, and the waypoint that the player is on the way to.
    pub fn settle(&mut self, width: f64, size: (f32, f32), points: &Waypoints) {
        // The view never goes further, so it would not get there.
        let width = width.clamp(WIDTHS.0, WIDTHS.1);
        self.size = size;
        self.goal.width = width;
        self.selected = points.target_index();
        (self.cover, self.risen, self.cleared, self.seconds) = (1.0, 1.0, 1.0, 20.0);
        for _ in 0..20_000 {
            self.glide(0.1);
            self.map.update(&self.view, &self.goal, 0.1);
            let is_there = (self.view.width / width - 1.0).abs() < 1e-3;
            if is_there && self.map.is_settled(&self.view) {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        for _ in 0..60 {
            self.glide(0.1);
        }
    }
}

/// Boxes to draw on the map.
#[derive(Default)]
struct Models {
    blocks: Vec<Block>,
    beams: Vec<Block>,
}

impl Models {
    /// Adds four bars around a square whose sides are `reach` from its middle.
    fn add_square(&mut self, at: [f64; 3], reach: f64, thin: f32, color: Color) {
        let long = reach as f32 + thin;
        for (dx, dz) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
            let (size_x, size_z) = if dx != 0.0 {
                (thin, long)
            } else {
                (long, thin)
            };
            self.blocks.push(Block {
                at: [at[0] + dx * reach, at[1], at[2] + dz * reach],
                size: [size_x, thin, size_z],
                yaw: 0.0,
                color,
                glow: 1.0,
            });
        }
    }
}

/// Light that stands on a place and fades upwards. `thin` is half its width.
fn beam(at: [f64; 2], ground: f64, height: f64, thin: f64, color: [f32; 3], alpha: f32) -> Block {
    let [r, g, b, _] = linear(color);
    Block {
        at: [at[0], ground + height * 0.5, at[1]],
        size: [thin as f32, height as f32 * 0.5, thin as f32],
        yaw: 0.0,
        color: [r, g, b, alpha],
        glow: 1.0,
    }
}

/// How steeply the eye looks down on so many meters of land.
fn slope(width: f64) -> f32 {
    let share = (width / WIDTHS.0).ln() / (WIDTHS.1 / WIDTHS.0).ln();
    PITCHES.0 + (PITCHES.1 - PITCHES.0) * share.clamp(0.0, 1.0) as f32
}

fn linear([r, g, b]: [f32; 3]) -> [f32; 4] {
    let [r, g, b] = [r, g, b].map(|c| c.powf(2.2));
    [r, g, b, 1.0]
}

pub fn distance(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

pub fn describe_distance(meters: f64) -> String {
    if meters < 1000.0 {
        format!("{meters:.0} m")
    } else {
        format!("{:.1} km", meters / 1000.0).replace('.', ",")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brick_core::math::vec3;
    use brick_sys::AutoreleasePool;
    use std::fs::{self, Permissions};
    use std::os::unix::fs::PermissionsExt;
    use std::time::{Duration, Instant};

    const SIZE: (f32, f32) = (1440.0, 900.0);
    const MIDDLE: [f32; 2] = [720.0, 480.0];

    /// Plays with the map as with a mouse and a keyboard.
    struct Player {
        screen: MapScreen,
        around: Around,
        points: Waypoints,
        input: Input,
    }

    impl Player {
        fn new() -> Self {
            let terrain = Arc::new(Terrain::with_seed(1));
            let [x, z] = terrain.find_spot([0, 0], None).unwrap();
            let camera = Camera {
                position: [f64::from(x), 100.0, f64::from(z)],
                yaw: 0.4,
                pitch: 0.0,
                fov: 1.2,
            };
            let sun = vec3(0.5, 0.7, 0.5);
            let device = Device::system_default().expect("no Metal device");
            let mut player = Self {
                screen: MapScreen::new(&device).unwrap(),
                around: Around {
                    terrain,
                    camera,
                    sun,
                    is_creative: true,
                },
                points: Waypoints::default(),
                input: Input::default(),
            };
            player.screen.open(&player.around);
            player.rest();
            player
        }

        fn step(&mut self, cursor: [f32; 2], seconds: f32) -> Option<Request> {
            self.input.cursor = (cursor[0].into(), cursor[1].into());
            let request = self.screen.update(
                &self.input,
                (SIZE, cursor),
                &self.around,
                &mut self.points,
                seconds,
            );
            self.input.end_frame();
            request
        }

        /// Until nothing moves anymore.
        fn rest(&mut self) {
            let start = Instant::now();
            loop {
                (0..20).for_each(|_| _ = self.step([5.0, 5.0], 0.008));
                let (view, goal) = (&self.screen.view, &self.screen.goal);
                let is_there = distance(view.focus, goal.focus) < view.width * 1e-4
                    && (view.width / goal.width - 1.0).abs() < 1e-4;
                if is_there && self.screen.map.is_settled(view) {
                    break;
                }
                assert!(start.elapsed().as_secs() < 30, "never settles");
                std::thread::sleep(Duration::from_millis(1));
            }
        }

        fn click(&mut self, at: [f32; 2]) {
            self.input.set_button(0, true);
            self.step(at, 0.02);
            self.input.set_button(0, false);
            self.step(at, 0.02);
        }

        fn place_at(&self, at: [f32; 2]) -> [f64; 2] {
            let screen = &self.screen;
            let place = screen
                .map
                .pick(&screen.view, &screen.lens(), screen.share(at));
            place.expect("there is land")
        }
    }

    #[test]
    fn two_clicks_make_a_waypoint_and_one_selects_it() {
        let _pool = AutoreleasePool::new();
        let mut player = Player::new();
        let place = player.place_at(MIDDLE);
        player.click(MIDDLE);
        assert!(player.points.all().is_empty(), "one click is not enough");
        player.click(MIDDLE);
        assert_eq!(player.points.all().len(), 1);
        assert_eq!(player.screen.selected, Some(0));
        let width = player.screen.map.cell() * MARK_BLOCKS;
        assert!(distance(player.points.all()[0].at, place) < width);
        // Its picture floats above the place.
        player.rest();
        let height = player.screen.view.width * MARK_HEIGHT;
        let at = player.points.all()[0].at;
        let picture = player.screen.on_screen(at, height).unwrap();
        player.click([200.0, 700.0]);
        assert_eq!(player.screen.selected, None);
        player.step(MIDDLE, 1.0);
        player.click(picture);
        assert_eq!(player.screen.selected, Some(0));
        assert_eq!(player.points.all().len(), 1);
    }

    #[test]
    fn land_follows_the_mouse() {
        let _pool = AutoreleasePool::new();
        let mut player = Player::new();
        let place = player.place_at(MIDDLE);
        player.input.set_button(0, true);
        player.step(MIDDLE, 0.02);
        for i in 1..=20 {
            let at = [MIDDLE[0] + 10.0 * i as f32, MIDDLE[1] - 5.0 * i as f32];
            player.step(at, 0.02);
        }
        let now = player.place_at([MIDDLE[0] + 200.0, MIDDLE[1] - 100.0]);
        let width = player.screen.view.width;
        assert!(distance(now, place) < width * 0.03, "{now:?} {place:?}");
        player.input.set_button(0, false);
        player.step([MIDDLE[0] + 200.0, MIDDLE[1] - 100.0], 0.02);
        assert!(player.points.all().is_empty(), "that was no click");
    }

    #[test]
    fn zooming_keeps_the_place_under_the_mouse() {
        let _pool = AutoreleasePool::new();
        let mut player = Player::new();
        let at = [900.0, 420.0];
        let place = player.place_at(at);
        let before = player.screen.view.width;
        for _ in 0..12 {
            player.input.scroll = 40.0;
            player.step(at, 0.02);
        }
        player.rest();
        let width = player.screen.view.width;
        assert!(width < before * 0.3 && width >= WIDTHS.0);
        let now = player.place_at(at);
        assert!(distance(now, place) < before * 0.05, "{now:?} {place:?}");
        // And both ends hold.
        for (scroll, end) in [(1e5, WIDTHS.0), (-1e5, WIDTHS.1)] {
            for _ in 0..30 {
                player.input.scroll = scroll;
                player.step(at, 0.02);
            }
            player.rest();
            assert!((player.screen.view.width / end - 1.0).abs() < 0.01);
        }
    }

    #[test]
    fn names_can_be_typed() {
        let _pool = AutoreleasePool::new();
        let mut player = Player::new();
        player.input.set_key(key::N, true);
        player.step(MIDDLE, 0.02);
        let old = player.points.all()[0].name.clone();
        player.screen.is_naming = true;
        // Letters that would move the map or make waypoints otherwise.
        player.input.set_key(key::N, false);
        player.input.set_key(key::N, true);
        player.input.add_typed("\u{7f}n");
        let focus = player.screen.goal.focus;
        player.step(MIDDLE, 0.02);
        assert_eq!(player.points.all().len(), 1);
        assert_eq!(player.screen.goal.focus, focus);
        let mut expected = old;
        expected.pop();
        expected.push('n');
        assert_eq!(player.points.all()[0].name, expected);
        player.input.add_typed(&"x".repeat(100));
        player.step(MIDDLE, 0.02);
        let length = player.points.all()[0].name.chars().count();
        assert_eq!(length, LONGEST_NAME);
        player.input.set_key(key::RETURN, true);
        player.step(MIDDLE, 0.02);
        assert!(!player.screen.is_naming());
    }

    #[test]
    fn diving_to_a_place_ends_there() {
        let _pool = AutoreleasePool::new();
        let mut player = Player::new();
        let place = [250.0, -300.0];
        player.screen.tilt = 0.1;
        player.screen.dive_to(place);
        let mut arrived = None;
        for _ in 0..100 {
            arrived = arrived.or(player.step(MIDDLE, 0.02));
        }
        assert_eq!(arrived, Some(Request::Travel(place)));
        player.screen.close_at_once();
        assert!(!player.screen.is_visible());
        // The next time, there is as much land as before.
        player.screen.open(&player.around);
        assert_eq!(player.screen.goal.width, FIRST_WIDTH);
        assert_eq!(player.screen.tilt, 0.1, "and it is seen as before");
    }

    #[test]
    fn the_compass_takes_clicks_only_while_it_is_drawn() {
        let _pool = AutoreleasePool::new();
        let mut player = Player::new();
        let compass = player.screen.compass();
        player.screen.goal.yaw = 1.0;
        player.click(compass.middle());
        assert_eq!(player.screen.goal.yaw, 1.0);
        player.screen.covered.push(compass);
        player.click(compass.middle());
        assert_eq!(player.screen.goal.yaw, 0.0);
    }

    #[test]
    fn closing_is_quick_and_can_be_undone() {
        let _pool = AutoreleasePool::new();
        let mut player = Player::new();
        assert!(player.screen.covers_all());
        player.screen.close();
        player.step(MIDDLE, 0.02);
        assert!(!player.screen.covers_all(), "the world shows at once");
        let frames = (0..100).take_while(|_| {
            player.step(MIDDLE, 0.02);
            player.screen.is_visible()
        });
        assert!(frames.count() <= 22);
        player.screen.open(&player.around);
        player.rest();
        player.screen.close();
        player.step(MIDDLE, 0.1);
        let risen = player.screen.risen;
        player.screen.open(&player.around);
        assert_eq!(player.screen.risen, risen, "no jump");
    }

    #[test]
    fn the_mark_stays_on_the_grid() {
        let _pool = AutoreleasePool::new();
        let mut player = Player::new();
        let width = player.screen.map.cell() * MARK_BLOCKS;
        for i in 0..12 {
            let at = [MIDDLE[0] + 7.3 * i as f32, MIDDLE[1] - 3.1 * i as f32];
            (0..30).for_each(|_| _ = player.step(at, 0.02));
            let mark = player.screen.mark.unwrap();
            let hover = player.screen.hover.unwrap();
            for a in 0..2 {
                assert!((mark[a] / width - 0.5).fract().abs() < 1e-6);
                assert!((mark[a] - hover[a]).abs() <= width * 0.5 + 1e-6);
            }
        }
        player.click(MIDDLE);
        player.click(MIDDLE);
        let at = player.points.all()[0].at;
        assert!(at.iter().all(|c| (c / width - 0.5).fract().abs() < 1e-6));
    }

    #[test]
    fn survival_hides_what_nobody_has_seen() {
        let _pool = AutoreleasePool::new();
        let mut player = Player::new();
        let here = player.around.player();
        // Far off, and with something to tell: its picture would not be the one of a plain flag.
        let there = (0..400)
            .map(|i| [here[0] + 250.0 + 20.0 * f64::from(i), here[1]])
            .find(|at| {
                let at = player.screen.snap(*at);
                waypoints::suggest(&player.around.terrain, at, &[]).kind != waypoints::FLAG
            })
            .expect("only plain land");
        assert!(player.screen.is_known(there), "creative shows everything");
        player.around.is_creative = false;
        player.step(MIDDLE, 0.02);
        assert!(!player.screen.is_known(here));
        player.screen.follow_player(&player.around, 0.0);
        assert!(player.screen.is_known(here) && !player.screen.is_known(there));
        // A waypoint in the fog does not tell what is there.
        player
            .screen
            .add_waypoint(there, &player.around, &mut player.points);
        assert_eq!(player.points.all()[0].kind, waypoints::FLAG);
        // From higher up, one sees further.
        let meters = f64::from(player.around.terrain.settings().scale.meters());
        let far = [here[0] + 80.0, here[1]];
        assert!(!player.screen.is_known(far));
        player.around.camera.position[1] = 70.0 / meters;
        player.screen.follow_player(&player.around, 0.0);
        assert!(player.screen.is_known(far));
    }

    #[test]
    fn a_map_that_cannot_be_read_is_not_written_over() {
        let _pool = AutoreleasePool::new();
        let mut player = Player::new();
        let root = std::env::temp_dir().join(format!("brick-map-{}", std::process::id()));
        let [good, bad] = ["good", "bad"].map(|name| root.join(name));
        for folder in [&good, &bad] {
            fs::create_dir_all(folder).unwrap();
        }
        let file = |folder: &Path| folder.join("explored.map");
        fs::write(file(&bad), "no map").unwrap();

        let mut explore = |folder: &Path| {
            let was_read = player.screen.set_world(Some(folder));
            player.around.camera.position[0] += 5000.0;
            player.screen.follow_player(&player.around, 0.0);
            player.screen.save_explored();
            was_read
        };
        assert!(explore(&good), "a missing file is only empty");
        let saved = fs::read(file(&good)).unwrap();
        assert!(!explore(&bad));
        assert_eq!(fs::read(file(&bad)).unwrap(), b"no map");
        assert_eq!(fs::read(file(&good)).unwrap(), saved, "of the last world");

        // The same if macOS does not let us read it.
        let allow = |mode| fs::set_permissions(file(&good), Permissions::from_mode(mode)).unwrap();
        allow(0o000);
        assert!(!explore(&good));
        allow(0o600);
        assert_eq!(fs::read(file(&good)).unwrap(), saved);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn a_click_changes_the_mode() {
        let _pool = AutoreleasePool::new();
        let mut player = Player::new();
        let device = Device::system_default().expect("no Metal device");
        let mut ui = Ui::new(&device, &[]).unwrap();
        // Until the land has risen, there is nothing around it.
        (0..100).for_each(|_| _ = player.step(MIDDLE, 0.02));
        let modes = player.screen.modes();
        let mut click = |share: f32| {
            let cursor = [modes.x + modes.width * share, modes.y + 10.0];
            let mut request = None;
            for pressed in [false, true] {
                let input = brick_ui::Input {
                    cursor,
                    pressed,
                    ..brick_ui::Input::default()
                };
                ui.begin(input, [SIZE.0, SIZE.1], 1.0, 0.02);
                let screen = &mut player.screen;
                request = screen.show(&mut ui, &player.around, &mut player.points, MARGIN);
            }
            request
        };
        assert_eq!(click(0.2), Some(Request::SetCreative(false)));
        assert_eq!(click(0.8), None, "it is creative already");
        assert!(player.screen.covered.contains(&modes));
    }

    #[test]
    fn distances_are_easy_to_read() {
        assert_eq!(describe_distance(12.4), "12 m");
        assert_eq!(describe_distance(1250.0), "1,2 km");
    }

    #[test]
    fn the_arrow_is_a_square() {
        assert!(ARROW.iter().all(|row| row.len() == ARROW.len()));
    }

    #[test]
    fn little_land_is_seen_from_the_side() {
        assert_eq!(slope(1.0), PITCHES.0);
        assert!(slope(500.0) > slope(100.0));
        assert_eq!(slope(1e6), PITCHES.1);
    }
}
