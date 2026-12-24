//! The screens around the game: main menu, pause, the player's settings, and loading.

use crate::icons;
use crate::menu::{control, find};
use brick_core::Config;
use brick_ui::{Align, Color, Entry, Fill, Picture, Rect, Style, Ui, theme};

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

const MENU_WIDTH: f32 = 270.0;
const SETTINGS_SIZE: (f32, f32) = (620.0, 620.0);
/// Size of the blocks that the game's name is made of.
const LOGO_BLOCK: f32 = 10.5;

/// Shows a screen in a window of the given size. `place` says where and when the player is.
pub fn show(
    ui: &mut Ui,
    screen: &mut Screen,
    config: &mut Config,
    size: (f32, f32),
    place: &str,
) -> Option<Choice> {
    match screen {
        Screen::Game | Screen::Map => None,
        Screen::Title => {
            let bottom = logo(ui, size.0 * 0.5, size.1 * 0.17);
            signpost(
                ui,
                size,
                bottom + 42.0,
                &[
                    ("Spielen", icons::PLAY, Choice::Play),
                    ("Neue Welt", icons::GLOBE, Choice::NewWorld),
                    ("Einstellungen", icons::GEAR, Choice::OpenSettings),
                    ("Beenden", icons::CROSS, Choice::Quit),
                ],
            )
        }
        Screen::Pause => {
            shade(ui, size, 0.35);
            let (middle, top) = (size.0 * 0.5, size.1 * 0.22);
            let painter = &mut ui.painter;
            let at = [middle, top];
            painter.text("Pause", at, Style::Huge, Align::Center, theme::TEXT);
            let below = [middle, top + 30.0];
            painter.text(place, below, Style::Body, Align::Center, theme::TEXT);
            signpost(
                ui,
                size,
                top + 60.0,
                &[
                    ("Weiterspielen", icons::PLAY, Choice::Play),
                    ("Einstellungen", icons::GEAR, Choice::OpenSettings),
                    ("Zum Hauptmenü", icons::HOUSE, Choice::GoToTitle),
                    ("Beenden", icons::CROSS, Choice::Quit),
                ],
            )
        }
        // Does not darken the world, so that one sees what a setting does.
        Screen::Settings { page, .. } => settings(ui, page, config, size),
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
        SETTINGS_SIZE.1.min(height - 60.0),
    );
    let area = Rect::new(
        (width - panel.0) * 0.5,
        (height - panel.1) * 0.5 + 10.0,
        panel.0,
        panel.1,
    );
    let defaults = Config::default();
    let (mut choice, mut is_done) = (None, false);
    let contents = |ui: &mut Ui| {
        let names: [_; 4] = std::array::from_fn(|i| (PAGES[i].0, PICTURES[i]));
        ui.tabs(&names, page);
        ui.space(6.0);
        if *page == 0 {
            ui.heading("Qualität");
            choose_quality(ui, config);
            ui.heading("Im Einzelnen");
        }
        for setting in PAGES[*page].1.iter().filter_map(|key| find(key)) {
            control(ui, setting, config, setting.get(&defaults));
        }
        match page {
            0 => {
                ui.space(4.0);
                if ui
                    .buttons(&[("Vollbild an oder aus", icons::CORNERS)])
                    .is_some()
                {
                    choice = Some(Choice::ToggleFullScreen);
                }
            }
            3 => {
                ui.heading("Tasten");
                for (key, action) in KEYS {
                    ui.key_line(action, key);
                }
            }
            _ => {}
        }
    };
    let hint = "Rechtsklick: Standardwert";
    ui.panel_with_foot("Einstellungen", hint, area, contents, 58.0, |ui| {
        ui.space(6.0);
        is_done = ui.button(("Fertig", icons::CHECK));
    });
    if is_done {
        choice = Some(Choice::CloseSettings);
    }
    choice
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
    let names = ["Niedrig", "Mittel", "Hoch", "Ultra", "Eigene"];
    ui.options(&names, &mut level);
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

/// A signpost in the middle, starting at some height.
fn signpost(
    ui: &mut Ui,
    (width, height): (f32, f32),
    top: f32,
    entries: &[(&str, Picture, Choice)],
) -> Option<Choice> {
    let area = Rect::new((width - MENU_WIDTH) * 0.5, top, MENU_WIDTH, height - top);
    let boards: Vec<Entry> = entries
        .iter()
        .map(|(label, picture, choice)| Entry {
            label,
            picture: *picture,
            is_back: matches!(choice, Choice::Quit | Choice::GoToTitle),
        })
        .collect();
    let chosen = ui.signpost(area, height, &boards);
    chosen.map(|i| entries[i].2)
}

/// What covers the world until it is there. `progress` and `opacity` go from 0 to 1.
pub fn show_loading(ui: &mut Ui, size: (f32, f32), progress: Option<f32>, opacity: f32) {
    if opacity <= 0.0 {
        return;
    }
    let ground = ui.theme.sunk.color.map(|c| c * 0.6);
    shade_with(ui, size, ground, opacity);
    let Some(progress) = progress else { return };
    let faded = |color: Color| [color[0], color[1], color[2], color[3] * opacity];
    // The land grows from one side of the window to the other, voxel by voxel.
    let share = progress.clamp(0.0, 1.0);
    let beyond = 4.0 * theme::VOXEL;
    let whole = size.0 + 2.0 * beyond;
    let width = (whole * share / theme::VOXEL).round() * theme::VOXEL;
    let y = size.1 * 0.56;
    if width > 0.0 {
        ui.land(Rect::new(-beyond, y, width, 108.0), opacity);
    }
    let painter = &mut ui.painter;
    let mut line = |text: &str, y: f32, style: Style, color: Color| {
        let at = [size.0 * 0.5, y];
        painter.text(text, at, style, Align::Center, faded(color));
    };
    line("Welt wird geladen", y - 108.0, Style::Title, theme::TEXT);
    let percent = format!("{:.0} %", share * 100.0);
    line(&percent, y - 82.0, Style::Body, theme::TEXT_DIM);
}

fn shade(ui: &mut Ui, size: (f32, f32), opacity: f32) {
    let ground = ui.theme.sunk.color.map(|c| c * 0.5);
    shade_with(ui, size, ground, opacity);
}

fn shade_with(ui: &mut Ui, (width, height): (f32, f32), color: Color, opacity: f32) {
    let fill = Fill {
        color: [color[0], color[1], color[2], opacity],
        ..Fill::default()
    };
    ui.painter.rect(Rect::new(0.0, 0.0, width, height), fill);
}

/// The game's name, with one word that glows. `x` is its middle. Returns where it ends.
fn logo(ui: &mut Ui, x: f32, y: f32) -> f32 {
    // Not wider than the window.
    let block = LOGO_BLOCK.min(x * 2.0 / 90.0);
    let stone = ui.theme.stone;
    let words = [("BRICK", stone), ("STORM", ui.theme.accent)];
    let widths = words.map(|(word, _)| ui.width_of_blocks(word, block));
    let mut left = x - (widths[0] + widths[1] + block) * 0.5;
    for ((word, color), width) in words.into_iter().zip(widths) {
        ui.blocks_of_text(word, [left, y], block, color);
        left += width + block;
    }
    y + 8.0 * block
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
