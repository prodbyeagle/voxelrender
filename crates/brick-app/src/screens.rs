//! The screens around the game: main menu, pause, the player's settings, and loading.

use crate::icons;
use crate::menu::{control, find};
use brick_core::Config;
use brick_ui::{Align, Color, Fill, Picture, Rect, Style, Ui, theme};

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

/// A page of settings, by key.
const PAGES: [(&str, &[&str]); 4] = [
    (
        "Grafik",
        &[
            "render_scale",
            "antialiasing",
            "lighting",
            "shadows",
            "view",
            "lod",
            "max_fps",
            "vsync",
        ],
    ),
    (
        "Bild",
        &[
            "exposure",
            "saturation",
            "warmth",
            "mood",
            "haze",
            "fog",
            "clouds",
            "bloom",
            "sharpness",
            "vignette",
            "fringes",
            "grain",
            "grain_still",
            "motion_blur",
        ],
    ),
    (
        "Ton",
        &[
            "volume",
            "volume_world",
            "volume_water",
            "volume_body",
            "volume_menu",
            "sound_in_background",
        ],
    ),
    (
        "Steuerung",
        &[
            "mouse_speed",
            "mouse_inverted",
            "camera_lag",
            "fov",
            "map_mode",
            "ui_scale",
        ],
    ),
];

