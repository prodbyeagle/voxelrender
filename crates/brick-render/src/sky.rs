//! The color of the light, by time of day and weather.

use brick_core::{Config, Mood, Pod, Vec3, math::smoothstep, math::vec3};

const SUN_TANGENT: f32 = 0.012;
/// Per meter.
const HAZE: f32 = 2.6e-4;
/// Fog of a mood's full strength, per meter, and the share of it that stays at noon.
const FOG: f32 = 0.025;
const FOG_BY_DAY: f32 = 0.12;

/// `Light` in `shaders/common.metal`.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Light {
    sun: [f32; 4],
    sunlight: [f32; 4],
    zenith: [f32; 4],
    horizon: [f32; 4],
    glow: [f32; 4],
}

/// What is in the air besides the haze.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Air {
    /// Per meter, at the height of the sea.
    pub fog: f32,
    /// Share of the sky.
    pub clouds: f32,
    /// How much of the sun and the moon storms leave.
    pub clear: f32,
}

impl Air {
    pub fn new(config: &Config, mood: &Mood) -> Self {
        let height = sun_direction(config.time, config.sun_angle).y;
        // Fog comes in the evening, and the sun slowly burns it away.
        let time = FOG_BY_DAY + (1.0 - FOG_BY_DAY) * smoothstep(0.45, 0.0, height);
        Self {
            fog: FOG * config.fog * mood.fog * time,
            clouds: if config.clouds > 0.0 {
                0.2 + 0.5 * config.clouds.max(config.storm)
            } else {
                0.0
            },
            clear: 1.0 - 0.95 * config.storm,
        }
    }
}

/// Whether it is the sun that shines, by its height.
fn is_day(height: f32) -> bool {
    height > -0.04
}

unsafe impl Pod for Light {}

/// What the sky looks like at one time of day.
#[derive(Clone, Copy)]
struct Phase {
    sunlight: Vec3,
    zenith: Vec3,
    horizon: Vec3,
    glow: Vec3,
}

const DAY: Phase = Phase {
    sunlight: vec3(5.5, 4.5, 3.3),
    zenith: vec3(0.14, 0.33, 0.75),
    horizon: vec3(0.68, 0.81, 0.97),
    glow: vec3(1.0, 0.6, 0.3),
};
/// The low sun of morning and evening.
const DUSK: Phase = Phase {
    sunlight: vec3(6.0, 2.7, 0.75),
    zenith: vec3(0.26, 0.30, 0.56),
    horizon: vec3(1.45, 0.86, 0.38),
    glow: vec3(2.6, 1.15, 0.25),
};
const NIGHT: Phase = Phase {
    sunlight: vec3(0.16, 0.27, 0.55),
    zenith: vec3(0.014, 0.030, 0.085),
    horizon: vec3(0.040, 0.075, 0.170),
    glow: vec3(0.02, 0.04, 0.09),
};

impl Light {
    /// The light by the settings' time and weather, colored by the mood of a place.
    pub fn new(config: &Config, mood: &Mood) -> Self {
        let sun = sun_direction(config.time, config.sun_angle);
        let height = sun.y;
        let day = smoothstep(0.10, 0.50, height);
        let night = smoothstep(0.02, -0.22, height);
        let dusk = 1.0 - day - night;
        let blend =
            |pick: fn(&Phase) -> Vec3| pick(&DAY) * day + pick(&DUSK) * dusk + pick(&NIGHT) * night;

        // At night the moon takes over, opposite of the sun. Both fade out at the horizon, so
        // nobody sees them trade places.
        let is_day = is_day(height);
        let direction = if is_day { sun } else { -sun };
        let strength = if is_day {
            smoothstep(-0.04, 0.08, height)
        } else {
            smoothstep(-0.04, -0.16, height)
        };
        let sunlight = if is_day {
            DAY.sunlight * day + DUSK.sunlight * (1.0 - day)
        } else {
            NIGHT.sunlight
        };

        // Clouds take the color out of everything and swallow most of the sun.
        let storm = config.storm;
        let gray = |color: Vec3, brightness: f32| {
            let gray = color.dot(vec3(0.3, 0.55, 0.15)) * brightness;
            mix(color, vec3(0.92, 1.0, 1.1) * gray, storm)
        };
        let warm = vec3(
            1.0 + 0.3 * config.warmth,
            1.0 + 0.04 * config.warmth,
            1.0 - 0.45 * config.warmth,
        );
        // Moods change the hue, and leave the brightness to the time of day.
        let dye = |color: Vec3, [r, g, b, strength]: [f32; 4]| {
            let dye = vec3(r, g, b);
            let brightness = luminance(color) / luminance(dye).max(0.01);
            mix(color, dye * brightness, strength * (1.0 - 0.7 * storm))
        };
        let tint = |color: Vec3| vec3(color.x * warm.x, color.y * warm.y, color.z * warm.z);
        let sunlight =
            dye(gray(sunlight, 0.5), mood.light) * (strength * (1.0 - 0.94 * storm) * config.sun);
        // Some lands hardly get any light.
        let sunlight = sunlight * (1.0 - 0.75 * mood.dark);
        let sky = config.sky * (1.0 - 0.6 * mood.dark);
        let haze = HAZE * config.haze * mood.haze * (1.0 + 14.0 * storm);
        Self {
            sun: direction.extend(SUN_TANGENT * config.sun_size * (1.0 + 4.0 * storm)),
            sunlight: tint(sunlight).extend(haze),
            zenith: tint(dye(gray(blend(|m| m.zenith), 0.75), mood.sky) * sky)
                .extend(night * (1.0 - storm) * 1.5),
            horizon: tint(dye(gray(blend(|m| m.horizon), 0.42), mood.horizon) * sky).extend(0.0),
            glow: tint(blend(|m| m.glow) * ((1.0 - storm) * config.sun))
                .extend(config.glow * mood.glow),
        }
    }
}

