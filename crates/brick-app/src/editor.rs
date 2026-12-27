//! The editor for particles. The world goes on behind it, with the effect in it, so that everything
//! shows at once. It works on copies, and only writes a file when asked to.

use crate::effects::{self, Act};
use crate::input::{BACKSPACE, Input, key};
use crate::menu::{bent_control, control, find, small_buttons};
use crate::window::POINTS_PER_LINE;
use brick_core::math::vec3;
use brick_core::mood::{from_screen, to_screen};
use brick_core::trace::{self, Lane};
use brick_core::{Config, config::Setting, config::Unit};
use brick_particles::{Color, Curve, Effect, Layer, NUMBERS, Numbers};
use brick_render::{Camera, Renderer, SourceId};
use brick_ui::theme::PX;
use brick_ui::{
    Button, Card, Choice, Curve as Bars, Dropdown, Fact, Field, Group, Heading, Item, Rect, Scroll,
    Slider, Swatch, Text, Toggle, Ui, View, faded, theme,
};
use brick_world::{Material, Scale, Voxel, materials};
use std::time::{Duration, Instant};

/// Widths of the panels on the left and on the right, and how far they are from the window's edges.
const WIDTHS: (f32, f32) = (204.0 * PX, 272.0 * PX);
const MARGIN: f32 = theme::MARGIN;
/// How far one can go back.
const MOST_UNDO: usize = 100;
/// Seconds after which everything starts again that happens at once.
const AGAIN: f32 = 2.5;
/// How far away the camera may be from the effect, in meters.
const DISTANCES: (f32, f32) = (0.5, 9.0);
const LONGEST_NAME: usize = 24;
const MOST_COLORS: usize = 8;
/// How much rolling the dice changes a number, at most.
const DICE: f32 = 0.3;

/// Numbers by what they are about, and whether they are for layers in the air, for those with a
/// source, or both. Any that are missing here show up at the end.
const BLOCKS: &[(&str, For, &[&str])] = &[
    ("Woher", For::Both, &["from"]),
    ("Woher", For::Source, &["reach"]),
    (
        "Wo und wann",
        For::Air,
        &["within", "over_ground", "by_day", "by_night"],
    ),
    ("Wie viele", For::Air, &["amount"]),
    (
        "Wie viele",
        For::Source,
        &["per_second", "per_meter", "at_once"],
    ),
    (
        "Start",
        For::Source,
        &["speed", "speed_to", "spread", "take_along"],
    ),
    ("Unterwegs", For::Air, &["fall", "fall_to", "sway"]),
    ("Unterwegs", For::Source, &["gravity", "drag", "swirl"]),
    ("Unterwegs", For::Both, &["wind"]),
    ("Bei Kontakt", For::Source, &["on_contact", "bounce"]),
    ("Leben", For::Both, &["life", "life_to"]),
    ("Aussehen", For::Both, &["width", "width_to", "height"]),
    ("Aussehen", For::Air, &["grow"]),
    (
        "Aussehen",
        For::Both,
        &["nearest", "even", "glow", "smooth"],
    ),
];

#[derive(Clone, Copy, Debug, PartialEq)]
enum For {
    Air,
    Source,
    Both,
}

/// What [`Editor::show`] asks for.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Request {
    /// Write the chosen effect into its file.
    Save,
}

/// An effect that may be different from its file.
struct Draft {
    effect: Effect,
    /// As it is in the file. `None` if there is none yet.
    saved: Option<Effect>,
    before: Vec<Effect>,
    undone: Vec<Effect>,
}

impl Draft {
    fn new(effect: Effect, is_saved: bool) -> Self {
        Self {
            saved: is_saved.then(|| effect.clone()),
            effect,
            before: Vec::new(),
            undone: Vec::new(),
        }
    }

    fn is_changed(&self) -> bool {
        self.saved.as_ref() != Some(&self.effect)
    }
}

/// A name that is being typed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Typing {
    Effect,
    Layer,
}

/// What the camera and settings were before.
struct Before {
    camera: Camera,
    time: f32,
    wind: f32,
    measures: bool,
}

pub struct Editor {
    drafts: Vec<Draft>,
    chosen: usize,
    layer: usize,
    typing: Option<Typing>,
    /// Layers that are not shown, and whether only the chosen one is.
    hidden: Vec<bool>,
    is_alone: bool,
    /// Which color is being changed, with its hue, saturation and brightness. Those cannot always be
    /// told from the color, as gray has no hue.
    color: Option<(usize, [f32; 3])>,
    /// Whether the mouse goes on with a change that can already be undone.
    is_dragging: bool,
    /// How the source moves. The first one is what suits the effect.
    act: usize,
    pace: f32,
    is_paused: bool,
    repeats: bool,
    /// How long the effect has been running, by its own time.
    seconds: f32,
    bursts: u32,
    source: Option<SourceId>,
    /// Whether the renderer has to be told about a change, and whether everything has to start over.
    is_new: bool,
    starts: bool,
    /// Where the effect is, in voxels.
    origin: [f64; 3],
    /// Of the camera around it. Angles are in radians, and the distance is in meters.
    yaw: f32,
    pitch: f32,
    distance: f32,
    /// Where the mouse was while it turns the camera.
    turning: Option<[f32; 2]>,
    was_held: bool,
    /// What the last frame covered.
    panels: [Rect; 2],
    note: String,
    before: Option<Before>,
    dice: u32,
}

/// Ways for the source to move. The first stands for the one that suits the effect.
const ACTS: &[&str] = &["Auto", "Ruht", "Hieb", "Kreist", "Fällt"];

impl Editor {
    pub fn new(effects: Vec<Effect>) -> Self {
        Self {
            drafts: effects.into_iter().map(|e| Draft::new(e, true)).collect(),
            chosen: 0,
            layer: 0,
            typing: None,
            hidden: Vec::new(),
            is_alone: false,
            color: None,
            is_dragging: false,
            act: 0,
            pace: 1.0,
            is_paused: false,
            repeats: true,
            seconds: 0.0,
            bursts: 0,
            source: None,
            is_new: true,
            starts: true,
            origin: [0.0; 3],
            yaw: 0.0,
            pitch: -0.12,
            distance: 1.9,
            turning: None,
            was_held: false,
            panels: [Rect::default(); 2],
            note: String::new(),
            before: None,
            dice: 0x2545_F491,
        }
    }

