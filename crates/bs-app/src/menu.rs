//! The settings menu: which settings there are to see, and in what order.

use bs_core::{Config, config::SETTINGS, config::SWITCH, config::Setting};
use bs_ui::{Rect, Slider, Ui};

const WIDTH: f32 = 400.0;
const MARGIN: f32 = 14.0;

/// Settings by key, under their headings.
const SECTIONS: &[(&str, &[&str])] = &[
    ("Himmel", &["time", "time_speed", "storm", "haze"]),
    ("Licht", &["sun", "sky", "glow"]),
    ("Bild", &["exposure", "warmth", "saturation"]),
    (
        "Grafik",
        &[
            "lighting",
            "shadows",
            "render_scale",
            "upscaler",
            "lod",
            "view",
            "vsync",
        ],
    ),
    ("Steuerung und Anzeige", &["fov", "speed", "ui_scale"]),
];

/// Shows the menu at the right edge of a window of the given size.
pub fn show(ui: &mut Ui, config: &mut Config, (width, height): (f32, f32)) {
    let panel_width = WIDTH.min(width - 2.0 * MARGIN);
    let area = Rect::new(
        width - panel_width - MARGIN,
        MARGIN,
        panel_width,
        height - 2.0 * MARGIN,
    );
    let defaults = Config::default();
    ui.panel("Einstellungen", "Rechtsklick: Standardwert", area, |ui| {
        for (title, keys) in SECTIONS {
            ui.heading(title);
            for setting in keys.iter().filter_map(|key| find(key)) {
                control(ui, setting, config, setting.get(&defaults));
            }
        }
    });
}

fn find(key: &str) -> Option<&'static Setting> {
    SETTINGS.iter().find(|setting| setting.key == key)
}

/// Picks the kind of control that suits a setting.
fn control(ui: &mut Ui, setting: &Setting, config: &mut Config, default: f32) {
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
