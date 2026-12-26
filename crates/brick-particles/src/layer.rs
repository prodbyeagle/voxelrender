//! What a layer of an effect is made of.

use brick_core::config::{SWITCH, assign};
use brick_core::mood::{parse_color, write_color};
use brick_core::{Pod, settings};
use brick_world::{Voxel, find_material, materials};
use std::fmt::Write;

settings! {
    /// The numbers of a layer. A new one only has to be added here, and used in the shader, which finds
    /// it as `numbers.NAME`.
    ///
    /// One whose name ends in `_to` belongs to the one without that. Files hold both in one line, as in
    /// `fall = 0.6 1.2`, and every particle gets a value of its own in between.
    ///
    /// Layers in the air have no source: they fill everything around the camera. All others start at a
    /// source, and use other numbers.
    pub struct Numbers, NUMBERS;
    /// Where they start. See [`WORDS`].
    from = 0.0, "Woher", 0.0..4.0 / 1.0, None, &["Luft", "Kugel", "Linie", "Kasten", "Ring"];
    /// Radius of the source, or half of its length.
    reach = 0.0, "Ausdehnung", 0.0..8.0 / 0.05, Meters;
    /// In the air: share of the particles there is room for.
    amount = 1.0, "Menge", 0.0..1.0 / 0.05, Percent;
    /// In the air: which places have any. See [`WORDS`].
    within = 0.0, "Wo", 0.0..2.0 / 1.0, None, &["Überall", "Im Freien", "Unter Laub"];
    /// In the air: how far above the ground they go. At 0, there is no end.
    over_ground = 0.0, "Höhe über Boden", 0.0..20.0 / 0.1, Meters;
    /// In the air: how many there are while the sun shines, and at night.
    by_day = 1.0, "Am Tag", 0.0..1.0 / 0.05, Percent;
    by_night = 1.0, "In der Nacht", 0.0..1.0 / 0.05, Percent;
    per_second = 0.0, "Je Sekunde", 0.0..200_000.0 / 1.0, Count;
    /// For every meter that the source moves.
    per_meter = 0.0, "Je Meter", 0.0..5000.0 / 1.0, Count;
    at_once = 0.0, "Auf einmal", 0.0..200_000.0 / 1.0, Count;
    life = 1.0, "Leben", 0.05..20.0 / 0.01, Seconds;
    life_to = 1.0, "Leben bis", 0.05..20.0 / 0.01, Seconds;
    width = 2.5, "Breite", 0.25..20.0 / 0.25, Centimeters;
    width_to = 2.5, "Breite bis", 0.25..20.0 / 0.25, Centimeters;
    /// How many times as tall as wide.
    height = 1.0, "Höhe", 0.25..60.0 / 0.25, None;
    /// In the air: how much larger they get far away, where there are fewer of them. At 100 %, twice as
    /// far away means twice as large, and the air stays as full. At 0 %, it gets emptier with distance.
    grow = 1.0, "Wachsen", 0.0..1.0 / 0.05, Percent;
    /// Closer ones are left out.
    nearest = 0.3, "Abstand", 0.3..5.0 / 0.1, Meters;
    /// How much of their light comes from all sides. Solid things have a bright and a dark side, and
    /// light goes through snow.
    even = 0.0, "Durchscheinen", 0.0..1.0 / 0.05, Percent;
    /// In the air. Below 0, particles rise.
    fall = 1.0, "Fallen", -10.0..20.0 / 0.1, MetersPerSecond;
    fall_to = 1.0, "Fallen bis", -10.0..20.0 / 0.1, MetersPerSecond;
    /// How much of the wind's speed they have, or get to where there is `drag`.
    wind = 1.0, "Wind", 0.0..1.0 / 0.05, Percent;
    /// In the air: how far they sway to each side.
    sway = 0.0, "Schwanken", 0.0..2.0 / 0.05, Meters;
    /// With which they leave the source. Below 0, they fly into it.
    speed = 0.0, "Tempo", -20.0..20.0 / 0.1, MetersPerSecond;
    speed_to = 0.0, "Tempo bis", -20.0..20.0 / 0.1, MetersPerSecond;
    /// From along the axis of the source at 0 % to away from it on all sides.
    spread = 1.0, "Streuung", 0.0..1.0 / 0.05, Percent;
    /// How much of the source's own speed they have.
    take_along = 0.0, "Mitnehmen", 0.0..1.0 / 0.05, Percent;
    /// Per second. Below 0, they rise.
    gravity = 0.0, "Schwerkraft", -30.0..30.0 / 0.1, MetersPerSecond;
    /// How quickly the air slows them down.
    drag = 0.0, "Luftwiderstand", 0.0..20.0 / 0.1, None;
    /// Per second.
    swirl = 0.0, "Wirbel", 0.0..40.0 / 0.1, MetersPerSecond;
    /// See [`WORDS`].
    on_contact = 0.0, "Bei Kontakt", 0.0..3.0 / 1.0, None, &["Durch", "Weg", "Prallt", "Liegt"];
    bounce = 0.4, "Sprungkraft", 0.0..1.0 / 0.05, Percent;
    /// Light of their own, on top of what their materials have.
    glow = 0.0, "Leuchten", 0.0..40.0 / 0.5, None;
    /// Whether they move freely, and not in steps of 1.25 cm.
    smooth = 0.0, "Weich", 0.0..1.0 / 1.0, None, SWITCH;
}