    /// Shows an effect at a place, in voxels. The camera belongs to the editor until it is closed.
    pub fn open(&mut self, origin: [f64; 3], camera: &Camera, config: &Config) {
        self.before = Some(Before {
            camera: *camera,
            time: config.time,
            wind: config.wind,
            measures: trace::measures_gpu_steps(),
        });
        trace::measure_gpu_steps(true);
        self.origin = origin;
        self.yaw = camera.yaw;
        self.note.clear();
        (self.is_new, self.starts) = (true, true);
    }

    /// Puts everything back, except for the effects. Returns the camera from before.
    pub fn close(&mut self, renderer: &mut Renderer, config: &mut Config) -> Option<Camera> {
        let before = self.before.take()?;
        (config.time, config.wind) = (before.time, before.wind);
        trace::measure_gpu_steps(before.measures);
        self.typing = None;
        self.stop(renderer);
        renderer.set_particle_pace(1.0);
        for i in 0..self.drafts.len() {
            renderer.set_air(i, 0.0);
        }
        // Without what was only hidden here.
        let effects = self.drafts.iter().map(|draft| draft.effect.clone());
        self.tell(renderer, effects.collect());
        Some(before.camera)
    }

    /// Takes over files that were changed by hand, unless there are changes here, too. Returns what
    /// the game shows from now on.
    pub fn take_files(&mut self, files: Vec<Effect>) -> Vec<Effect> {
        for file in files {
            let known = self.drafts.iter_mut().find(|d| d.effect.name == file.name);
            match known {
                Some(draft) if draft.is_changed() => draft.saved = Some(file),
                Some(draft) => *draft = Draft::new(file, true),
                None => self.drafts.push(Draft::new(file, true)),
            }
        }
        self.keep_in_range();
        (self.is_new, self.starts) = (true, true);
        self.drafts.iter().map(|d| d.effect.clone()).collect()
    }

    pub fn choose(&mut self, name: &str) -> bool {
        let found = self.drafts.iter().position(|d| d.effect.name == name);
        if let Some(found) = found {
            self.go_to(found);
        }
        found.is_some()
    }

    fn go_to(&mut self, effect: usize) {
        self.chosen = effect;
        self.layer = 0;
        self.hidden.clear();
        self.is_alone = false;
        self.color = None;
        self.typing = None;
        self.note.clear();
        (self.is_new, self.starts) = (true, true);
    }

    pub fn effect(&self) -> &Effect {
        &self.drafts[self.chosen].effect
    }

    /// Whether letters go into a name.
    pub fn is_typing(&self) -> bool {
        self.typing.is_some()
    }

    /// Ends typing, if that is what is going on.
    pub fn step_back(&mut self) -> bool {
        self.finish_name();
        self.typing.take().is_some()
    }

    /// For after [`Request::Save`].
    pub fn saved(&mut self, result: Result<(), String>) {
        let draft = &mut self.drafts[self.chosen];
        self.note = match result {
            Ok(()) => {
                draft.saved = Some(draft.effect.clone());
                "Gespeichert".into()
            }
            Err(e) => format!("Nicht gespeichert: {e}"),
        };
    }

    fn keep_in_range(&mut self) {
        self.chosen = self.chosen.min(self.drafts.len() - 1);
        let layers = self.effect().layers.len();
        self.layer = self.layer.min(layers - 1);
        self.hidden.resize(layers, false);
        let colors = self.effect().layers[self.layer].colors.len();
        self.color = self.color.filter(|(i, _)| *i < colors);
    }

    /// Takes the keyboard for names, and the mouse next to the panels for the camera.
    pub fn update(&mut self, input: &Input, cursor: [f32; 2]) {
        self.type_name(input);
        let is_free = !self.panels.iter().any(|panel| panel.contains(cursor));
        if is_free {
            let notches = (input.scroll / POINTS_PER_LINE) as f32;
            let distance = self.distance * 0.9_f32.powf(notches);
            self.distance = distance.clamp(DISTANCES.0, DISTANCES.1);
        }
        let held = input.buttons & 1 != 0;
        match self.turning {
            _ if !held => self.turning = None,
            Some(last) => {
                self.yaw -= (cursor[0] - last[0]) * 0.006;
                self.pitch = (self.pitch - (cursor[1] - last[1]) * 0.006).clamp(-1.5, 0.6);
                self.turning = Some(cursor);
            }
            None if is_free && !self.was_held => {
                self.turning = Some(cursor);
            }
            None => {}
        }
        self.was_held = held;
    }

    fn type_name(&mut self, input: &Input) {
        let Some(typing) = self.typing else { return };
        let layer = self.layer;
        let effect = &mut self.drafts[self.chosen].effect;
        let name = match typing {
            Typing::Effect => &mut effect.name,
            Typing::Layer => &mut effect.layers[layer].name,
        };
        for letter in input.typed.chars() {
            // Names of files are kept simple, as they are names in the code, too.
            let letter = match (typing, letter) {
                (Typing::Effect, ' ' | '-') => '_',
                (Typing::Effect, _) => letter.to_ascii_lowercase(),
                _ => letter,
            };
            let fits = letter.is_ascii_lowercase()
                || letter == '_'
                || letter.is_ascii_digit() && !name.is_empty()
                || typing == Typing::Layer && (letter.is_alphanumeric() || letter == ' ');
            if letter == BACKSPACE {
                name.pop();
            } else if fits && name.chars().count() < LONGEST_NAME {
                name.push(letter);
            }
        }
        if input.pressed(key::RETURN) {
            self.step_back();
        }
    }

    /// No two effects and no two layers have the same name, and none has none.
    fn finish_name(&mut self) {
        let chosen = self.chosen;
        match self.typing {
            Some(Typing::Effect) => {
                let others = self.drafts.iter().enumerate().filter(|(i, _)| *i != chosen);
                let others: Vec<_> = others.map(|(_, d)| d.effect.name.clone()).collect();
                let name = &mut self.drafts[chosen].effect.name;
                *name = free_name(name.trim(), "effect", &others);
            }
            Some(Typing::Layer) => {
                let layers = &mut self.drafts[chosen].effect.layers;
                let others = layers.iter().enumerate().filter(|(i, _)| *i != self.layer);
                let others: Vec<_> = others.map(|(_, layer)| layer.name.clone()).collect();
                let name = &mut layers[self.layer].name;
                *name = free_name(name.trim(), "ebene", &others);
            }
            None => {}
        }
    }

