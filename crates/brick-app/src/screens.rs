//! The screens around the game: main menu, pause, the player's settings, and loading.

use crate::menu::{VOLUMES, control, find};
use brick_core::Config;
use brick_ui::theme::PX;
use brick_ui::{
    Anchor, Badge, Bricks, Button, Card, Choice as Options, Fill, Group, Heading, Item, Key,
    Pattern, Rect, Scroll, Size, Space, Text, Ui, View, faded, theme,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Screen {
    Title,
    Pause,
    /// `from_title` is where to go back to.
    Settings {
        page: usize,
        from_title: bool,
    },
    /// All worlds, with the number of the one that was picked.
    Worlds {
        picked: usize,
        /// Whether the player is asked if it shall really be deleted.
        is_deleting: bool,
    },
    /// See `map`.
    Map,
    /// See `editor`.
    Editor,
    /// Everything that the interface is made of, to look at and to try out.
    Components,
    Game,
}

/// What the player chose to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Play,
    NewWorld,
    OpenWorlds,
    /// By their number in the list.
    PlayWorld(usize),
    DeleteWorld(usize),
    OpenSettings,
    CloseSettings,
    ToggleFullScreen,
    GoToTitle,
    Quit,
}

const PAGES: [&str; 4] = ["Grafik", "Bild", "Ton", "Steuerung"];

/// The settings of each page by key, in groups.
const GROUPS: [&[(&str, &[&str])]; PAGES.len()] = [
    &[
        (
            "Bildqualität",
            &[
                "render_scale",
                "antialiasing",
                "lighting",
                "shadows",
                "bloom",
            ],
        ),
        ("Sichtweite", &["view", "lod"]),
        ("Bildrate", &["max_fps", "vsync"]),
    ],
    &[
        ("Farben", &["exposure", "saturation", "warmth", "mood"]),
        ("Luft", &["haze", "fog", "clouds"]),
        (
            "Kamera",
            &[
                "sharpness",
                "motion_blur",
                "vignette",
                "fringes",
                "grain",
                "grain_still",
            ],
        ),
    ],
    &[("Lautstärke", VOLUMES)],
    &[
        (
            "Blick",
            &["mouse_speed", "mouse_inverted", "camera_lag", "fov"],
        ),
        ("Anzeige", &["ui_dark", "ui_scale", "map_mode"]),
    ],
];
const KEYS: [(&str, &str); 12] = [
    ("W A S D", "Laufen"),
    ("Leertaste", "Springen"),
    ("Umschalt", "Sprinten"),
    ("C", "Schleichen"),
    ("R halten", "Zoomen"),
    ("G", "Fliegen an und aus"),
    ("M", "Karte"),
    ("N", "Wegpunkt, wo du stehst"),
    ("F", "Vollbild"),
    ("H", "Anzeige der Bildrate"),
    ("P", "Bild speichern"),
    ("Tab", "Debug-Menü"),
];

/// Settings that make up a level of quality.
const QUALITY: [(&str, &[(&str, f32)]); 4] = [
    (
        "Niedrig",
        &[
            ("render_scale", 0.5),
            ("antialiasing", 2.0),
            ("lighting", 2.0),
            ("shadows", 1.0),
            ("view", 8.0),
            ("lod", 0.6),
            ("bloom", 0.0),
        ],
    ),
    (
        "Mittel",
        &[
            ("render_scale", 0.75),
            ("antialiasing", 2.0),
            ("lighting", 1.0),
            ("shadows", 1.0),
            ("view", 10.0),
            ("lod", 0.8),
            ("bloom", 1.0),
        ],
    ),
    (
        "Hoch",
        &[
            ("render_scale", 1.0),
            ("antialiasing", 2.0),
            ("lighting", 0.0),
            ("shadows", 1.0),
            ("view", 10.0),
            ("lod", 1.0),
            ("bloom", 1.0),
        ],
    ),
    (
        "Ultra",
        &[
            ("render_scale", 1.4),
            ("antialiasing", 2.0),
            ("lighting", 0.0),
            ("shadows", 1.0),
            ("view", 10.0),
            ("lod", 1.0),
            ("bloom", 1.0),
        ],
    ),
];

/// Between the edge of the window and what is on the title screen.
const ASIDE: f32 = 40.0 * PX;
const MENU_WIDTH: f32 = 220.0 * PX;
const SETTINGS: (f32, f32) = (372.0 * PX, 480.0 * PX);

/// The colors of menus that the player chose.
pub fn look(config: &Config) -> theme::Look {
    if config.ui_dark > 0.0 {
        theme::NIGHT
    } else {
        theme::DAY
    }
}

/// A world in the list.
pub struct Listed {
    pub name: String,
    /// Of its folder. Tells worlds with the same name apart.
    pub folder: String,
    /// Whether it is behind the menu.
    pub is_open: bool,
}