impl Light {
    /// Whether the difference is too small for anyone to see.
    pub fn is_close_to(&self, other: &Self) -> bool {
        let close = |a: &[f32; 4], b: &[f32; 4]| {
            let largest = a.iter().fold(0.02, |m: f32, v| m.max(v.abs()));
            a.iter()
                .zip(b)
                .all(|(a, b)| (a - b).abs() <= largest * 0.04)
        };
        close(&self.sun, &other.sun)
            && close(&self.sunlight, &other.sunlight)
            && close(&self.zenith, &other.zenith)
            && close(&self.horizon, &other.horizon)
            && close(&self.glow, &other.glow)
    }

    /// How far the sun moved, as a length on the unit sphere: about the angle, for small ones.
    pub fn sun_distance(&self, other: &Self) -> f32 {
        (0..3)
            .map(|a| (self.sun[a] - other.sun[a]).powi(2))
            .sum::<f32>()
            .sqrt()
    }

    /// Whether shadows are about where they were.
    pub fn same_sun(&self, other: &Self) -> bool {
        self.sun
            .iter()
            .zip(&other.sun)
            .all(|(a, b)| (a - b).abs() < 5e-4)
    }

    /// How much the eye adapts: 1 on a clear day, more when it gets dark. Only goes part of the
    /// way, so that nights still look like nights.
    pub fn adaptation(&self) -> f32 {
        let luminance = |c: [f32; 4]| luminance(vec3(c[0], c[1], c[2]));
        let sky = (luminance(self.zenith) + luminance(self.horizon)) * 0.5;
        let brightness = sky + luminance(self.sunlight) * self.sun[1].max(0.0) * 0.2;
        (1.05 / brightness.max(1e-3)).powf(0.5).clamp(1.0, 4.5)
    }
}

/// How far the sun may be from where the light cache saw it, as a length on the unit sphere: about
/// 6 degrees, far more than the fastest day moves in a frame.
const SUN_JUMP: f32 = 0.1;
/// Frames without a change after which a time that is set by hand counts as chosen.
const SUN_CHOSEN: u32 = 20;

/// The sun that lit what the light cache knows.
#[derive(Default)]
pub(crate) struct CachedSun {
    /// Towards the sun, also at night, so that it moves evenly all day.
    known: Option<Vec3>,
    /// The sun of the last frame, how bright it or the moon shone, and the frames since it moved.
    last: (Vec3, f32),
    rests: u32,
}

impl CachedSun {
    /// Whether to forget what was cached before this frame. A passing day never asks for that. A
    /// time set by hand does: at once if it is far from the last one, and else when it stays.
    pub fn is_outdated(&mut self, config: &Config, light: &Light) -> bool {
        let sun = sun_direction(config.time, config.sun_angle);
        let [r, g, b, _] = light.sunlight;
        let brightness = luminance(vec3(r, g, b));
        let Some(known) = self.known else {
            self.known = Some(sun);
            self.last = (sun, brightness);
            return false;
        };
        let (last, before) = std::mem::replace(&mut self.last, (sun, brightness));
        self.rests = if sun == last {
            self.rests.saturating_add(1)
        } else {
            0
        };
        let apart = (sun - known).dot(sun - known).sqrt();
        // Weather changes the brightness alone. Around sunrise, a passing day changes it faster the
        // stronger the sun is set.
        let outdated = apart > SUN_JUMP
            || (brightness - before).abs() > config.sun.max(1.0)
            || (self.rests == SUN_CHOSEN && apart > 0.0);
        if outdated || config.time_speed > 0.0 {
            self.known = Some(sun);
        }
        outdated
    }
}

