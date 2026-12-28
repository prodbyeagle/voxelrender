//! Settings: loaded from and saved to a `key = value` file, and shown in the in-game menu.
//!
//! [`settings!`](crate::settings) makes a struct of numbers together with a table that says all there
//! is to know about them. Files, checks and sliders only need the table.

use crate::files;
use std::{fmt::Write, path::Path};

/// What a number means, which decides how it is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Unit {
    /// Without a unit, or with a name for every value.
    None,
    /// A whole number of things, from none to very many.
    Count,
    Percent,
    /// Hours and minutes.
    Clock,
    HoursPerSecond,
    MetersPerSecond,
    Degrees,
    Meters,
    Centimeters,
    /// The highest value means no limit.
    FramesPerSecond,
    Seconds,
}

/// How a setting is described, checked and displayed. `T` is what it is a part of.
pub struct Setting<T: 'static = Config> {
    /// Name in the file.
    pub key: &'static str,
    /// Name in the menu. Empty for settings that no menu shows.
    pub label: &'static str,
    pub min: f32,
    pub max: f32,
    pub step: f32,
    pub unit: Unit,
    /// Names for the values 0, 1, 2 and so on. Empty for plain numbers.
    pub names: &'static [&'static str],
    pub get: fn(&T) -> f32,
    pub get_mut: fn(&mut T) -> &mut f32,
}

