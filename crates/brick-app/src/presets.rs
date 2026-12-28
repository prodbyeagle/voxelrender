//! Named sets of settings, to try things out quickly. They come from `assets/presets.cfg`, and from
//! a file of the player's own that the menu adds to.

use crate::icons;
use crate::menu::SECTIONS;
use brick_core::{Config, config::SETTINGS, error, files, warn};
use brick_ui::Picture;
use std::fmt::Write;
use std::path::Path;

pub const INCLUDED: &str = include_str!("../../../assets/presets.cfg");
const OWN_GROUP: &str = "Eigene";
/// Presets of this group are on the page about the land, all others on the first page.
pub const LAND_GROUP: &str = "Gelände";
/// The parts of the menu that presets of one's own keep.
const SAVED_SECTIONS: [&str; 11] = [
    "Welt",
    "Land",
    "Berge",
    "Hügel und Täler",
    "Wasser",
    "Seltsames Land",
    "Höhlen",
    "Himmel",
    "Licht",
    "Bild",
    "Grafik",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Preset {
    pub group: String,
    pub name: String,
    pub icon: Option<Picture>,
    /// `key = value` each.
    values: Vec<String>,
}

impl Preset {
    /// Every part of the menu that a preset touches starts from its defaults, so that the result
    /// does not depend on what was chosen before.
    pub fn apply(&self, config: &mut Config) {
        let defaults = Config::default();
        let touched = |keys: &[&str]| keys.iter().any(|key| self.keys().any(|k| k == *key));
        for (_, _, keys) in SECTIONS.iter().filter(|(_, _, keys)| touched(keys)) {
            for setting in SETTINGS.iter().filter(|s| keys.contains(&s.key)) {
                setting.set(config, setting.get(&defaults));
            }
        }
        for value in &self.values {
            let result = config.assign(value);
            result.expect("`parse` only keeps what can be assigned");
        }
    }

    fn keys(&self) -> impl Iterator<Item = &str> {
        let key = |line: &String| line.find('=').unwrap_or(line.len());
        self.values.iter().map(move |v| v[..key(v)].trim())
    }
}

/// Reads `[Group / Name]` headers, each followed by `key = value` lines, of which one may be the
/// name of an icon. `#` starts a comment.
pub fn parse(text: &str) -> Result<Vec<Preset>, String> {
    let mut presets: Vec<Preset> = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        let fail = |message: &str| format!("line {}: {message}", index + 1);
        if line.is_empty() {
            continue;
        }
        if let Some(title) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            let (group, name) = title
                .split_once('/')
                .ok_or_else(|| fail("expected `[Group / Name]`"))?;
            presets.push(Preset {
                group: group.trim().into(),
                name: name.trim().into(),
                icon: None,
                values: Vec::new(),
            });
            continue;
        }
        let preset = presets
            .last_mut()
            .ok_or_else(|| fail("expected `[Group / Name]` first"))?;
        // Settings come and go. Presets saved with older versions should still work.
        let (key, value) = line.split_once('=').unwrap_or((line, ""));
        let (key, value) = (key.trim(), value.trim());
        if key == "icon" {
            preset.icon = icons::by_name(value);
            if preset.icon.is_none() {
                warn!(
                    "presets, line {}: there is no icon `{value}` in this build",
                    index + 1
                );
            }
            continue;
        }
        if line.contains('=') && !SETTINGS.iter().any(|s| s.key == key) {
            warn!("presets, line {}: skipped unknown key `{key}`", index + 1);
            continue;
        }
        Config::default().assign(line).map_err(|e| fail(&e))?;
        preset.values.push(line.into());
    }
    Ok(presets)
}

/// The presets that were saved from the menu.
pub fn load_own(path: &Path) -> Vec<Preset> {
    let presets = files::read_text(path).and_then(|text| {
        let text = text.unwrap_or_default();
        parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    });
    presets.unwrap_or_else(|e| {
        error!("own presets were not read: {e}");
        Vec::new()
    })
}