    /// Where the camera is while the editor is open.
    pub fn camera(&self, fov: f32, scale: Scale) -> Camera {
        let mut camera = Camera {
            position: self.origin,
            yaw: self.yaw,
            pitch: self.pitch,
            fov,
        };
        let meters = scale.meters();
        camera.move_by(vec3(0.0, 0.35, 0.0) * (1.0 / meters));
        camera.move_by(camera.forward() * (-self.distance / meters));
        camera
    }

    /// Lets the effect go on in the world.
    pub fn play(
        &mut self,
        renderer: &mut Renderer,
        (config, scale): (&Config, Scale),
        seconds: f32,
    ) {
        if std::mem::take(&mut self.is_new) {
            let shown = self.shown();
            self.tell(renderer, shown);
        }
        if std::mem::take(&mut self.starts) {
            self.stop(renderer);
            renderer.clear_particles();
            (self.seconds, self.bursts) = (0.0, 0);
        }
        let pace = if self.is_paused { 0.0 } else { self.pace };
        renderer.set_particle_pace(pace);
        self.seconds += seconds * pace;
        for i in 0..self.drafts.len() {
            let is_shown = i == self.chosen && self.effect().is_air();
            renderer.set_air(i, f32::from(is_shown));
        }
        if self.effect().is_air() {
            return;
        }
        let act = match self.act {
            0 => Act::of(self.effect()),
            1 => Act::Rest,
            2 => Act::Swing,
            3 => Act::Circle,
            _ => Act::Drop,
        };
        let meters = f64::from(scale.meters());
        let stand = self.origin.map(|c| c * meters);
        let place = act.place(stand, self.seconds, self.bursts, scale);
        match self.source {
            Some(source) => renderer.move_to(source, &place),
            None => self.source = Some(renderer.start(self.chosen, &place, config)),
        }
        let turns = (self.seconds / AGAIN) as u32;
        if turns > self.bursts {
            self.bursts = turns;
            if self.repeats {
                renderer.burst(self.chosen, &place, config);
            }
        }
    }

    fn stop(&mut self, renderer: &mut Renderer) {
        if let Some(source) = self.source.take() {
            renderer.stop(source);
        }
    }

    fn tell(&mut self, renderer: &mut Renderer, effects: Vec<Effect>) {
        let layers = |effects: &[Effect]| -> Vec<usize> {
            effects.iter().map(|effect| effect.layers.len()).collect()
        };
        // Everything that runs is gone then.
        self.starts |= layers(&effects) != layers(renderer.effects());
        if let Err(e) = renderer.set_effects(effects) {
            self.note = e;
        }
    }

    /// All effects, without the layers that are hidden.
    fn shown(&self) -> Vec<Effect> {
        let mut effects: Vec<_> = self.drafts.iter().map(|d| d.effect.clone()).collect();
        for (i, layer) in effects[self.chosen].layers.iter_mut().enumerate() {
            let is_hidden = self.hidden.get(i).is_some_and(|hidden| *hidden);
            if is_hidden || self.is_alone && i != self.layer {
                let numbers = &mut layer.numbers;
                (numbers.amount, numbers.per_second) = (0.0, 0.0);
                (numbers.per_meter, numbers.at_once) = (0.0, 0.0);
                // Others may still turn into it.
                layer.size = Curve([0.0; 8]);
            }
        }
        effects
    }

    /// Shows both panels. Everything that is changed shows at once.
    pub fn show(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        world: &[Material],
        renderer: &Renderer,
    ) -> Option<Request> {
        self.keep_in_range();
        let [width, height] = ui.size();
        let high = height - 2.0 * MARGIN;
        let right = WIDTHS.1.min(width - WIDTHS.0 - 3.0 * MARGIN).max(240.0);
        self.panels = [
            Rect::new(MARGIN, MARGIN, WIDTHS.0, high),
            Rect::new(width - right - MARGIN, MARGIN, right, high),
        ];
        let old = self.effect().clone();
        let which = self.chosen;
        self.show_list(ui, config, world, renderer);
        // The panel on the right is about what was chosen until now.
        if which != self.chosen {
            return None;
        }
        let request = self.show_layer(ui, world);
        self.note_change(old, ui.is_pressed());
        request
    }

    /// Remembers what an effect was before a change. A drag with the mouse is one change.
    fn note_change(&mut self, old: Effect, is_pressed: bool) {
        let draft = &mut self.drafts[self.chosen];
        tidy(&mut draft.effect);
        if draft.effect != old {
            if !self.is_dragging {
                draft.before.push(old.clone());
                if draft.before.len() > MOST_UNDO {
                    draft.before.remove(0);
                }
                draft.undone.clear();
            }
            self.starts |= draft.effect.layers.len() != old.layers.len();
            self.is_new = true;
            self.is_dragging = true;
            self.note.clear();
        }
        self.is_dragging &= is_pressed;
        self.keep_in_range();
    }

    fn undo(&mut self, forward: bool) {
        let draft = &mut self.drafts[self.chosen];
        let (from, to) = if forward {
            (&mut draft.undone, &mut draft.before)
        } else {
            (&mut draft.before, &mut draft.undone)
        };
        if let Some(effect) = from.pop() {
            // Names are not part of it, or files would get mixed up.
            let name = draft.effect.name.clone();
            to.push(std::mem::replace(&mut draft.effect, effect));
            draft.effect.name = name;
            self.color = None;
            (self.is_new, self.starts) = (true, true);
        }
        self.keep_in_range();
    }

