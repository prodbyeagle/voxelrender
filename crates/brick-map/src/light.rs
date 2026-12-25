//! The light on the map. It follows the time of day, but never gets so dark or so low that the land
//! could not be read.

use brick_core::{Vec3, math::smoothstep, math::vec3};

/// How high the sun or the moon stands at least, and at most, as the sine of the angle.
const LOWEST: f32 = 0.50;
const HIGHEST: f32 = 0.80;
/// How high the sun really is when the moon takes over, and how far from there both are at full
/// strength.
const HANDOVER: f32 = -0.04;
const FADE: f32 = 0.12;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Light {
    /// Towards the sun, or the moon at night.
    pub sun: Vec3,
    pub sunlight: Vec3,
    /// Light from above, and what comes back from below.
    pub sky: Vec3,
    pub bounce: Vec3,
    /// Behind the land: around it, and at the edges of the image.
    pub near: Vec3,
    pub far: Vec3,
    /// How bright the stars are, from 0 to 1.
    pub stars: f32,
}

const DAY: Light = Light {
    sun: vec3(0.0, 1.0, 0.0),
    sunlight: vec3(2.55, 2.25, 1.80),
    sky: vec3(0.52, 0.66, 0.92),
    bounce: vec3(0.26, 0.24, 0.24),
    near: vec3(0.060, 0.108, 0.180),
    far: vec3(0.012, 0.020, 0.040),
    stars: 0.35,
};
const DUSK: Light = Light {
    sun: vec3(0.0, 1.0, 0.0),
    sunlight: vec3(2.9, 1.70, 0.86),
    sky: vec3(0.52, 0.50, 0.76),
    bounce: vec3(0.28, 0.20, 0.24),
    near: vec3(0.150, 0.070, 0.105),
    far: vec3(0.018, 0.012, 0.034),
    stars: 0.7,
};
const NIGHT: Light = Light {
    sun: vec3(0.0, 1.0, 0.0),
    sunlight: vec3(0.62, 0.84, 1.40),
    sky: vec3(0.17, 0.26, 0.54),
    bounce: vec3(0.07, 0.09, 0.17),
    near: vec3(0.028, 0.045, 0.095),
    far: vec3(0.005, 0.008, 0.020),
    stars: 1.0,
};

impl Light {
    /// The light for where the sun really is.
    pub fn new(sun: Vec3) -> Self {
        let day = smoothstep(0.08, 0.40, sun.y);
        let night = smoothstep(0.02, -0.18, sun.y);
        let dusk = 1.0 - day - night;
        let blend =
            |pick: fn(&Self) -> Vec3| pick(&DAY) * day + pick(&DUSK) * dusk + pick(&NIGHT) * night;
        // The moon is opposite of the sun. Both fade out where they trade places, or shadows would
        // jump. Light from above makes up for it, so that level ground stays as bright.
        let source = if sun.y > HANDOVER { sun } else { -sun };
        let height = source.y.clamp(LOWEST, HIGHEST);
        let strength = smoothstep(0.0, FADE, (sun.y - HANDOVER).abs());
        let sunlight = blend(|l| l.sunlight);
        let level = vec3(source.x, 0.0, source.z);
        let level = if level.length() > 1e-3 {
            level.normalized()
        } else {
            vec3(-0.7, 0.0, -0.7)
        };
        Self {
            sun: level * (1.0 - height * height).sqrt() + vec3(0.0, height, 0.0),
            sunlight: sunlight * strength,
            sky: blend(|l| l.sky) + sunlight * (height * (1.0 - strength)),
            bounce: blend(|l| l.bounce),
            near: blend(|l| l.near),
            far: blend(|l| l.far),
            stars: DAY.stars * day + DUSK.stars * dusk + NIGHT.stars * night,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_never_gets_too_dark_or_too_low() {
        for minute in 0..24 * 60 {
            let angle = minute as f32 / (24.0 * 60.0) * std::f32::consts::TAU;
            let light = Light::new(vec3(angle.cos(), angle.sin(), 0.5).normalized());
            assert!((light.sun.length() - 1.0).abs() < 1e-4);
            assert!(light.sun.y >= LOWEST - 1e-4);
            assert!(light.sunlight.y + light.sky.y > 0.9, "minute {minute}");
        }
    }

    #[test]
    fn sides_never_jump_in_brightness() {
        let sides = [
            vec3(1.0, 0.0, 0.0),
            vec3(-1.0, 0.0, 0.0),
            vec3(0.0, 1.0, 0.0),
            vec3(0.0, 0.0, 1.0),
            vec3(0.0, 0.0, -1.0),
        ];
        let at = |minute: i32| {
            let angle = minute as f32 / (24.0 * 60.0) * std::f32::consts::TAU;
            let light = Light::new(vec3(angle.cos(), angle.sin(), 0.5).normalized());
            // Red is the strongest at dusk.
            sides.map(|side| light.sunlight.x * side.dot(light.sun).max(0.0))
        };
        for minute in 0..24 * 60 {
            for (a, b) in at(minute).into_iter().zip(at(minute + 1)) {
                assert!((a - b).abs() < 0.2, "minute {minute}: {a} to {b}");
            }
        }
    }
}