/// Adds the current settings to the player's own presets. Fails if those cannot be read, as they
/// would be lost.
pub fn save_own(path: &Path, config: &Config) -> Result<(), String> {
    let mut text = files::read_text(path)?.unwrap_or_else(|| {
        "# Im Debug-Menü gespeicherte Presets. Namen lassen sich hier ändern.\n".into()
    });
    let number = text.lines().filter(|line| line.starts_with('[')).count() + 1;
    let _ = writeln!(text, "\n[{OWN_GROUP} / Eigenes {number}]");
    let saved = SECTIONS
        .iter()
        .filter(|(_, title, _)| SAVED_SECTIONS.contains(title));
    for key in saved.flat_map(|(_, _, keys)| *keys) {
        if let Some(setting) = SETTINGS.iter().find(|s| s.key == *key) {
            let _ = writeln!(text, "{key} = {}", setting.get(config));
        }
    }
    files::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn included_presets_are_valid_and_do_not_depend_on_the_order() {
        let presets = parse(INCLUDED).unwrap();
        assert!(presets.len() > 20);
        for preset in &presets {
            let (mut fresh, mut used) = (Config::default(), Config::default());
            presets.iter().for_each(|other| other.apply(&mut used));
            // Other groups leave their mark. The sections of this one must not.
            preset.apply(&mut fresh);
            preset.apply(&mut used);
            let touched = |keys: &&[&str]| keys.iter().any(|k| preset.keys().any(|p| p == *k));
            for key in SECTIONS
                .iter()
                .map(|(_, _, keys)| keys)
                .filter(|k| touched(k))
            {
                for setting in SETTINGS.iter().filter(|s| key.contains(&s.key)) {
                    let [a, b] = [&fresh, &used].map(|config| setting.get(config));
                    assert_eq!(a, b, "{}: {}", preset.name, setting.key);
                }
            }
        }
    }

    #[test]
    fn terrain_presets_leave_nothing_of_the_last_one() {
        let presets = parse(INCLUDED).unwrap();
        let land = presets.iter().filter(|preset| preset.group == LAND_GROUP);
        let titles = ["Land", "Berge", "Hügel und Täler", "Wasser"];
        for preset in land {
            for (_, title, keys) in SECTIONS.iter().filter(|(_, t, _)| titles.contains(t)) {
                let is_set = preset.keys().any(|key| keys.contains(&key));
                assert!(is_set, "{} leaves {title} as it was", preset.name);
            }
        }
    }

    /// The loader only warns about what it does not know, which would hide typos here.
    #[test]
    fn included_presets_have_no_unknown_keys_or_icons() {
        for line in INCLUDED.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "icon" => assert!(icons::by_name(value.trim()).is_some(), "{line}"),
                key => assert!(SETTINGS.iter().any(|s| s.key == key), "{line}"),
            }
        }
    }

    #[test]
    fn own_presets_that_cannot_be_read_are_not_written_over() {
        let path = std::env::temp_dir().join(format!("brick-presets-{}.cfg", std::process::id()));
        let broken = b"[Eigene / f\xFCr mich]\ntime = 3\n";
        fs::write(&path, broken).unwrap();
        assert!(load_own(&path).is_empty());
        assert!(save_own(&path, &Config::default()).is_err());
        assert_eq!(fs::read(&path).unwrap(), broken);
        fs::remove_file(&path).unwrap();
        for count in 1..3 {
            save_own(&path, &Config::default()).unwrap();
            assert_eq!(load_own(&path).len(), count);
        }
        fs::remove_file(&path).unwrap();
    }

    #[test]
    fn mistakes_are_reported_with_their_line() {
        assert!(parse("time = 3").unwrap_err().contains("line 1"));
        assert!(parse("[A / B]\ntime = x").unwrap_err().contains("line 2"));
        assert!(parse("[A]").unwrap_err().contains("line 1"));
    }

    #[test]
    fn icons_are_optional() {
        let text = "[A / B]\nicon = moon\ntime = 3\n[A / C]\n[A / D]\nicon = mooon";
        let presets = parse(text).unwrap();
        let icons: Vec<_> = presets.iter().map(|preset| preset.icon).collect();
        assert_eq!(icons, [Some(icons::MOON), None, None]);
        assert_eq!(presets[0].values, ["time = 3"]);
    }

    #[test]
    fn keys_that_are_gone_are_skipped() {
        let presets = parse("[A / B]\nmountains = 2\ntime = 3").unwrap();
        assert_eq!(presets[0].values, ["time = 3"]);
    }
}