    /// Effects, layers, and how they are shown.
    fn show_list(
        &mut self,
        ui: &mut Ui,
        config: &mut Config,
        world: &[Material],
        renderer: &Renderer,
    ) {
        let area = self.panels[0];
        let is_air = self.effect().is_air();
        let count = if is_air {
            renderer.air_count(config)
        } else {
            renderer.particle_count()
        };
        let card = Card::new("Partikel").hint("Esc: zurück");
        card.at(area).show(ui, |ui| {
            Scroll::new().show(ui, |ui| {
                self.list_effects(ui, world);
                self.list_layers(ui, world);
                self.show_preview(ui, config);
            });
            View::grid(2).show(ui, |ui| {
                if Button::new("Neu starten").show(ui) {
                    (self.starts, self.is_paused) = (true, false);
                }
                let pause = if self.is_paused { "Weiter" } else { "Pause" };
                self.is_paused ^= Button::new(pause).show(ui);
            });
            let kind = if is_air {
                "ohne Speicher"
            } else {
                "im Speicher"
            };
            Fact::new(&format!("{} Partikel", thousands(count)), kind).show(ui);
            let ms = gpu_ms().map_or("–".into(), |ms| format!("{ms:.2} ms").replace('.', ","));
            Fact::new("GPU, ohne Anzeigen", ms).show(ui);
        });
    }

    fn show_preview(&mut self, ui: &mut Ui, config: &mut Config) {
        Group::new("Vorschau").show(ui, |ui| {
            Dropdown::new("Quelle", ACTS, &mut self.act).show(ui);
            let text = format!("{:.0} %", self.pace * 100.0);
            Slider::new("Zeitlupe", &mut self.pace, (0.05, 1.0))
                .text(&text)
                .step(0.05)
                .usual(1.0)
                .show(ui);
            Toggle::new("Immer wieder", &mut self.repeats)
                .usual(true)
                .show(ui);
            for key in ["time", "wind"] {
                if let Some(setting) = find(key) {
                    control(ui, setting, config, setting.get(&Config::default()));
                }
            }
        });
    }

    fn list_effects(&mut self, ui: &mut Ui, world: &[Material]) {
        let mut wanted = None;
        Group::new("Effekte").show(ui, |ui| {
            for (i, draft) in self.drafts.iter().enumerate() {
                let detail = if draft.is_changed() { "geändert" } else { "" };
                let item = Item::new(&draft.effect.name)
                    .detail(detail)
                    .color(color_in_list(draft.effect.layers.first(), world))
                    .chosen(i == self.chosen);
                if item.show(ui) {
                    wanted = Some(i);
                }
            }
        });
        if let Some(i) = wanted {
            self.finish_name();
            self.go_to(i);
        }
        let button = small_buttons(ui, 2, [("Neu", None), ("Kopieren", None)]);
        if let Some(button) = button {
            let names: Vec<_> = self.drafts.iter().map(|d| d.effect.name.clone()).collect();
            let mut effect = if button == 0 {
                starter()
            } else {
                self.effect().clone()
            };
            effect.name = free_name(&effect.name, "effect", &names);
            self.drafts.push(Draft::new(effect, false));
            self.go_to(self.drafts.len() - 1);
            self.typing = Some(Typing::Effect);
        }
    }

    fn list_layers(&mut self, ui: &mut Ui, world: &[Material]) {
        let old = self.effect().clone();
        let mut wanted = None;
        Group::new("Ebenen").show(ui, |ui| {
            for (i, layer) in self.effect().layers.iter().enumerate() {
                let is_hidden = self.hidden.get(i).is_some_and(|hidden| *hidden);
                let detail = match layer.then {
                    _ if is_hidden => "versteckt".to_string(),
                    Some(then) => format!("dann {}", self.effect().layers[then].name),
                    None => String::new(),
                };
                let color = color_in_list(Some(layer), world);
                let item = Item::new(&layer.name)
                    .detail(detail)
                    .color(faded(color, if is_hidden { 0.3 } else { 1.0 }))
                    .chosen(i == self.layer);
                if item.show(ui) {
                    wanted = Some(i);
                }
            }
        });
        if let Some(i) = wanted {
            self.finish_name();
            self.typing = None;
            self.color = None;
            self.layer = i;
            self.is_new |= self.is_alone;
        }
        let chosen = self.layer;
        let layers = &mut self.drafts[self.chosen].effect.layers;
        let buttons = [("Neu", None), ("Kopieren", None), ("Löschen", None)];
        match small_buttons(ui, buttons.len(), buttons) {
            Some(button @ (0 | 1)) => {
                let names: Vec<_> = layers.iter().map(|layer| layer.name.clone()).collect();
                let mut layer = if button == 0 {
                    starter().layers.remove(0)
                } else {
                    layers[chosen].clone()
                };
                layer.name = free_name(&layer.name, "ebene", &names);
                // It is now below everything that it could turn into.
                layer.then = None;
                layers.push(layer);
                self.layer = layers.len() - 1;
                self.color = None;
            }
            Some(_) if layers.len() > 1 => {
                remove_layer(layers, chosen);
                self.hidden.remove(chosen);
                self.color = None;
            }
            Some(_) => self.note = "Ein Effekt braucht eine Ebene".into(),
            None => {}
        }
        if *self.effect() != old {
            self.note_change(old, false);
        }
        self.keep_in_range();
        let mut is_visible = !self.hidden[self.layer];
        let was_alone = self.is_alone;
        Group::new("").show(ui, |ui| {
            Toggle::new("Sichtbar", &mut is_visible)
                .usual(true)
                .show(ui);
            Toggle::new("Nur diese Ebene", &mut self.is_alone).show(ui);
        });
        self.is_new |= is_visible == self.hidden[self.layer] || was_alone != self.is_alone;
        self.hidden[self.layer] = !is_visible;
    }