/// Makes a struct of numbers, and a table that describes each of them.
#[macro_export]
macro_rules! settings {
    ($(#[$about:meta])* pub struct $name:ident, $table:ident;
        $($(#[$doc:meta])* $key:ident = $default:literal, $label:literal,
        $min:literal..$max:literal / $step:literal, $unit:ident $(, $names:expr)?;)*) => {
        $(#[$about])*
        #[derive(Clone, Debug, PartialEq)]
        pub struct $name {
            $($(#[$doc])* pub $key: f32,)*
        }

        impl Default for $name {
            fn default() -> Self {
                Self { $($key: $default),* }
            }
        }

        pub const $table: &[$crate::config::Setting<$name>] = &[$($crate::config::Setting {
            key: stringify!($key),
            label: $label,
            min: $min,
            max: $max,
            step: $step,
            unit: $crate::config::Unit::$unit,
            names: { #[allow(unused_mut, unused_assignments)] {
                let mut names: &[&str] = &[];
                $(names = $names;)?
                names
            } },
            get: |all| all.$key,
            get_mut: |all| &mut all.$key,
        }),*];
    };
}

/// The names of settings that are either on or off.
pub const SWITCH: &[&str] = &["Aus", "An"];

settings! {
    pub struct Config, SETTINGS;
    /// Initial window size in points, not pixels.
    width = 1280.0, "", 64.0..8192.0 / 1.0, None;
    height = 720.0, "", 64.0..8192.0 / 1.0, None;
    seed = 1.0, "", 0.0..16_000_000.0 / 1.0, None;
    /// Hours, from 0 to 24.
    time = 9.2, "Uhrzeit", 0.0..24.0 / 0.05, Clock;
    /// Hours that pass per second.
    time_speed = 0.0, "Zeit vergeht", 0.0..2.0 / 0.02, HoursPerSecond;
    /// Where the sun rises, in degrees clockwise.
    sun_angle = 0.0, "Sonnenrichtung", 0.0..360.0 / 5.0, Degrees;
    /// Size of the sun in the sky, which is also how soft shadows are.
    sun_size = 1.0, "Schattenweichheit", 0.0..8.0 / 0.1, Percent;
    storm = 0.0, "Sturm", 0.0..1.0 / 0.02, Percent;
    haze = 1.0, "Dunst", 0.0..6.0 / 0.1, Percent;
    /// On the ground, above all at night.
    fog = 1.0, "Bodennebel", 0.0..6.0 / 0.1, Percent;
    /// Share of the sky that clouds cover. Storms bring more.
    clouds = 0.45, "Wolken", 0.0..1.0 / 0.05, Percent;
    wind = 3.0, "Wind", 0.0..30.0 / 0.5, MetersPerSecond;
    /// How heavily it snows.
    snow = 0.0, "Schnee", 0.0..1.0 / 0.05, Percent;
    sun = 1.0, "Sonne und Mond", 0.0..3.0 / 0.05, Percent;
    sky = 1.0, "Himmelslicht", 0.0..3.0 / 0.05, Percent;
    glow = 1.0, "Lava und Kristalle", 0.0..4.0 / 0.05, Percent;
    exposure = 0.4, "Helligkeit", 0.05..2.0 / 0.01, None;
    /// How strongly biomes color the light and the image.
    mood = 1.0, "Farben je Landschaft", 0.0..1.0 / 0.05, Percent;
    /// What the world is made of. Changing any of these builds it anew.
    /// Width of a voxel. Plants always have the finest one.
    /// Plants only grow on multiples of 2.5 cm from 5 cm on. Small voxels also see less far.
    voxel_size = 7.5, "Voxelgröße", 1.25..20.0 / 1.25, Centimeters;
    trees = 1.0, "Bäume", 0.0..3.0 / 0.05, Percent;
    plants = 1.0, "Pflanzen", 0.0..1.6 / 0.05, Percent;
    /// Rocks, arches, stone circles, giant trees and crystals.
    landmarks = 1.0, "Wahrzeichen", 0.0..3.0 / 0.05, Percent;
    biome_size = 1.0, "Biomgröße", 0.2..4.0 / 0.05, Percent;
    /// The shape of the land. See `Landform` in `brick-gen`.
    land_size = 1.0, "Landschaftsgröße", 0.3..4.0 / 0.05, Percent;
    continent_size = 1.0, "Kontinentgröße", 0.25..4.0 / 0.05, Percent;
    /// Share of the world under the sea.
    ocean = 0.3, "Meeresanteil", 0.0..0.9 / 0.01, Percent;
    land_height = 1.0, "Landhöhe", 0.0..3.0 / 0.05, Percent;
    /// How winding coasts, mountain ranges and rivers are.
    warp = 1.0, "Verwirbelung", 0.0..2.5 / 0.05, Percent;
    mountain_height = 45.0, "Berghöhe", 0.0..200.0 / 1.0, Meters;
    /// Share of the land with mountains.
    mountain_share = 0.3, "Gebirgsanteil", 0.0..1.0 / 0.01, Percent;
    mountain_size = 1.0, "Bergbreite", 0.3..3.0 / 0.05, Percent;
    /// From round tops to sharp ridges.
    ridges = 0.3, "Grate", 0.0..1.0 / 0.05, Percent;
    /// How much slopes wear away detail.
    erosion = 0.35, "Erosion", 0.0..3.0 / 0.05, Percent;
    /// Crags at the top of mountains.
    peaks = 0.6, "Zacken", 0.0..3.0 / 0.05, Percent;
    terraces = 0.0, "Terrassen", 0.0..1.0 / 0.05, Percent;
    hill_height = 1.0, "Hügelhöhe", 0.0..4.0 / 0.05, Percent;
    hill_size = 1.0, "Hügelbreite", 0.3..3.0 / 0.05, Percent;
    /// Share of the lowland without hills.
    plains = 0.25, "Ebenen", 0.0..1.0 / 0.01, Percent;
    /// Steep steps in the lowland.
    cliffs = 1.0, "Klippen", 0.0..3.0 / 0.05, Percent;
    /// In deserts and savannas.
    mesas = 1.0, "Tafelberge", 0.0..3.0 / 0.05, Percent;
    valleys = 1.0, "Talbreite", 0.2..3.0 / 0.05, Percent;
    bumps = 1.0, "Unebenheit", 0.0..4.0 / 0.05, Percent;
    rivers = 1.0, "Flüsse", 0.0..3.0 / 0.05, Percent;
    river_width = 1.0, "Flussbreite", 0.3..4.0 / 0.05, Percent;
    river_depth = 1.0, "Flusstiefe", 0.2..4.0 / 0.05, Percent;
    /// How much rivers wind.
    meanders = 1.0, "Flusswindungen", 0.0..2.5 / 0.05, Percent;
    lakes = 1.0, "Seen", 0.0..3.0 / 0.05, Percent;
    beaches = 1.0, "Strände", 0.0..3.0 / 0.05, Percent;
    sea_depth = 1.0, "Meerestiefe", 0.2..3.0 / 0.05, Percent;
    /// Slopes steeper than this are bare rock.
    rock_slope = 46.0, "Fels ab Steigung", 15.0..85.0 / 1.0, Degrees;
    /// Height above which snow lies where it is neither warm nor cold.
    snow_line = 38.0, "Schneegrenze", 12.0..200.0 / 1.0, Meters;
    dunes = 1.0, "Dünen", 0.0..3.0 / 0.05, Percent;
    /// Land that only weird biomes have: steep pillars of rock, deep gorges, round hills, and ground
    /// that is made of columns.
    rock_towers = 1.0, "Felstürme", 0.0..2.0 / 0.05, Percent;
    gorges = 1.0, "Schluchten", 0.0..2.0 / 0.05, Percent;
    round_hills = 1.0, "Kuppeln", 0.0..2.0 / 0.05, Percent;
    rock_columns = 1.0, "Säulen", 0.0..2.0 / 0.05, Percent;
    /// How soon weird land begins on the way out. At 0 there is none.
    weirdness = 1.0, "Weirdness", 0.0..4.0 / 0.05, Percent;
    /// Off for now.
    caves = 0.0, "Höhlen", 0.0..3.0 / 0.05, Percent;
    cave_size = 1.0, "Höhlengröße", 0.4..3.0 / 0.05, Percent;
    crystals = 1.0, "Kristalle", 0.0..3.0 / 0.05, Percent;
    /// Below 0 is bluish, above is yellowish.
    warmth = 0.0, "Farbwärme", -1.0..1.0 / 0.05, Percent;
    saturation = 1.0, "Sättigung", 0.0..2.0 / 0.05, Percent;
    /// See `Lighting` in `brick-render`.
    lighting = 0.0, "Beleuchtung", 0.0..2.0 / 1.0, None, &["Path Tracing", "Raytracing", "Einfach"];
    shadows = 1.0, "Schatten", 0.0..1.0 / 1.0, None, SWITCH;
    /// Traced pixels per screen pixel along each axis.
    render_scale = 1.0, "Auflösung", 0.33..1.0 / 0.01, Percent;
    /// How edges get smooth, and traced pixels become screen pixels. See `Antialiasing` in
    /// `brick-render`.
    antialiasing = 2.0, "Kantenglättung", 0.0..2.0 / 1.0, None, &["Aus", "FXAA", "TAA"];
    /// Light that spills over from bright spots, as in a camera.
    bloom = 1.0, "Leuchten (Bloom)", 0.0..4.0 / 0.1, Percent;
    /// How many particles there are of all that has any. 1 is what effects were made for.
    particles = 1.0, "Partikel", 0.0..8.0 / 0.1, Percent;
    sharpness = 0.0, "Schärfe", 0.0..1.0 / 0.05, Percent;
    /// How dark the corners of the image are, on top of the mood.
    vignette = 0.0, "Dunkle Ecken", 0.0..1.0 / 0.05, Percent;
    /// Splits colors towards the corners, like a cheap lens.
    fringes = 0.0, "Farbsäume", 0.0..1.0 / 0.05, Percent;
    grain = 0.0, "Filmkorn", 0.0..1.0 / 0.05, Percent;
    /// Moving grain changes in every frame. Standing grain stays on the screen, like a still picture.
    grain_still = 0.0, "Filmkorn-Art", 0.0..1.0 / 1.0, None, &["Wechselnd", "Stehend"];
    /// How long the shutter stays open, as a share of a frame. Only the camera's motion smears the
    /// picture. Free at 0, and while the camera rests.
    motion_blur = 0.0, "Bewegungsunschärfe", 0.0..1.0 / 0.05, Percent;
    /// How far fine voxels reach.
    lod = 1.0, "Detailreichweite", 0.3..1.0 / 0.05, Percent;
    /// How far one sees. Each step doubles the distance. Counts rings of 128 cells with voxels of
    /// 5 cm. See `rings_for` in `brick-render` for how many rings that takes.
    view = 10.0, "Sichtweite", 4.0..10.0 / 1.0, None, &[
        "", "", "", "", "200 m", "400 m", "800 m", "1,6 km", "3,3 km", "6,5 km", "13 km",
    ];
    /// Draws every ring of detail in full, instead of only the part that its distance calls for.
    /// Sichtweite still sets how far the rings reach. Far more is drawn, so it is slow.
    lod_off = 0.0, "LODs aus", 0.0..1.0 / 1.0, None, SWITCH;
    /// Skips the waves and the shading of water surfaces. Water looks like plain voxels. For
    /// measuring what water costs.
    water_off = 0.0, "Wasser aus", 0.0..1.0 / 1.0, None, SWITCH;
    /// A flat testing ground for particles in place of the world. See `stage` in `brick-gen`.
    stage = 0.0, "Testgelände", 0.0..1.0 / 1.0, None, SWITCH;
    /// Whether the world has water at all. Without it, seas and lakes are bare ground under air.
    water_world = 1.0, "Wasser in der Welt", 0.0..1.0 / 1.0, None, SWITCH;
    /// Skips blurring the noise out of light. For measuring what it costs.
    denoise_off = 0.0, "Entrauschen aus", 0.0..1.0 / 1.0, None, SWITCH;
    /// Stops updating the light cache. Light stays as it was, and is missing where nothing was
    /// seen before. For measuring what the cache costs.
    cache_off = 0.0, "Licht-Cache anhalten", 0.0..1.0 / 1.0, None, SWITCH;
    /// What to show instead of the finished image. See `VIEW_*` in `shaders/common.metal`.
    debug_view = 0.0, "Ansicht", 0.0..7.0 / 1.0, None, &[
        "Normal", "Licht", "LOD", "Flächen", "Farbe", "Abstand", "Sonne", "Löcher",
    ];
    vsync = 1.0, "VSync", 0.0..1.0 / 1.0, None, SWITCH;
    max_fps = 260.0, "Maximale Bildrate", 30.0..260.0 / 10.0, FramesPerSecond;
    mouse_speed = 1.0, "Mausempfindlichkeit", 0.1..3.0 / 0.05, Percent;
    mouse_inverted = 0.0, "Maus umkehren", 0.0..1.0 / 1.0, None, SWITCH;
    /// How long the view takes to catch up with the mouse. Movement is not delayed.
    camera_lag = 0.0, "Mausverzögerung", 0.0..0.4 / 0.01, Seconds;
    /// Vertical field of view in degrees.
    fov = 69.0, "Sichtfeld", 40.0..110.0 / 1.0, Degrees;
    /// Volumes, as the player sees them. See `brick-app/src/sound`.
    volume = 0.8, "Gesamt", 0.0..1.0 / 0.05, Percent;
    volume_world = 1.0, "Umgebung", 0.0..1.0 / 0.05, Percent;
    volume_water = 1.0, "Wasser", 0.0..1.0 / 0.05, Percent;
    volume_body = 1.0, "Schritte und Körper", 0.0..1.0 / 0.05, Percent;
    volume_menu = 0.7, "Menü", 0.0..1.0 / 0.05, Percent;
    sound_in_background = 0.0, "Ton im Hintergrund", 0.0..1.0 / 1.0, None, SWITCH;
    speed = 5.0, "Flugtempo", 1.0..60.0 / 1.0, MetersPerSecond;
    /// High enough that the eyes are above tall grass, which reaches up to about half a meter.
    player_height = 0.65, "Größe", 0.2..2.0 / 0.05, Meters;
    player_pace = 1.0, "Lauftempo", 0.3..4.0 / 0.05, Percent;
    player_jump = 1.0, "Sprunghöhe", 0.2..8.0 / 0.1, Percent;
    player_gravity = 1.0, "Schwerkraft", 0.1..3.0 / 0.05, Percent;
    /// Whether the map hides land that the player has not seen, or shows everything.
    map_mode = 0.0, "Karte", 0.0..1.0 / 1.0, None, &["Survival", "Creative"];
    /// Size of the menu and the statistics.
    /// In thirds, as a pixel of the interface covers three on most screens. Others would be blurred.
    ui_scale = 1.0, "Menügröße", 0.6667..2.0 / 0.3333, Percent;
    ui_dark = 1.0, "Dunkle Menüs", 0.0..1.0 / 1.0, None, SWITCH;
}

impl<T> Setting<T> {
    pub fn get(&self, all: &T) -> f32 {
        (self.get)(all)
    }

    /// Sets a value, rounded to the nearest step and limited to the allowed range.
    pub fn set(&self, all: &mut T, value: f32) {
        let steps = ((value - self.min) / self.step).round();
        let value = (self.min + steps * self.step).clamp(self.min, self.max);
        // Steps do not add up exactly. Nobody wants to read 3.9499998 in a file.
        *(self.get_mut)(all) = (value * 1e4).round() / 1e4;
    }

    pub fn display(&self, all: &T) -> String {
        let value = self.get(all);
        if let Some(name) = self.names.get(value as usize) {
            return (*name).into();
        }
        match self.unit {
            Unit::None => format!("{value:.2}").replace('.', ","),
            Unit::Count if value >= 10_000.0 => {
                format!(
                    "{},{:.0} Tsd.",
                    (value / 1000.0).floor(),
                    value % 1000.0 / 100.0
                )
            }
            Unit::Count => format!("{value:.0}"),
            Unit::Percent => format!("{:.0} %", value * 100.0),
            Unit::Clock => {
                let minutes = (value * 60.0).round() as u32 % (24 * 60);
                format!("{:02}:{:02}", minutes / 60, minutes % 60)
            }
            Unit::HoursPerSecond => format!("{value:.2} h/s").replace('.', ","),
            Unit::MetersPerSecond if self.step < 0.5 => format!("{value:.1} m/s").replace('.', ","),
            Unit::MetersPerSecond => format!("{value:.0} m/s"),
            Unit::Meters if value.abs() >= 10.0 => format!("{value:.0} m"),
            Unit::Meters => format!("{value:.2} m").replace('.', ","),
            Unit::Centimeters => format!("{value:.1} cm").replace('.', ","),
            Unit::FramesPerSecond if value >= self.max => "Unbegrenzt".into(),
            Unit::FramesPerSecond => format!("{value:.0} FPS"),
            Unit::Degrees => format!("{value:.0}°"),
            Unit::Seconds => format!("{value:.2} s").replace('.', ","),
        }
    }
}

/// Gives a value from a file to the setting with that key.
pub fn assign<T>(
    settings: &[Setting<T>],
    all: &mut T,
    key: &str,
    value: &str,
) -> Result<(), String> {
    let setting = settings
        .iter()
        .find(|s| s.key == key)
        .ok_or_else(|| format!("unknown key `{key}`"))?;
    let number = match value {
        "true" => 1.0,
        "false" => 0.0,
        _ => value
            .parse()
            .map_err(|_| format!("invalid value `{value}` for `{key}`"))?,
    };
    let (min, max) = (setting.min, setting.max);
    if !(min..=max).contains(&number) {
        return Err(format!("`{key}` must be between {min} and {max}"));
    }
    *(setting.get_mut)(all) = number;
    Ok(())
}

/// What a line says in a file whose parts start with their name in brackets.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Entry<'a> {
    Name(&'a str),
    Value(&'a str, &'a str),
}

/// Reads such a file, line by line, with the number of each. Lines that start with `#` are comments,
/// and so is what follows after two spaces and a `#`. A single space leaves room for colors.
pub fn entries(text: &str) -> impl Iterator<Item = (usize, Result<Entry<'_>, String>)> {
    let lines = text.lines().enumerate();
    lines.filter_map(|(index, line)| {
        let line = line.split("  #").next().unwrap_or(line).trim();
        if line.is_empty() || line.starts_with('#') {
            return None;
        }
        let entry = match line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            Some(name) => Ok(Entry::Name(name.trim())),
            None => line
                .split_once('=')
                .map(|(key, value)| Entry::Value(key.trim(), value.trim()))
                .ok_or_else(|| "expected `key = value`".into()),
        };
        Some((index + 1, entry))
    })
}

impl Config {
    /// Loads a file. A missing file gives the defaults; anything else wrong is an error.
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = files::read_text(path)?.unwrap_or_default();
        Self::parse(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// Wind speed in m/s, with what storms add.
    pub fn wind_speed(&self) -> f32 {
        self.wind * (1.0 + 2.0 * self.storm)
    }

    /// The settings that `keep` picks by their key, as [`Config::parse`] reads them.
    pub fn to_text(&self, keep: impl Fn(&str) -> bool) -> String {
        let mut text = String::new();
        for setting in SETTINGS.iter().filter(|setting| keep(setting.key)) {
            let _ = writeln!(text, "{} = {}", setting.key, setting.get(self));
        }
        text
    }

    /// Reads `key = value` lines. `#` starts a comment.
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut config = Self::default();
        for (index, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("").trim();
            let key = line.split('=').next().unwrap_or("").trim();
            if line.contains('=') && !SETTINGS.iter().any(|s| s.key == key) {
                // Settings come and go. An old file should still work.
                crate::warn!("settings, line {}: skipped unknown key `{key}`", index + 1);
            } else if !line.is_empty() {
                config
                    .assign(line)
                    .map_err(|e| format!("line {}: {e}", index + 1))?;
            }
        }
        Ok(config)
    }

    /// Applies a single `key = value`.
    pub fn assign(&mut self, line: &str) -> Result<(), String> {
        let (key, value) = line.split_once('=').ok_or("expected `key = value`")?;
        let (key, value) = (key.trim(), value.trim());
        // Files from before MetalFX was removed may still ask for it. TAA is closest to it.
        let value = match (key, value.parse()) {
            ("antialiasing", Ok(3.0_f32)) => "2",
            // The resolution went up to 200 %.
            ("render_scale", Ok(1.0..=2.0)) => "1",
            _ => value,
        };
        assign(SETTINGS, self, key, value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_values_comments_and_blanks() {
        let config = Config::parse("# hi\n\nwidth = 800 # points\nvsync=false\n").unwrap();
        let expected = Config {
            width: 800.0,
            vsync: 0.0,
            ..Config::default()
        };
        assert_eq!(config, expected);
    }

    #[test]
    fn reports_the_offending_line() {
        for (text, message) in [
            (
                "wdith = 1\nwidth = x",
                "line 2: invalid value `x` for `width`",
            ),
            ("vsync = yes", "line 1: invalid value `yes` for `vsync`"),
            ("height = 0", "line 1: `height` must be between 64 and 8192"),
            ("time = nan", "line 1: `time` must be between 0 and 24"),
            ("height", "line 1: expected `key = value`"),
        ] {
            assert_eq!(Config::parse(text).unwrap_err(), message);
        }
    }

    #[test]
    fn files_that_ask_for_more_than_full_resolution_get_full() {
        let config = Config::parse("render_scale = 1.4").unwrap();
        assert_eq!(config.render_scale, 1.0);
        assert!(Config::parse("render_scale = 2.1").is_err());
    }

    #[test]
    fn files_that_ask_for_metalfx_get_taa() {
        let config = Config::parse("antialiasing = 3").unwrap();
        assert_eq!(config.antialiasing, 2.0);
        assert!(Config::parse("antialiasing = 4").is_err());
    }

    #[test]
    fn saving_and_loading_round_trips() {
        let mut config = Config::default();
        for setting in SETTINGS {
            let default = setting.get(&config);
            assert!(
                (setting.min..=setting.max).contains(&default),
                "{}",
                setting.key
            );
            let step = if default == setting.max {
                -setting.step
            } else {
                setting.step
            };
            setting.set(&mut config, default + step);
            assert_ne!(setting.get(&config), default, "{}", setting.key);
        }
        assert_eq!(Config::parse(&config.to_text(|_| true)), Ok(config));
    }

    #[test]
    fn files_with_names_are_read_line_by_line() {
        let text = "# hi\n[a b]\ncolor = #ff8040 #000000  # orange\n\nnonsense";
        let entries: Vec<_> = entries(text).collect();
        let expected = [
            (2, Ok(Entry::Name("a b"))),
            (3, Ok(Entry::Value("color", "#ff8040 #000000"))),
            (5, Err("expected `key = value`".into())),
        ];
        assert_eq!(entries, expected);
    }

    #[test]
    fn values_stay_in_range() {
        let mut config = Config::default();
        let storm = SETTINGS.iter().find(|s| s.key == "storm").unwrap();
        storm.set(&mut config, 7.0);
        assert_eq!(config.storm, 1.0);
        storm.set(&mut config, 0.031);
        assert_eq!(storm.display(&config), "4 %");
        config.time = 16.122_358;
        let time = SETTINGS.iter().find(|s| s.key == "time").unwrap();
        assert_eq!(time.display(&config), "16:07");
    }
}
