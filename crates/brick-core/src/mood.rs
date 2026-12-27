//! How a place feels: what it does to the light, the air and the image.

/// Colors are linear. The fourth value of the first three is how strongly they apply, up to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Mood {
    pub sky: [f32; 4],
    pub horizon: [f32; 4],
    pub light: [f32; 4],
    /// Thickness of the air. 1 is normal.
    pub haze: f32,
    /// Thickness of the fog on the ground. 1 is so dense that one sees about 40 m far at night.
    pub fog: f32,
    /// Multiplies the finished image.
    pub tint: [f32; 3],
    /// How much the corners darken, from 0 to 1.
    pub vignette: f32,
    pub saturation: f32,
    /// How much of the light of the sky is missing, from 0 to 1.
    pub dark: f32,
    /// How brightly lava, crystals and plants glow. 1 is normal.
    pub glow: f32,
}

impl Default for Mood {
    fn default() -> Self {
        Self {
            sky: [1.0, 1.0, 1.0, 0.0],
            horizon: [1.0, 1.0, 1.0, 0.0],
            light: [1.0, 1.0, 1.0, 0.0],
            haze: 1.0,
            fog: 0.1,
            tint: [1.0; 3],
            vignette: 0.0,
            saturation: 1.0,
            dark: 0.0,
            glow: 1.0,
        }
    }
}

impl Mood {
    /// Goes the given share of the way to another mood.
    pub fn towards(&self, other: &Self, share: f32) -> Self {
        let mix = |a: f32, b: f32| a + (b - a) * share;
        // Colors that hardly apply must not drag the mixture towards them.
        let color = |a: [f32; 4], b: [f32; 4]| {
            let strength = mix(a[3], b[3]);
            let weight = if strength > 0.0 {
                b[3] * share / strength
            } else {
                0.0
            };
            let channel = |i: usize| a[i] + (b[i] - a[i]) * weight;
            [channel(0), channel(1), channel(2), strength]
        };
        Self {
            sky: color(self.sky, other.sky),
            horizon: color(self.horizon, other.horizon),
            light: color(self.light, other.light),
            haze: mix(self.haze, other.haze),
            fog: mix(self.fog, other.fog),
            tint: std::array::from_fn(|i| mix(self.tint[i], other.tint[i])),
            vignette: mix(self.vignette, other.vignette),
            saturation: mix(self.saturation, other.saturation),
            dark: mix(self.dark, other.dark),
            glow: mix(self.glow, other.glow),
        }
    }
}

/// Reads a color like `#ff8040` and makes it linear.
pub fn parse_color(text: &str) -> Result<[f32; 3], String> {
    let digits = text.strip_prefix('#').filter(|d| d.len() == 6);
    let number = digits.and_then(|d| u32::from_str_radix(d, 16).ok());
    let number = number.ok_or_else(|| format!("`{text}` is not a color like #ff8040"))?;
    Ok(from_screen(
        [16, 8, 0].map(|shift| (number >> shift & 0xFF) as f32 / 255.0),
    ))
}

/// Writes a linear color as [`parse_color`] reads it.
pub fn write_color(color: [f32; 3]) -> String {
    let [r, g, b] = to_screen(color).map(|c| (c * 255.0).round() as u8);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// A linear color as screens expect it (sRGB), from 0 to 1.
pub fn to_screen(color: [f32; 3]) -> [f32; 3] {
    color.map(|c| {
        let c = c.clamp(0.0, 1.0);
        if c <= 0.003_130_8 {
            c * 12.92
        } else {
            1.055 * c.powf(1.0 / 2.4) - 0.055
        }
    })
}

/// The opposite of [`to_screen`].
pub fn from_screen(color: [f32; 3]) -> [f32; 3] {
    color.map(|c| {
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_are_read_and_made_linear() {
        assert_eq!(parse_color("#ff0000"), Ok([1.0, 0.0, 0.0]));
        assert!((parse_color("#808080").unwrap()[0] - 0.2159).abs() < 1e-3);
        for text in ["#ff8040", "#000000", "#0a0b0c", "#fefdfc", "#7f8081"] {
            assert_eq!(write_color(parse_color(text).unwrap()), text);
        }
        for bad in ["ff0000", "#ff00", "#gg0000", ""] {
            assert!(parse_color(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn moods_blend_without_pulling_in_unused_colors() {
        let purple = Mood {
            sky: [0.5, 0.0, 1.0, 0.8],
            ..Mood::default()
        };
        let halfway = Mood::default().towards(&purple, 0.5);
        assert_eq!(halfway.sky, [0.5, 0.0, 1.0, 0.4]);
        assert_eq!(purple.towards(&purple, 0.3), purple);
    }
}