    /// Everything about the chosen layer.
    fn show_layer(&mut self, ui: &mut Ui, world: &[Material]) -> Option<Request> {
        let mut request = None;
        let area = self.panels[1];
        let title = self.effect().name.clone();
        let draft = &self.drafts[self.chosen];
        let hint = if !self.note.is_empty() {
            self.note.clone()
        } else if draft.is_changed() {
            "nicht gespeichert".into()
        } else {
            String::new()
        };
        Card::new(title).hint(hint).at(area).show(ui, |ui| {
            Scroll::new().show(ui, |ui| self.change_layer(ui, world));
            View::grid(2).show(ui, |ui| {
                if Button::new("Speichern").primary().show(ui) {
                    self.step_back();
                    request = Some(Request::Save);
                }
                if Button::new("Würfeln").show(ui) {
                    self.roll_dice();
                }
                let count = |list: &[Effect], word: &str| match list.len() {
                    0 => word.to_string(),
                    count => format!("{word} ({count})"),
                };
                let draft = &self.drafts[self.chosen];
                let labels = [count(&draft.before, "Zurück"), count(&draft.undone, "Vor")];
                let is_empty = [draft.before.is_empty(), draft.undone.is_empty()];
                for ((label, is_empty), forward) in
                    labels.into_iter().zip(is_empty).zip([false, true])
                {
                    if Button::new(label).disabled(is_empty).show(ui) {
                        self.undo(forward);
                    }
                }
            });
        });
        request
    }

    fn change_layer(&mut self, ui: &mut Ui, world: &[Material]) {
        let is_new = self.drafts[self.chosen].saved.is_none();
        if is_new {
            Heading::new("Name des Effekts").show(ui);
            let is_typing = self.typing == Some(Typing::Effect);
            let name = self.effect().name.clone();
            if Field::new(&name).editing(is_typing).show(ui) {
                self.step_back();
                self.typing = Some(Typing::Effect);
            }
        }
        Heading::new("Name der Ebene").show(ui);
        let is_typing = self.typing == Some(Typing::Layer);
        let name = self.effect().layers[self.layer].name.clone();
        if Field::new(&name).editing(is_typing).show(ui) {
            self.step_back();
            self.typing = Some(Typing::Layer);
        }

        let chosen = self.layer;
        let below: Vec<(usize, String)> = self.effect().layers[chosen + 1..]
            .iter()
            .enumerate()
            .filter(|(_, layer)| !layer.is_air())
            .map(|(i, layer)| (chosen + 1 + i, layer.name.clone()))
            .collect();
        let color = &mut self.color;
        let layer = &mut self.drafts[self.chosen].effect.layers[chosen];
        let is_air = layer.is_air();
        let usual = Numbers::default();
        let fits = |about: For| match about {
            For::Air => is_air,
            For::Source => !is_air,
            For::Both => true,
        };
        let blocks: Vec<_> = BLOCKS.iter().filter(|(_, about, _)| fits(*about)).collect();
        for blocks in blocks.chunk_by(|a, b| a.0 == b.0) {
            let title = blocks[0].0;
            Group::new(title).show(ui, |ui| {
                let keys = blocks.iter().flat_map(|(_, _, keys)| *keys);
                for number in keys.filter_map(|key| number(key)) {
                    let usual = number.get(&usual);
                    bent_control(ui, number, &mut layer.numbers, usual, bend(number));
                }
                if title == "Leben" && !below.is_empty() {
                    let mut names = vec!["Nichts"];
                    names.extend(below.iter().map(|(_, name)| name.as_str()));
                    let now = below.iter().position(|(i, _)| layer.then == Some(*i));
                    let mut choice = now.map_or(0, |i| i + 1);
                    Dropdown::new("Wird zu", &names, &mut choice).show(ui);
                    layer.then = choice.checked_sub(1).map(|i| below[i].0);
                }
            });
        }
        let is_known = |key: &str| BLOCKS.iter().any(|(_, _, keys)| keys.contains(&key));
        let rest: Vec<_> = NUMBERS.iter().filter(|n| !is_known(n.key)).collect();
        if !rest.is_empty() {
            Group::new("Weiteres").show(ui, |ui| {
                for number in rest {
                    control(ui, number, &mut layer.numbers, number.get(&usual));
                }
            });
        }
        Group::new("Im Lauf des Lebens").show(ui, |ui| {
            Bars::new("Größe", &mut layer.size.0, 1.5)
                .usual(1.0)
                .show(ui);
            if layer.fades && layer.numbers.glow > 0.0 {
                Bars::new("Leuchten", &mut layer.shine.0, 1.0).show(ui);
            }
        });
        change_colors(ui, layer, color, world);
    }

    /// Changes all numbers of the layer a little, for ideas.
    fn roll_dice(&mut self) {
        let layer = self.layer;
        for number in NUMBERS.iter().filter(|number| number.names.is_empty()) {
            self.dice ^= self.dice << 13;
            self.dice ^= self.dice >> 17;
            self.dice ^= self.dice << 5;
            let share = (self.dice >> 8) as f32 / (1 << 24) as f32 * 2.0 - 1.0;
            let numbers = &mut self.drafts[self.chosen].effect.layers[layer].numbers;
            let value = number.get(numbers);
            if value != 0.0 {
                number.set(numbers, value * (1.0 + DICE * share));
            }
        }
    }
}

