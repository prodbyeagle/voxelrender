//! The debug menu, with every setting: which settings there are to see, and in what order.

use crate::presets::Preset;
use crate::sound;
use brick_core::{Config, config::SETTINGS, config::SWITCH, config::Setting};
use brick_gen::Biome;
use brick_ui::{Rect, Slider, Ui};

const WIDTH: f32 = 400.0;
const MARGIN: f32 = 14.0;
const BIOMES_PER_ROW: usize = 4;
const PRESETS_PER_ROW: usize = 4;

/// Settings by key, under their headings.
pub const SECTIONS: &[(&str, &[&str])] = &[
    (
        "Spieler",
        &[
            "player_height",
            "player_pace",
            "player_jump",
            "player_gravity",
            "speed",
            "fov",
        ],
    ),
    (
        "Welt",
        &[
            "voxel_size",
            "mountains",
            "hills",
            "caves",
            "trees",
            "plants",
            "biome_size",
        ],
    ),
    (
        "Himmel",
        &[
            "time",
            "time_speed",
            "sun_angle",
            "storm",
            "wind",
            "clouds",
            "haze",
            "fog",
        ],
    ),
    ("Licht", &["sun", "sky", "glow", "sun_size"]),
    (
        "Bild",
        &[
            "mood",
            "exposure",
            "warmth",
            "saturation",
            "bloom",
            "sharpness",
            "vignette",
            "fringes",
            "grain",
        ],
    ),
    (
        "Grafik",
        &[
            "lighting",
            "shadows",
            "render_scale",
            "antialiasing",
            "lod",
            "view",
            "vsync",
            "max_fps",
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
    ("Steuerung", &["mouse_speed", "mouse_inverted"]),
    ("Anzeige", &["debug_view", "ui_scale"]),
];

/// Something to do that is more than changing a setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    ResetSettings,
    GoToStart,
    /// By its number in the list of biomes.
    GoToBiome(usize),
    NewWorld,
    /// By its number in the list of presets.
    ApplyPreset(usize),
    SavePreset,
}

/// Shows the menu at the right edge of a window of the given size.
pub fn show(
    ui: &mut Ui,
    config: &mut Config,
    (flying, sound): (&mut bool, &mut sound::Debug),
    (biomes, presets): (&[Biome], [&[Preset]; 2]),
    (width, height): (f32, f32),
) -> Option<Action> {
    let panel_width = WIDTH.min(width - 2.0 * MARGIN);
    let area = Rect::new(
        width - panel_width - MARGIN,
        MARGIN,
        panel_width,
        height - 2.0 * MARGIN,
    );
    let defaults = Config::default();
    let mut action = None;
    ui.panel("Debug", "Rechtsklick: Standardwert", area, |ui| {
        let actions = [Action::GoToStart, Action::NewWorld, Action::ResetSettings];
        let clicked = ui.buttons(&["Zum Start", "Neue Welt", "Alles auf Standard"]);
        action = clicked.map(|i| actions[i]);
        ui.switch("Fliegen (G)", flying, false);
        ui.heading("Zum Biom reisen");
        let names: Vec<&str> = biomes.iter().map(|biome| biome.name.as_str()).collect();
        for (row, names) in names.chunks(BIOMES_PER_ROW).enumerate() {
            if let Some(i) = ui.buttons(names) {
                action = Some(Action::GoToBiome(row * BIOMES_PER_ROW + i));
            }
        }
        let mut first = 0;
        let same_group = |a: &Preset, b: &Preset| a.group == b.group;
        for group in presets.iter().flat_map(|list| list.chunk_by(same_group)) {
            ui.heading(&format!("Presets: {}", group[0].group));
            for row in group.chunks(PRESETS_PER_ROW) {
                let names: Vec<&str> = row.iter().map(|preset| preset.name.as_str()).collect();
                if let Some(i) = ui.buttons(&names) {
                    action = Some(Action::ApplyPreset(first + i));
                }
                first += row.len();
            }
        }
        if ui
            .buttons(&["Aktuelle Einstellungen als Preset speichern"])
            .is_some()
        {
            action = Some(Action::SavePreset);
        }
        for (title, keys) in SECTIONS {
            ui.heading(title);
            for setting in keys.iter().filter_map(|key| find(key)) {
                control(ui, setting, config, setting.get(&defaults));
            }
        }
        ui.heading("Ton testen");
        sound::show_controls(ui, sound);
    });
    action
}

pub fn find(key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|setting| setting.key == key)
}

/// Picks the kind of control that suits a setting.
pub fn control(ui: &mut Ui, setting: &Setting, config: &mut Config, default: f32) {
    let mut value = setting.get(config);
    if setting.names == SWITCH {
        let mut on = value > 0.0;
        ui.switch(setting.label, &mut on, default > 0.0);
        value = f32::from(on);
    } else if !setting.names.is_empty() && setting.min == 0.0 {
        let mut chosen = value as usize;
        ui.choice(setting.label, setting.names, &mut chosen, default as usize);
        value = chosen as f32;
    } else {
        let slider = Slider {
            label: setting.label,
            text: &setting.display(config),
            range: (setting.min, setting.max),
            step: setting.step,
            default,
        };
        ui.slider(&slider, &mut value);
    }
    // Leave values alone that are between steps, like a running clock.
    if value != setting.get(config) {
        setting.set(config, value);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_with_a_label_is_shown_once() {
        let shown: Vec<_> = SECTIONS.iter().flat_map(|(_, keys)| *keys).collect();
        assert!(shown.iter().all(|key| find(key).is_some()), "unknown key");
        for setting in SETTINGS {
            let count = shown.iter().filter(|key| **key == &setting.key).count();
            let expected = usize::from(!setting.label.is_empty());
            assert_eq!(count, expected, "{}", setting.key);
        }
    }
}