/// Shows a screen. `place` says where and when the player is.
pub fn show(
    ui: &mut Ui,
    screen: &mut Screen,
    config: &mut Config,
    (place, worlds): (&str, &[Listed]),
) -> Option<Choice> {
    match screen {
        Screen::Game | Screen::Map | Screen::Editor | Screen::Components => None,
        Screen::Title => title(ui, place),
        Screen::Pause => pause(ui, place),
        Screen::Worlds {
            picked,
            is_deleting,
        } => show_worlds(ui, worlds, picked, is_deleting),
        // At the side, so that one sees what a setting does.
        Screen::Settings { page, .. } => settings(ui, page, config),
    }
}

fn title(ui: &mut Ui, place: &str) -> Option<Choice> {
    shade(ui);
    let mut choice = None;
    let screen = View::column().gap(20.0 * PX).anchor(Anchor::Left, ASIDE);
    screen.show(ui, |ui| {
        logo().show(ui);
        choice = menu(
            ui,
            &[
                ("Spielen", Choice::Play),
                ("Neue Welt", Choice::NewWorld),
                ("Welten", Choice::OpenWorlds),
                ("Einstellungen", Choice::OpenSettings),
                ("Beenden", Choice::Quit),
            ],
        );
    });
    let corner = View::row().anchor(Anchor::BottomRight, theme::MARGIN);
    corner.show(ui, |ui| Badge::new(place).show(ui));
    choice
}

/// Darkens the world at the left, where the menu is.
fn shade(ui: &mut Ui) {
    let [width, height] = ui.size();
    let reach = (2.2 * (ASIDE + MENU_WIDTH)).min(width);
    let shade = Fill {
        pattern: Pattern::Fading,
        ..Fill::plain(faded(theme::INK, 0.86))
    };
    ui.painter.rect(Rect::new(0.0, 0.0, reach, height), shade);
}

fn logo() -> Bricks<'static> {
    Bricks::new("BRICKSTORM").side(4.0 * PX)
}