/// What files say for numbers that stand for a choice.
pub const WORDS: &[(&str, &[&str])] = &[
    ("from", &["air", "ball", "line", "box", "ring"]),
    ("on_contact", &["pass", "vanish", "bounce", "stay"]),
    ("within", &["anywhere", "open", "leaves"]),
];

/// How many numbers the shader gets, filled up to whole vectors of four.
pub(crate) const ROOM: usize = NUMBERS.len().next_multiple_of(4);

/// The numbers in the order of the table, as the shader has them.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct NumbersView([f32; ROOM]);

// SAFETY: `repr(transparent)` around an array of `f32`.
unsafe impl Pod for NumbersView {}

impl From<&Numbers> for NumbersView {
    fn from(numbers: &Numbers) -> Self {
        let mut view = [0.0; ROOM];
        for (slot, number) in view.iter_mut().zip(NUMBERS) {
            *slot = number.get(numbers);
        }
        Self(view)
    }
}

/// `struct Numbers` for the shader, in the layout of `NumbersView`.
pub fn numbers_struct() -> String {
    let mut text = String::from("struct Numbers {\n");
    for number in NUMBERS {
        let _ = writeln!(text, "    float {};", number.key);
    }
    for i in NUMBERS.len()..ROOM {
        let _ = writeln!(text, "    float spare_{i};");
    }
    text + "};\n"
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Color {
    Material(Voxel),
    /// Linear, not sRGB.
    Own([f32; 3]),
}

impl Color {
    fn write(self) -> String {
        match self {
            Self::Material(voxel) => materials::NAMES[usize::from(voxel)].to_lowercase(),
            Self::Own(color) => write_color(color),
        }
    }
}

/// Without what comes from adding up steps, like the end of 3.9499998.
fn short(number: f32) -> f32 {
    (number * 1e4).round() / 1e4
}

/// How many steps of a life the shader knows.
pub(crate) const STEPS: usize = 8;

/// Something that changes over the life of a particle, in equal steps.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Curve(pub [f32; STEPS]);

impl Curve {
    pub const FLAT: Self = Self([1.0; STEPS]);

    /// Reads up to [`STEPS`] numbers. Fewer of them last longer.
    fn parse(key: &str, text: &str) -> Result<Self, String> {
        let number = |word: &str| {
            let number = word.parse().ok().filter(|n| (0.0..=100.0).contains(n));
            number.ok_or_else(|| format!("`{key}` needs numbers from 0 to 100"))
        };
        let numbers: Vec<f32> = text
            .split_whitespace()
            .map(number)
            .collect::<Result<_, _>>()?;
        if !(1..=STEPS).contains(&numbers.len()) {
            return Err(format!("`{key}` needs 1 to {STEPS} numbers"));
        }
        Ok(Self(std::array::from_fn(|i| {
            numbers[i * numbers.len() / STEPS]
        })))
    }

    /// As few numbers as say the same.
    fn write(&self) -> String {
        let shorter = |count: usize| -> Vec<f32> {
            (0..count)
                .map(|i| self.0[(i * STEPS).div_ceil(count)])
                .collect()
        };
        let is_same = |numbers: &Vec<f32>| {
            (0..STEPS).all(|i| numbers[i * numbers.len() / STEPS] == self.0[i])
        };
        let numbers = (1..=STEPS).map(shorter).find(is_same);
        let numbers = numbers.unwrap_or_else(|| self.0.to_vec());
        let words: Vec<_> = numbers.iter().map(|n| short(*n).to_string()).collect();
        words.join(" ")
    }

    /// The value at a share of the life.
    fn at(&self, share: f32) -> f32 {
        self.0[((share * STEPS as f32) as usize).min(STEPS - 1)]
    }
}

/// Particles that are all made and moved in the same way.
#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    pub name: String,
    pub numbers: Numbers,
    /// Each particle has one of them, or if it `fades`, one after the other. Without any, they have the
    /// color of what the source is made of.
    pub colors: Vec<Color>,
    pub fades: bool,
    /// Multiply the size and the glow.
    pub size: Curve,
    pub shine: Curve,
    /// Another layer whose particles they become in the end, by its place in the effect. Always one
    /// further down, so that it ends.
    pub then: Option<usize>,
}