/// In the order of [`PAGES`].
const PICTURES: [Picture; PAGES.len()] = [
    icons::MONITOR,
    icons::CAMERA,
    icons::LOUDSPEAKER,
    icons::GAMEPAD,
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

const MENU_WIDTH: f32 = 300.0;
const SETTINGS_SIZE: (f32, f32) = (620.0, 600.0);
const DARK: Color = [0.035, 0.04, 0.06, 1.0];

/// Shows a screen in a window of the given size.
pub fn show(
    ui: &mut Ui,
    screen: &mut Screen,
    config: &mut Config,
    size: (f32, f32),
) -> Option<Choice> {
    match screen {
        Screen::Game | Screen::Map => None,
        Screen::Title => {
            shade(ui, size, 0.28);
            logo(ui, size.0 * 0.5, size.1 * 0.26);
            buttons(
                ui,
                size,
                size.1 * 0.42,
                &[
                    ("Spielen", &icons::PLAY, Choice::Play),
                    ("Neue Welt", &icons::GLOBE, Choice::NewWorld),
                    ("Einstellungen", &icons::GEAR, Choice::OpenSettings),
                    ("Beenden", &icons::CROSS, Choice::Quit),
                ],
            )
        }
        Screen::Pause => {
            shade(ui, size, 0.5);
            let middle = [size.0 * 0.5, size.1 * 0.30];
            let painter = &mut ui.painter;
            painter.text("Pause", middle, Style::Huge, Align::Center, theme::TEXT);
            buttons(
                ui,
                size,
                size.1 * 0.36,
                &[
                    ("Weiterspielen", &icons::PLAY, Choice::Play),
                    ("Einstellungen", &icons::GEAR, Choice::OpenSettings),
                    ("Zum Hauptmenü", &icons::HOUSE, Choice::GoToTitle),
                    ("Beenden", &icons::CROSS, Choice::Quit),
                ],
            )
        }
        // Barely darkens, so that one sees what a setting does.
        Screen::Settings { page, .. } => {
            shade(ui, size, 0.12);
            settings(ui, page, config, size)
        }
    }
}

fn settings(
    ui: &mut Ui,
    page: &mut usize,
    config: &mut Config,
    (width, height): (f32, f32),
) -> Option<Choice> {
    let panel = (
        SETTINGS_SIZE.0.min(width - 28.0),
        SETTINGS_SIZE.1.min(height - 28.0),
    );
    let area = Rect::new(
        (width - panel.0) * 0.5,
        (height - panel.1) * 0.5,
        panel.0,
        panel.1,
    );
    let defaults = Config::default();
    let mut choice = None;
    ui.panel("Einstellungen", "Rechtsklick: Standardwert", area, |ui| {
        let names: [_; 4] = std::array::from_fn(|i| (PAGES[i].0, &PICTURES[i]));
        ui.tabs(&names, page);
        ui.space(6.0);
        if *page == 0 {
            ui.heading("Qualität");
            if let Some(i) = ui.buttons(&QUALITY.map(|(name, _)| name)) {
                set_quality(config, i);
            }
            ui.heading("Im Einzelnen");
        }
        for setting in PAGES[*page].1.iter().filter_map(|key| find(key)) {
            control(ui, setting, config, setting.get(&defaults));
        }
        match page {
            0 => {
                if ui
                    .buttons(&[("Vollbild an oder aus", &icons::CORNERS)])
                    .is_some()
                {
                    choice = Some(Choice::ToggleFullScreen);
                }
            }
            3 => {
                ui.heading("Tasten");
                for (key, action) in KEYS {
                    ui.line(action, key);
                }
            }
            _ => {}
        }
        ui.space(8.0);
        if ui.button(("Fertig", &icons::CHECK)) {
            choice = Some(Choice::CloseSettings);
        }
    });
    choice
}

fn set_quality(config: &mut Config, level: usize) {
    for (key, value) in QUALITY[level].1 {
        if let Some(setting) = find(key) {
            setting.set(config, *value);
        }
    }
}

/// A column of large buttons in the middle, starting at some height.
fn buttons(
    ui: &mut Ui,
    (width, height): (f32, f32),
    top: f32,
    entries: &[(&str, &Picture, Choice)],
) -> Option<Choice> {
    let width = (width - MENU_WIDTH) * 0.5;
    let area = Rect::new(width, top, MENU_WIDTH, (height - top).max(0.0));
    let mut choice = None;
    ui.column(area, |ui| {
        for (label, picture, action) in entries {
            if ui.button((*label, *picture)) {
                choice = Some(*action);
            }
        }
    });
    choice
}

/// What covers the world until it is there. `progress` and `opacity` go from 0 to 1.
pub fn show_loading(ui: &mut Ui, size: (f32, f32), progress: Option<f32>, opacity: f32) {
    if opacity <= 0.0 {
        return;
    }
    shade_with(ui, size, DARK, opacity);
    let Some(progress) = progress else { return };
    let faded = |color: Color| [color[0], color[1], color[2], color[3] * opacity];
    let (middle, y) = (size.0 * 0.5, size.1 * 0.5);
    let painter = &mut ui.painter;
    let title = "Welt wird geladen";
    let color = faded(theme::TEXT);
    painter.text(
        title,
        [middle, y - 34.0],
        Style::Title,
        Align::Center,
        color,
    );
    let track = Rect::new(middle - 150.0, y - 6.0, 300.0, 12.0);
    // Lighter than usual, as it lies on black instead of a panel.
    let groove = Fill {
        color: theme::RAISED.color,
        ..theme::SUNK
    };
    painter.rect(track, groove.faded(opacity));
    let inside = track.inset(2.0 * theme::BLOCK);
    let filled = Rect {
        width: inside.width * progress.clamp(0.0, 1.0),
        ..inside
    };
    let fill = Fill {
        color: theme::ACCENT,
        ..Fill::default()
    };
    painter.rect(filled, fill.faded(opacity));
    let percent = format!("{:.0} %", progress * 100.0);
    let color = faded(theme::TEXT_DIM);
    painter.text(
        &percent,
        [middle, y + 28.0],
        Style::Small,
        Align::Center,
        color,
    );
}

fn shade(ui: &mut Ui, size: (f32, f32), opacity: f32) {
    shade_with(ui, size, DARK, opacity);
}

fn shade_with(ui: &mut Ui, (width, height): (f32, f32), color: Color, opacity: f32) {
    let fill = Fill {
        color: [color[0], color[1], color[2], opacity],
        ..Fill::default()
    };
    ui.painter.rect(Rect::new(0.0, 0.0, width, height), fill);
}

/// The game's name, with one word in the accent color.
fn logo(ui: &mut Ui, x: f32, y: f32) {
    let painter = &mut ui.painter;
    let (first, second) = ("BRICK", "STORM");
    let widths = [first, second].map(|word| painter.measure(word, Style::Logo));
    let second_at = widths[0] + Style::Logo.pixel();
    let left = x - (second_at + widths[1]) * 0.5;
    for (offset, colors) in [
        (4.0, [[0.0, 0.0, 0.0, 0.45]; 2]),
        (0.0, [theme::TEXT, theme::ACCENT]),
    ] {
        let at = [left, y + offset];
        painter.text(first, at, Style::Logo, Align::Left, colors[0]);
        let at = [left + second_at, y + offset];
        painter.text(second, at, Style::Logo, Align::Left, colors[1]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_and_quality_levels_only_name_settings_that_exist() {
        let shown = PAGES.iter().flat_map(|(_, keys)| *keys);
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