/// The colors of a layer, and a way to change one of them.
fn change_colors(
    ui: &mut Ui,
    layer: &mut Layer,
    chosen: &mut Option<(usize, [f32; 3])>,
    world: &[Material],
) {
    Heading::new("Farbe").show(ui);
    // Without a source, the leaves above can have a color, too.
    let has_source = !layer.is_air() || layer.numbers.within == 2.0;
    let ways: &[&str] = match (has_source, layer.is_air()) {
        (false, _) => &["Zufällig", "Verlauf"],
        (_, true) => &["Zufällig", "Verlauf", "Des Laubs"],
        _ => &["Zufällig", "Verlauf", "Der Quelle"],
    };
    let before = if layer.colors.is_empty() {
        2
    } else {
        usize::from(layer.fades)
    };
    let mut way = before.min(ways.len() - 1);
    Choice::new("", ways, &mut way).show(ui);
    if way != before {
        layer.fades = way == 1;
        if way == 2 {
            layer.colors.clear();
            *chosen = None;
        } else if layer.colors.is_empty() {
            layer.colors.push(Color::Own([1.0, 0.3, 0.05]));
        }
    }
    if layer.colors.is_empty() {
        return;
    }
    let screen = |color: &Color| {
        let linear = match *color {
            Color::Material(voxel) => world[usize::from(voxel)].albedo,
            Color::Own(color) => color,
        };
        to_screen(linear)
    };
    let shown: Vec<_> = layer.colors.iter().map(|c| opaque(screen(c))).collect();
    let marked = chosen.map(|(i, _)| i);
    if let Some(i) = swatches(ui, MOST_COLORS, &shown, marked) {
        *chosen = (marked != Some(i)).then(|| (i, hue_of(screen(&layer.colors[i]))));
    }
    match small_buttons(ui, 2, [("Mehr", None), ("Weniger", None)]) {
        Some(0) if layer.colors.len() < MOST_COLORS => {
            // Next to the chosen one, as something in between is easier to change than to find.
            let at = marked.unwrap_or(layer.colors.len() - 1);
            layer.colors.insert(at + 1, layer.colors[at]);
            *chosen = Some((at + 1, hue_of(screen(&layer.colors[at]))));
        }
        Some(1) if layer.colors.len() > 1 => {
            layer
                .colors
                .remove(marked.unwrap_or(layer.colors.len() - 1));
            *chosen = None;
        }
        _ => {}
    }
    let Some((i, hue)) = chosen else {
        Text::new("Farbe anklicken, um sie zu ändern")
            .dim()
            .show(ui);
        return;
    };
    let old = *hue;
    Group::new("").show(ui, |ui| {
        let names = ["Farbton", "Sättigung", "Helligkeit"];
        for (part, name) in names.into_iter().enumerate() {
            let text = if part == 0 {
                format!("{:.0}°", hue[0] * 360.0)
            } else {
                format!("{:.0} %", hue[part] * 100.0)
            };
            Slider::new(name, &mut hue[part], (0.0, 1.0))
                .text(&text)
                .usual(old[part])
                .show(ui);
        }
    });
    if *hue != old {
        layer.colors[*i] = Color::Own(from_screen(color_of(*hue)));
    }
    Text::new("Oder ein Material").dim().show(ui);
    let pure: Vec<Voxel> = (1..materials::NAMES.len() as Voxel).collect();
    let colors: Vec<_> = pure
        .iter()
        .map(|voxel| opaque(to_screen(world[usize::from(*voxel)].albedo)))
        .collect();
    let current = pure
        .iter()
        .position(|voxel| layer.colors[*i] == Color::Material(*voxel));
    if let Some(picked) = swatches(ui, 13, &colors, current) {
        layer.colors[*i] = Color::Material(pure[picked]);
        *hue = hue_of(screen(&layer.colors[*i]));
    }
}

fn opaque([r, g, b]: [f32; 3]) -> brick_ui::Color {
    [r, g, b, 1.0]
}

/// Colors to choose from, so many of them next to each other. Returns the one that was clicked.
fn swatches(
    ui: &mut Ui,
    across: usize,
    colors: &[brick_ui::Color],
    chosen: Option<usize>,
) -> Option<usize> {
    let mut clicked = None;
    View::grid(across).gap(2.0 * PX).show(ui, |ui| {
        for (i, color) in colors.iter().enumerate() {
            if Swatch::new(*color).chosen(chosen == Some(i)).show(ui) {
                clicked = Some(i);
            }
        }
    });
    clicked
}

/// The color that stands for a layer in a list.
fn color_in_list(layer: Option<&Layer>, world: &[Material]) -> brick_ui::Color {
    let middle = layer.and_then(|layer| layer.colors.get(layer.colors.len() / 3));
    let color = match middle {
        Some(Color::Material(voxel)) => world[usize::from(*voxel)].albedo,
        Some(Color::Own(color)) => *color,
        None => world[usize::from(materials::STONE)].albedo,
    };
    opaque(to_screen(color))
}

/// Most effects need small numbers, and few of them very large ones. See [`Slider::bend`].
fn bend(number: &Setting<Numbers>) -> f32 {
    match number.unit {
        Unit::Count => 5.0,
        Unit::Percent => 1.0,
        // Those that go below 0 have it in the middle.
        _ if number.min < 0.0 => 1.0,
        _ => 2.5,
    }
}

fn number(key: &str) -> Option<&'static Setting<Numbers>> {
    NUMBERS.iter().find(|number| number.key == key)
}

/// Removes a layer, and what leads to it.
fn remove_layer(layers: &mut Vec<Layer>, place: usize) {
    layers.remove(place);
    for layer in layers {
        layer.then = match layer.then {
            Some(then) if then == place => None,
            Some(then) if then > place => Some(then - 1),
            then => then,
        };
    }
}

/// Removes what makes no sense any more after a change.
fn tidy(effect: &mut Effect) {
    let airy: Vec<bool> = effect.layers.iter().map(Layer::is_air).collect();
    for (i, layer) in effect.layers.iter_mut().enumerate() {
        if airy[i] || layer.then.is_some_and(|then| airy[then]) {
            layer.then = None;
        }
        if airy[i] && layer.colors.is_empty() && layer.numbers.within != 2.0 {
            layer.colors.push(Color::Material(materials::SNOW));
        }
    }
}

/// What a new effect starts with.
fn starter() -> Effect {
    let text = "[funken]\nfrom = ball\nreach = 0.05\nper_second = 200\nlife = 0.6 1.4\n\
                width = 1 2.5\nspeed = 0.6 1.4\nspread = 0.4\ngravity = 3\ndrag = 0.5\n\
                on_contact = bounce\nsize = 1 1 1 0.8 0.6 0.4 0.2\ncolor = #ffb040 #ff7020\n\
                glow = 4\neven = 1\nsmooth = 1";
    Effect::parse("neu", text).expect("it is always the same")
}

/// A name that nothing else has, as close to the wanted one as possible.
fn free_name(wanted: &str, usual: &str, taken: &[String]) -> String {
    let wanted = if wanted.is_empty() { usual } else { wanted };
    if !taken.iter().any(|name| name == wanted) {
        return wanted.into();
    }
    let root = wanted.trim_end_matches(|c: char| c.is_ascii_digit());
    let root = root.trim_end_matches('_');
    let mut names = (2..).map(|i| format!("{root}_{i}"));
    names
        .find(|name| !taken.contains(name))
        .expect("numbers never end")
}