impl Layer {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.into(),
            numbers: Numbers::default(),
            colors: Vec::new(),
            fades: false,
            size: Curve::FLAT,
            shine: Curve::FLAT,
            then: None,
        }
    }

    pub fn is_air(&self) -> bool {
        self.numbers.from == 0.0
    }

    /// Whether particles in the air only are in some places, and those have to be known.
    pub fn needs_ground(&self) -> bool {
        self.is_air() && (self.numbers.within > 0.0 || self.numbers.over_ground > 0.0)
    }

    /// Whether something of a particle changes over its life. Those in the air then live again and again.
    pub(crate) fn changes(&self) -> bool {
        self.fades || self.size != Curve::FLAT
    }

    /// How brightly a color glows, by its place in the list.
    pub(crate) fn glow(&self, color: usize) -> f32 {
        let share = if self.fades {
            (color as f32 + 0.5) / self.colors.len() as f32
        } else {
            0.0
        };
        self.numbers.glow * self.shine.at(share)
    }

    /// Writes everything that is not as usual, as [`crate::Effect::parse`] reads it. `then` is the
    /// name of the layer that comes after it.
    pub(crate) fn write(&self, then: Option<&str>) -> String {
        let mut text = format!("[{}]\n", self.name);
        let usual = Numbers::default();
        for number in NUMBERS {
            let key = number.key;
            let value = number.get(&self.numbers);
            if key.ends_with("_to") {
                continue;
            }
            let partner = NUMBERS
                .iter()
                .find(|other| other.key.strip_suffix("_to") == Some(key));
            let high = partner.map_or(value, |partner| partner.get(&self.numbers));
            let [value, high] = [value, high].map(short);
            let is_usual = value == number.get(&usual)
                && partner.is_none_or(|partner| high == partner.get(&usual));
            if is_usual {
                continue;
            }
            let words = WORDS.iter().find(|(known, _)| *known == key);
            let _ = match words {
                Some((_, words)) => writeln!(text, "{key} = {}", words[value as usize]),
                None if high != value => writeln!(text, "{key} = {value} {high}"),
                None => writeln!(text, "{key} = {value}"),
            };
        }
        for (key, curve) in [("size", self.size), ("shine", self.shine)] {
            if curve != Curve::FLAT {
                let _ = writeln!(text, "{key} = {}", curve.write());
            }
        }
        if !self.colors.is_empty() {
            let key = if self.fades { "fade" } else { "color" };
            let colors: Vec<_> = self.colors.iter().map(|color| color.write()).collect();
            let _ = writeln!(text, "{key} = {}", colors.join(" "));
        }
        if let Some(then) = then {
            let _ = writeln!(text, "then = {then}");
        }
        text
    }

    pub(crate) fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        match key {
            "color" | "fade" => {
                let color = |word: &str| {
                    if word.starts_with('#') {
                        parse_color(word).map(Color::Own)
                    } else {
                        find_material(word).map(Color::Material)
                    }
                };
                self.fades = key == "fade";
                self.colors = if value == "source" {
                    Vec::new()
                } else {
                    value
                        .split_whitespace()
                        .map(color)
                        .collect::<Result<_, _>>()?
                };
                return Ok(());
            }
            "size" => {
                self.size = Curve::parse(key, value)?;
                return Ok(());
            }
            "shine" => {
                self.shine = Curve::parse(key, value)?;
                return Ok(());
            }
            _ => {}
        }
        if let Some((_, words)) = WORDS.iter().find(|(known, _)| *known == key) {
            let place = words.iter().position(|word| *word == value);
            let place = place.ok_or_else(|| format!("`{key}` is one of {}", words.join(", ")))?;
            return assign(NUMBERS, &mut self.numbers, key, &place.to_string());
        }
        let partner = format!("{key}_to");
        if !NUMBERS.iter().any(|number| number.key == partner) {
            return assign(NUMBERS, &mut self.numbers, key, value);
        }
        let (low, high) = value.split_once(' ').unwrap_or((value, value));
        assign(NUMBERS, &mut self.numbers, key, low)?;
        assign(NUMBERS, &mut self.numbers, &partner, high.trim())
            .map_err(|e| e.replace(&partner, key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_number_can_be_read_from_a_file_and_reaches_the_shader() {
        let text = numbers_struct();
        for (i, number) in NUMBERS.iter().enumerate() {
            let mut layer = Layer::new("a");
            let before = number.get(&layer.numbers);
            let value = if before == number.max {
                number.min
            } else {
                number.max
            };
            let words = WORDS.iter().find(|(key, _)| *key == number.key);
            let line = match (number.key.strip_suffix("_to"), words) {
                (_, Some((key, words))) => (*key, words[value as usize].to_string()),
                (Some(first), _) => (first, format!("{before} {value}")),
                _ => (number.key, value.to_string()),
            };
            layer.set(line.0, &line.1).unwrap();
            assert_eq!(number.get(&layer.numbers), value, "{}", number.key);
            assert_eq!(NumbersView::from(&layer.numbers).0[i], value);
            let place = text.lines().nth(i + 1).unwrap();
            assert_eq!(place.trim(), format!("float {};", number.key));
            // And back into a file.
            let mut read = Layer::new("a");
            for line in layer.write(None).lines().skip(1) {
                let (key, value) = line.split_once(" = ").unwrap();
                read.set(key, value).unwrap();
            }
            assert_eq!(read, layer, "{}", number.key);
        }
    }

    #[test]
    fn choices_have_a_word_for_every_name() {
        for (key, words) in WORDS {
            let number = NUMBERS.iter().find(|number| number.key == *key).unwrap();
            assert_eq!(number.names.len(), words.len(), "{key}");
            assert_eq!(number.max as usize + 1, words.len(), "{key}");
        }
    }

    #[test]
    fn curves_last_a_whole_life() {
        let curve = Curve::parse("size", "1 0.5").unwrap();
        assert_eq!(curve.0, [1.0, 1.0, 1.0, 1.0, 0.5, 0.5, 0.5, 0.5]);
        assert_eq!(
            (curve.at(0.0), curve.at(0.49), curve.at(1.0)),
            (1.0, 1.0, 0.5)
        );
        assert_eq!(curve.write(), "1 0.5");
        for text in [
            "1",
            "1 0.5 0",
            "0.5 1 1 0.5",
            "1 0.9 0.8 0.7 0.6 0.5 0.4 0.3",
        ] {
            let curve = Curve::parse("size", text).unwrap();
            assert_eq!(Curve::parse("size", &curve.write()), Ok(curve), "{text}");
        }
        assert_eq!(short(3.949_999_8), 3.95);
        assert!(Curve::parse("size", "").is_err());
        assert!(Curve::parse("size", "1 1 1 1 1 1 1 1 1").is_err());
        assert!(Curve::parse("size", "-1").is_err());
    }
}