/// Towards the sun. It rises at 6 and sets at 18. `angle` turns its path, in degrees.
pub fn sun_direction(time: f32, angle: f32) -> Vec3 {
    turned(vec3(1.0, 0.0, 0.5).normalized(), time, angle)
}

/// Sine and cosine of how far the sky has turned since the sun rose, and of the direction in which it
/// does.
pub(crate) fn turn(time: f32, angle: f32) -> [f32; 4] {
    let (sin, cos) = ((time - 6.0) / 12.0 * std::f32::consts::PI).sin_cos();
    let (turn_sin, turn_cos) = angle.to_radians().sin_cos();
    [sin, cos, turn_sin, turn_cos]
}

/// Where a direction points at a time of day that points towards `at` when the sun rises.
pub(crate) fn turned(at: Vec3, time: f32, angle: f32) -> Vec3 {
    let [sin, cos, turn_sin, turn_cos] = turn(time, angle);
    let path = vec3(at.x * cos - at.y * sin, at.x * sin + at.y * cos, at.z);
    vec3(
        path.x * turn_cos - path.z * turn_sin,
        path.y,
        path.x * turn_sin + path.z * turn_cos,
    )
}

fn luminance(color: Vec3) -> f32 {
    color.dot(vec3(0.21, 0.72, 0.07))
}

fn mix(a: Vec3, b: Vec3, t: f32) -> Vec3 {
    a * (1.0 - t) + b * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn light_changes_smoothly_all_day() {
        let at = |minute: i32| {
            Light::new(
                &Config {
                    time: minute as f32 / 60.0,
                    ..Config::default()
                },
                &Mood::default(),
            )
        };
        for minute in 0..24 * 60 {
            let (a, b) = (at(minute), at((minute + 1) % (24 * 60)));
            assert!(a.sun[1] > -0.05, "light from below at minute {minute}");
            for (a, b) in [
                (a.sunlight, b.sunlight),
                (a.zenith, b.zenith),
                (a.horizon, b.horizon),
            ] {
                for i in 0..3 {
                    assert!(
                        a[i] >= 0.0 && (a[i] - b[i]).abs() < 0.4,
                        "jump at minute {minute}"
                    );
                }
            }
        }
    }

    /// The frames in which the cache is told to forget, while the settings of each frame change.
    fn forgotten(configs: impl IntoIterator<Item = Config>) -> Vec<usize> {
        let mut cached = CachedSun::default();
        let outdated =
            |config: Config| cached.is_outdated(&config, &Light::new(&config, &Mood::default()));
        let frames = configs.into_iter().map(outdated).enumerate();
        frames.filter_map(|(i, o)| o.then_some(i)).collect()
    }

    fn at(time: f32) -> Config {
        Config {
            time,
            ..Config::default()
        }
    }

    #[test]
    fn a_passing_day_never_outdates_the_cache() {
        // The fastest day that can be set, at 20 frames per second, and every strength of the sun.
        for sun in [1.0, 1.5, 2.0, 3.0] {
            let day = (0..480).map(|frame| Config {
                time_speed: 2.0,
                sun,
                ..at(frame as f32 * 0.1 % 24.0)
            });
            assert_eq!(forgotten(day), [0; 0], "sun strength {sun}");
        }
    }

    #[test]
    fn a_set_time_outdates_the_cache() {
        for (before, after) in [(12.0, 17.5), (12.0, 0.0), (23.0, 2.0)] {
            assert_eq!(forgotten([at(before), at(after)]), [1]);
        }
        // A small step counts once it stays.
        let step = std::iter::once(at(12.0)).chain(std::iter::repeat_n(at(12.05), 100));
        assert_eq!(forgotten(step), [1 + SUN_CHOSEN as usize]);
        // A slider that is dragged: now and then on the way, and at the end.
        let drag = (0..=100).chain(std::iter::repeat_n(100, 100));
        let outdated = forgotten(drag.map(|i| at(12.0 + 0.05 * i as f32)));
        assert!((2..20).contains(&outdated.len()), "{outdated:?}");
        assert_eq!(outdated.last(), Some(&(100 + SUN_CHOSEN as usize)));
    }

    #[test]
    fn evenings_are_warm_and_nights_are_blue() {
        let sunlight = |time| {
            Light::new(
                &Config {
                    time,
                    ..Config::default()
                },
                &Mood::default(),
            )
            .sunlight
        };
        assert!(sunlight(17.0)[0] > sunlight(17.0)[2] * 3.0);
        assert!(sunlight(0.0)[2] > sunlight(0.0)[0] * 2.0);
    }
}
