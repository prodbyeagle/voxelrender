//! The screens around the game: main menu, pause, the player's settings, and loading.

use crate::icons;
use crate::menu::{VOLUMES, control, find};
use brick_core::Config;
use brick_ui::theme::PX;
use brick_ui::{
    Align, Anchor, Badge, Bricks, Button, Card, Choice as Options, Fill, Group, Heading, Key,
    Picture, Rect, Scroll, Size, Space, Text, Ui, View, theme,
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
    OpenSettings,
    CloseSettings,
    ToggleFullScreen,
    GoToTitle,
    Quit,
}

const PAGES: [(&str, Picture); 4] = [
    ("Grafik", icons::MONITOR),
    ("Bild", icons::CAMERA),
    ("Ton", icons::LOUDSPEAKER),
    ("Steuerung", icons::GAMEPAD),
];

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
const KEYS: [(&str, &str); 11] = [
    ("W A S D", "Laufen"),
    ("Leertaste", "Springen"),
    ("Umschalt", "Sprinten"),
    ("C", "Schleichen"),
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
const ASIDE: f32 = 32.0 * PX;
/// Of the menu and the name of the game: 29 bricks.
const MENU_WIDTH: f32 = 29.0 * 9.0 * PX;
const SETTINGS: (f32, f32) = (372.0 * PX, 470.0 * PX);

/// The colors of menus that the player chose.
pub fn look(config: &Config) -> theme::Look {
    if config.ui_dark > 0.0 {
        theme::NIGHT
    } else {
        theme::DAY
    }
}

/// Shows a screen. `place` says where and when the player is.
pub fn show(ui: &mut Ui, screen: &mut Screen, config: &mut Config, place: &str) -> Option<Choice> {
    match screen {
        Screen::Game | Screen::Map | Screen::Editor | Screen::Components => None,
        Screen::Title => title(ui, place),
        Screen::Pause => pause(ui, place),
        // At the side, so that one sees what a setting does.
        Screen::Settings { page, .. } => settings(ui, page, config),
    }
}

fn title(ui: &mut Ui, place: &str) -> Option<Choice> {
    /// Windows lower than this, in points, have no room for large buttons.
    const LOW: f32 = 300.0 * PX;
    let is_low = ui.size()[1] < LOW;
    let sized = |button: Button<'static>| if is_low { button } else { button.large() };
    let mut choice = None;
    let menu = View::column().width(MENU_WIDTH).gap(theme::GAP);
    let screen = View::column().gap(16.0 * PX).anchor(Anchor::Left, ASIDE);
    screen.show(ui, |ui| {
        logo(ui, 1.0);
        menu.show(ui, |ui| {
            let play = Button::new("Spielen").icon(icons::PLAY).primary();
            if sized(play).show(ui) {
                choice = Some(Choice::Play);
            }
            let new = Button::new("Neue Welt").icon(icons::GLOBE);
            if sized(new).show(ui) {
                choice = Some(Choice::NewWorld);
            }
            View::grid(2).show(ui, |ui| {
                if Button::new("Einstellungen").icon(icons::GEAR).show(ui) {
                    choice = Some(Choice::OpenSettings);
                }
                if Button::new("Beenden").icon(icons::CROSS).show(ui) {
                    choice = Some(Choice::Quit);
                }
            });
        });
    });
    let corner = View::row().anchor(Anchor::BottomRight, theme::MARGIN);
    corner.show(ui, |ui| Badge::new(place).show(ui));
    choice
}

/// The name of the game. The storm pulls at one half of it.
fn logo(ui: &mut Ui, storm: f32) {
    View::column().gap(5.0 * PX).fit().show(ui, |ui| {
        let first = Bricks::new("BRICK").color(theme::BRICK);
        first.width(MENU_WIDTH).show(ui);
        Bricks::new("STORM")
            .color(theme::GOLD)
            .storm(storm)
            .show(ui);
    });
}

fn pause(ui: &mut Ui, place: &str) -> Option<Choice> {
    let mut choice = None;
    let card = Card::new("Pause").width(MENU_WIDTH);
    card.anchor(Anchor::Left, ASIDE).show(ui, |ui| {
        Text::new(place).dim().align(Align::Center).show(ui);
        Space::show(theme::GAP, ui);
        for (label, icon, wanted) in [
            ("Weiterspielen", icons::PLAY, Choice::Play),
            ("Einstellungen", icons::GEAR, Choice::OpenSettings),
            ("Zum Hauptmenü", icons::HOUSE, Choice::GoToTitle),
            ("Beenden", icons::CROSS, Choice::Quit),
        ] {
            let mut button = Button::new(label).icon(icon);
            if wanted == Choice::Play {
                button = button.primary();
            }
            if button.show(ui) {
                choice = Some(wanted);
            }
        }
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
        .icon(icons::GEAR)
        .hint("Rechtsklick: Standardwert")
        .tabs(&PAGES, page)
        .width(SETTINGS.0.min(width - room))
        .height(SETTINGS.1.min(height - room))
        .anchor(Anchor::Left, theme::MARGIN)
        .show(ui, |ui| {
            Scroll::new().name(PAGES[shown].0).show(ui, |ui| {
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
                if Button::new("Vollbild").icon(icons::CORNERS).show(ui) {
                    choice = Some(Choice::ToggleFullScreen);
                }
                let done = Button::new("Fertig").icon(icons::CHECK).primary();
                if done.show(ui) {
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

/// What covers the world until it is there: a wall that is built brick by brick. `progress` and
/// `opacity` go from 0 to 1.
pub fn show_loading(ui: &mut Ui, progress: Option<f32>, opacity: f32) {
    /// Width and height of a brick of the wall.
    const BRICK: [f32; 2] = [18.0 * PX, 8.0 * PX];
    if opacity <= 0.0 {
        return;
    }
    let [width, height] = ui.size();
    let window = Rect::new(0.0, 0.0, width, height);
    ui.faded(opacity, |ui| {
        ui.painter.rect(window, Fill::plain(theme::rgb(0x10142A)));
        let Some(progress) = progress else { return };
        let mut wall = theme::WALL.fill;
        (wall.radius, wall.border_width) = (0.0, 0.0);
        let rows = (height / BRICK[1]).ceil();
        let columns = (width / BRICK[0]).ceil() + 1.0;
        let laid = (progress.clamp(0.0, 1.0) * rows * columns).floor();
        let (whole, rest) = ((laid / columns).floor(), laid % columns);
        let top = (rows - whole) * BRICK[1];
        // Every other row begins with half a brick.
        let aside = if (rows - whole - 1.0) % 2.0 == 1.0 {
            0.5
        } else {
            0.0
        };
        let last = Rect::new(0.0, top - BRICK[1], (rest - aside) * BRICK[0], BRICK[1]);
        for laid in [Rect::new(0.0, top, width, height), last] {
            ui.painter.set_clip(Some(laid));
            ui.painter.rect(window, wall);
        }
        ui.painter.set_clip(None);
        let screen = View::column().align(Align::Center).gap(theme::WIDE_GAP);
        screen.anchor(Anchor::Center, 0.0).show(ui, |ui| {
            logo(ui, 1.0);
            Space::show(theme::WIDE_GAP, ui);
            Text::new("Welt wird geladen").size(Size::Large).show(ui);
            let percent = format!("{:.0} %", progress * 100.0);
            Text::new(percent).bold().color(theme::GOLD).show(ui);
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