/// Hue, saturation and brightness, all from 0 to 1.
fn hue_of([r, g, b]: [f32; 3]) -> [f32; 3] {
    let most = r.max(g).max(b);
    let range = most - r.min(g).min(b);
    if range <= 0.0 {
        return [0.0, 0.0, most];
    }
    let hue = if most == r {
        (g - b) / range
    } else if most == g {
        2.0 + (b - r) / range
    } else {
        4.0 + (r - g) / range
    };
    [(hue / 6.0).rem_euclid(1.0), range / most, most]
}

/// The opposite of [`hue_of`].
fn color_of([hue, saturation, brightness]: [f32; 3]) -> [f32; 3] {
    [0.0, 2.0 / 3.0, 1.0 / 3.0].map(|shift| {
        let away = ((hue + shift).fract() * 6.0 - 3.0).abs() - 1.0;
        brightness * (1.0 - saturation * (1.0 - away.clamp(0.0, 1.0)))
    })
}

fn thousands(count: usize) -> String {
    let digits = count.to_string();
    let start = digits.len() % 3;
    let (first, rest) = digits.split_at(start);
    let groups = rest.as_bytes().chunks(3);
    let groups = groups.map(|group| String::from_utf8_lossy(group).into_owned());
    let all: Vec<_> = std::iter::once(first.to_string())
        .filter(|first| !first.is_empty())
        .chain(groups)
        .collect();
    all.join(".")
}

/// How long the GPU takes to work out particles, on average over the last moment.
fn gpu_ms() -> Option<f64> {
    let spans = trace::spans_since(Instant::now() - Duration::from_millis(700));
    let steps = spans.iter().filter(|span| span.lane == Lane::GpuSteps);
    let times: Vec<_> = steps
        .filter(|span| span.name == "Partikel")
        .map(|span| (span.end - span.start).as_secs_f64() * 1000.0)
        .collect();
    (!times.is_empty()).then(|| times.iter().sum::<f64>() / times.len() as f64)
}