/// Things to do below each other. Returns the one that was chosen.
fn menu(ui: &mut Ui, entries: &[(&'static str, Choice)]) -> Option<Choice> {
    /// Windows lower than this, in points, have no room for large text.
    const LOW: f32 = 260.0 * PX;
    let is_low = ui.size()[1] < LOW;
    let mut choice = None;
    let list = View::column().width(MENU_WIDTH).gap(0.0);
    list.show(ui, |ui| {
        for (label, wanted) in entries {
            let button = Button::new(*label).quiet();
            let button = if is_low { button } else { button.large() };
            if button.show(ui) {
                choice = Some(*wanted);
            }
        }
    });
    choice
}

fn pause(ui: &mut Ui, place: &str) -> Option<Choice> {
    shade(ui);
    let mut choice = None;
    let screen = View::column().anchor(Anchor::Left, ASIDE);
    screen.show(ui, |ui| {
        Text::new("Pause").size(Size::Huge).show(ui);
        Text::new(place).dim().show(ui);
        Space::show(12.0 * PX, ui);
        choice = menu(
            ui,
            &[
                ("Weiterspielen", Choice::Play),
                ("Einstellungen", Choice::OpenSettings),
                ("Zum Hauptmenü", Choice::GoToTitle),
                ("Beenden", Choice::Quit),
            ],
        );
    });
    choice
}

fn show_worlds(
    ui: &mut Ui,
    worlds: &[Listed],
    picked: &mut usize,
    is_deleting: &mut bool,
) -> Option<Choice> {
    let [width, height] = ui.size();
    let room = 2.0 * theme::MARGIN;
    let mut choice = None;
    Card::new("Welten")
        .width(SETTINGS.0.min(width - room))
        .height(SETTINGS.1.min(height - room))
        .anchor(Anchor::Left, theme::MARGIN)
        .show(ui, |ui| {
            Scroll::new().name("Welten").show(ui, |ui| {
                if worlds.is_empty() {
                    Text::new("Mit Startoptionen wird nichts gespeichert.")
                        .dim()
                        .wrap()
                        .show(ui);
                }
                Group::new("").show(ui, |ui| {
                    for (i, world) in worlds.iter().enumerate() {
                        let item = Item::new(&world.name).detail(&*world.folder);
                        if item.chosen(i == *picked).show(ui) {
                            (*picked, *is_deleting) = (i, false);
                        }
                    }
                });
            });
            let world = worlds.get(*picked);
            if let Some(world) = world.filter(|_| *is_deleting) {
                Text::new(format!("{} für immer löschen?", world.name))
                    .wrap()
                    .show(ui);
                View::grid(2).show(ui, |ui| {
                    if Button::new("Behalten").show(ui) {
                        *is_deleting = false;
                    }
                    if Button::new("Löschen").danger().show(ui) {
                        *is_deleting = false;
                        choice = Some(Choice::DeleteWorld(*picked));
                    }
                });
                return;
            }
            View::grid(3).show(ui, |ui| {
                if Button::new("Zurück").show(ui) {
                    choice = Some(Choice::GoToTitle);
                }
                if Button::new("Löschen").disabled(world.is_none()).show(ui) {
                    *is_deleting = true;
                }
                let play = Button::new("Spielen").primary().disabled(world.is_none());
                if play.show(ui) {
                    choice = Some(match world {
                        Some(world) if world.is_open => Choice::Play,
                        _ => Choice::PlayWorld(*picked),
                    });
                }
            });
        });
    choice
}

fn settings(ui: &mut Ui, page: &mut usize, config: &mut Config) -> Option<Choice> {
    let [width, height] = ui.size();
    let room = 2.0 * theme::MARGIN;
    let defaults = Config::default();
    let mut choice = None;
    let shown = *page;
    Card::new("Einstellungen")
        .hint("Rechtsklick: Standardwert")
        .tabs(&PAGES, page)
        .width(SETTINGS.0.min(width - room))
        .height(SETTINGS.1.min(height - room))
        .anchor(Anchor::Left, theme::MARGIN)
        .show(ui, |ui| {
            Scroll::new().name(PAGES[shown]).show(ui, |ui| {
                if shown == 0 {
                    Heading::new("Voreinstellung").show(ui);
                    choose_quality(ui, config);
                }
                for (title, keys) in GROUPS[shown] {
                    Group::new(title).show(ui, |ui| {
                        for setting in keys.iter().filter_map(|key| find(key)) {
                            control(ui, setting, config, setting.get(&defaults));
                        }
                    });
                }
                if shown == PAGES.len() - 1 {
                    show_keys(ui);
                }
            });
            View::grid(2).show(ui, |ui| {
                if Button::new("Vollbild").show(ui) {
                    choice = Some(Choice::ToggleFullScreen);
                }
                if Button::new("Fertig").primary().show(ui) {
                    choice = Some(Choice::CloseSettings);
                }
            });
        });
    choice
}

fn show_keys(ui: &mut Ui) {
    Group::new("Tasten").show(ui, |ui| {
        for (key, action) in KEYS {
            View::row().height(theme::ROW).show(ui, |ui| {
                Text::new(action).show(ui);
                Space::fill(ui);
                Key::new(key).show(ui);
            });
        }
    });
}

/// Which level of quality the settings are at. There is one more for all that are none of these.
fn choose_quality(ui: &mut Ui, config: &mut Config) {
    let is_at = |(_, values): &(_, &[(&str, f32)])| {
        let is_set =
            |(key, value): &(&str, f32)| find(key).is_some_and(|s| s.get(config) == *value);
        values.iter().all(is_set)
    };
    let before = QUALITY.iter().position(is_at).unwrap_or(QUALITY.len());
    let mut level = before;
    let mut names = QUALITY.map(|(name, _)| name).to_vec();
    names.push("Eigene");
    Options::new("", &names, &mut level).show(ui);
    if level != before && level < QUALITY.len() {
        set_quality(config, level);
    }
}

fn set_quality(config: &mut Config, level: usize) {
    for (key, value) in QUALITY[level].1 {
        if let Some(setting) = find(key) {
            setting.set(config, *value);
        }
    }
}

/// What covers the world until it is there. `progress` and `opacity` go from 0 to 1.
pub fn show_loading(ui: &mut Ui, progress: Option<f32>, opacity: f32) {
    if opacity <= 0.0 {
        return;
    }
    let [width, height] = ui.size();
    ui.faded(opacity, |ui| {
        let window = Rect::new(0.0, 0.0, width, height);
        ui.painter.rect(window, Fill::plain(theme::INK));
        let Some(progress) = progress else { return };
        let progress = progress.clamp(0.0, 1.0);
        let screen = View::column().gap(theme::WIDE_GAP);
        screen.anchor(Anchor::Center, 0.0).show(ui, |ui| {
            let logo = logo();
            let [wide, _] = logo.area(ui);
            logo.show(ui);
            Space::show(theme::WIDE_GAP, ui);
            let line = ui.reserve_area([wide, PX]);
            ui.painter.rect(line, Fill::plain(theme::STONE));
            let done = Rect {
                width: wide * progress,
                ..line
            };
            ui.painter.rect(done, Fill::plain(theme::BONE));
            View::row().width(wide).show(ui, |ui| {
                Text::new("Welt wird geladen")
                    .size(Size::Small)
                    .dim()
                    .show(ui);
                Space::fill(ui);
                let percent = format!("{:.0} %", progress * 100.0);
                Text::new(percent).size(Size::Small).dim().show(ui);
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_and_quality_levels_only_name_settings_that_exist() {
        let groups = GROUPS.iter().copied().flatten();
        let shown = groups.flat_map(|(_, keys)| *keys);
        let changed = QUALITY.iter().flat_map(|(_, values)| *values);
        for key in shown.chain(changed.map(|(key, _)| key)) {
            assert!(find(key).is_some(), "{key}");
        }
    }

    #[test]
    fn high_quality_is_the_default() {
        let mut config = Config::default();
        set_quality(&mut config, 0);
        assert_ne!(config, Config::default());
        set_quality(&mut config, 2);
        assert_eq!(config, Config::default());
    }
}