/// Where an effect is shown: on the middle stand of the testing ground, or in front of the player.
pub fn place_for(camera: &Camera, terrain: &brick_gen::Terrain) -> [f64; 3] {
    let meters = f64::from(terrain.settings().scale.meters());
    if terrain.settings().stage {
        return effects::middle_stand().map(|c| f64::from(c) / meters);
    }
    let (sin, cos) = camera.yaw.sin_cos();
    let away = 2.2 / meters;
    let x = camera.position[0] + f64::from(sin) * away;
    let z = camera.position[2] - f64::from(cos) * away;
    let ground = terrain.height(x.floor() as i32, z.floor() as i32).max(0);
    [x, f64::from(ground), z]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::icons;
    use brick_gpu::Device;
    use brick_sys::AutoreleasePool;
    use brick_world::{DEFAULT_MATERIALS, parse_materials};

    const SIZE: [f32; 2] = [1200.0, 2400.0];
    /// How far below the top of its panel the list of layers begins, with two effects above it.
    const LAYERS: f32 = 210.0;

    fn effect(name: &str) -> Effect {
        let text = "[a]\nfrom = ball\nper_second = 100\nthen = b\ncolor = #ff0000 snow\n\
                    [b]\nfrom = ball\nlife = 2\nthen = c\nfade = #00ff00 #0000ff\n\
                    [c]\nfrom = ball\ncolor = source";
        Effect::parse(name, text).unwrap()
    }

    /// The editor with everything that it needs, and a hand on the mouse.
    struct Desk {
        editor: Editor,
        ui: Ui,
        renderer: Renderer,
        world: Vec<Material>,
        config: Config,
        request: Option<Request>,
    }

    impl Desk {
        fn new() -> Self {
            let device = Device::system_default().expect("no Metal device");
            let mut renderer = Renderer::new(&device).unwrap();
            let effects = vec![effect("one"), effect("two")];
            renderer.set_effects(effects.clone()).unwrap();
            Self {
                editor: Editor::new(effects),
                ui: Ui::new(&device, icons::images()).unwrap(),
                renderer,
                world: parse_materials(DEFAULT_MATERIALS).unwrap(),
                config: Config::default(),
                request: None,
            }
        }

        fn frame(&mut self, cursor: [f32; 2], pressed: bool) {
            let input = brick_ui::Input {
                cursor,
                pressed,
                ..brick_ui::Input::default()
            };
            self.ui.begin(input, SIZE, 1.0, 0.02);
            let request =
                self.editor
                    .show(&mut self.ui, &mut self.config, &self.world, &self.renderer);
            self.request = request.or(self.request);
            let view = (&self.config, Scale::default());
            self.editor.play(&mut self.renderer, view, 0.02);
        }

        fn click(&mut self, at: [f32; 2]) {
            self.frame(at, false);
            self.frame(at, true);
            self.frame(at, false);
        }

        /// Clicks until something happens, along a line from some way below the top of a panel to its end, a share of
        /// the width away from its left edge. Finds a control without knowing where it is.
        fn click_until(
            &mut self,
            panel: usize,
            from: f32,
            share: f32,
            done: impl Fn(&Editor) -> bool,
        ) {
            self.frame([0.0; 2], false);
            let area = self.editor.panels[panel];
            let mut y = area.y + from;
            while y < area.y + area.height {
                let before = self.editor.effect().clone();
                self.click([area.x + area.width * share, y]);
                if done(&self.editor) {
                    return;
                }
                // What was hit on the way there is not what this is about.
                while *self.editor.effect() != before && !self.editor.drafts[0].before.is_empty() {
                    self.editor.undo(false);
                }
                y += 11.0;
            }
            panic!("nothing did it");
        }
    }

    fn rate(editor: &Editor) -> f32 {
        editor.effect().layers[0].numbers.per_second
    }

    #[test]
    fn a_drag_is_one_change_that_can_be_undone() {
        let _pool = AutoreleasePool::new();
        let mut desk = Desk::new();
        desk.click_until(1, 70.0, 0.6, |editor| rate(editor) != 100.0);
        desk.editor.undo(false);
        assert_eq!(rate(&desk.editor), 100.0);
        assert!(!desk.editor.drafts[0].is_changed());
        desk.editor.undo(true);
        assert_ne!(rate(&desk.editor), 100.0);
        assert!(desk.editor.drafts[0].is_changed());
        // The game shows it at once.
        desk.frame([0.0; 2], false);
        let shown = &desk.renderer.effects()[0].layers[0].numbers;
        assert_eq!(shown.per_second, rate(&desk.editor));

        // Many frames of a drag are one step back.
        let mut desk = Desk::new();
        desk.frame([0.0; 2], false);
        let old = desk.editor.effect().clone();
        for i in 1..=5 {
            let mut effect = desk.editor.effect().clone();
            let before = effect.clone();
            effect.layers[0].numbers.speed = i as f32;
            desk.editor.drafts[0].effect = effect;
            desk.editor.note_change(before, i < 5);
        }
        desk.editor.undo(false);
        assert_eq!(*desk.editor.effect(), old);
    }

    #[test]
    fn effects_are_chosen_made_and_named() {
        let _pool = AutoreleasePool::new();
        let mut desk = Desk::new();
        desk.click_until(0, 70.0, 0.4, |editor| editor.effect().name == "two");
        desk.click_until(0, 70.0, 0.25, |editor| editor.drafts.len() == 3);
        assert!(desk.editor.is_typing(), "a new one wants a name");
        let mut input = Input::default();
        input.add_typed(&"\u{7f}".repeat(10));
        input.add_typed("9Mein Blitz-1!");
        input.set_key(key::RETURN, true);
        desk.editor.update(&input, [0.0; 2]);
        assert_eq!(desk.editor.effect().name, "mein_blitz_1");
        assert!(!desk.editor.is_typing());
        // What it is named and made of can be read back.
        let written = desk.editor.effect().write();
        assert_eq!(
            &Effect::parse("mein_blitz_1", &written).unwrap(),
            desk.editor.effect()
        );

        // The name of another one is not taken away.
        desk.editor.typing = Some(Typing::Effect);
        let mut input = Input::default();
        input.add_typed(&"\u{7f}".repeat(20));
        input.add_typed("one");
        desk.editor.update(&input, [0.0; 2]);
        assert!(desk.editor.step_back());
        assert_eq!(desk.editor.effect().name, "one_2");
        desk.click_until(1, 70.0, 0.25, |editor| {
            !editor.note.is_empty() || editor.typing.is_none()
        });
    }

    #[test]
    fn layers_that_go_away_take_what_leads_to_them() {
        let _pool = AutoreleasePool::new();
        let thens = |effect: &Effect| -> Vec<Option<usize>> {
            effect.layers.iter().map(|layer| layer.then).collect()
        };
        let mut desk = Desk::new();
        // On the way there, this also chooses each of the layers, and the last one stays chosen.
        desk.click_until(0, LAYERS, 0.85, |editor| editor.effect().layers.len() == 2);
        assert_eq!(thens(desk.editor.effect()), [Some(1), None]);
        desk.editor.undo(false);
        assert_eq!(thens(desk.editor.effect()), [Some(1), Some(2), None]);
        for (place, left) in [(0, [Some(1), None]), (1, [None, None])] {
            let mut effect = effect("one");
            remove_layer(&mut effect.layers, place);
            assert_eq!(thens(&effect), left);
        }
        // And one that is now in the air can no longer be reached.
        let mut effect = desk.editor.effect().clone();
        effect.layers[2].numbers.from = 0.0;
        tidy(&mut effect);
        assert_eq!(
            (effect.layers[1].then, effect.layers[2].colors.len()),
            (None, 1)
        );
        assert!(Effect::parse("one", &effect.write()).is_ok());
    }

    #[test]
    fn hidden_layers_are_only_hidden_in_the_editor() {
        let _pool = AutoreleasePool::new();
        let mut desk = Desk::new();
        desk.editor.open(
            [0.0; 3],
            &desk.editor.camera(1.0, Scale::default()),
            &desk.config,
        );
        desk.frame([0.0; 2], false);
        desk.editor.hidden[0] = true;
        desk.editor.is_new = true;
        desk.frame([0.0; 2], false);
        assert_eq!(desk.renderer.effects()[0].layers[0].numbers.per_second, 0.0);
        desk.config.time = 3.0;
        assert!(
            desk.editor
                .close(&mut desk.renderer, &mut desk.config)
                .is_some()
        );
        assert_eq!(desk.renderer.effects(), [effect("one"), effect("two")]);
        assert_eq!(desk.config.time, Config::default().time);
    }

    #[test]
    fn files_do_not_replace_what_was_changed_here() {
        let mut editor = Editor::new(vec![effect("one"), effect("two")]);
        editor.drafts[0].effect.layers[0].numbers.speed = 5.0;
        let mut files = vec![effect("one"), effect("two"), effect("three")];
        for file in &mut files {
            file.layers[0].numbers.speed = 9.0;
        }
        let now = editor.take_files(files);
        let speeds: Vec<_> = now.iter().map(|e| e.layers[0].numbers.speed).collect();
        assert_eq!(speeds, [5.0, 9.0, 9.0]);
        assert!(editor.drafts[0].is_changed() && !editor.drafts[1].is_changed());
    }

    #[test]
    fn every_number_has_its_place() {
        for number in NUMBERS {
            let count = BLOCKS
                .iter()
                .filter(|(_, _, keys)| keys.contains(&number.key));
            assert_eq!(count.count(), 1, "{}", number.key);
        }
    }

    #[test]
    fn colors_survive_being_taken_apart() {
        for color in [
            [1.0, 0.5, 0.0],
            [0.2, 0.3, 0.9],
            [0.4, 0.4, 0.4],
            [0.0; 3],
            [0.9, 0.1, 0.8],
        ] {
            let back = color_of(hue_of(color));
            assert!(
                (0..3).all(|i| (back[i] - color[i]).abs() < 1e-5),
                "{color:?} {back:?}"
            );
        }
    }

    #[test]
    fn numbers_and_names_are_readable() {
        assert_eq!(
            [0, 7, 999, 1000, 655_360, 1_048_576].map(thousands),
            ["0", "7", "999", "1.000", "655.360", "1.048.576"]
        );
        let taken = ["fire".to_string(), "fire_2".into()];
        assert_eq!(free_name("fire", "x", &taken), "fire_3");
        assert_eq!(free_name("fire_2", "x", &taken), "fire_3");
        assert_eq!(free_name("", "x", &taken), "x");
    }
}
