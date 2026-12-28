//! Effects, as the files in `assets/particles` describe them.

use crate::layer::{Color, Layer, NumbersView, STEPS};
use brick_core::Pod;
use brick_core::config::{Entry, entries};
use brick_world::{Material, materials};

/// How many colors there may be, those of the world and those of all effects. Pixels keep the number of
/// one in 10 bits.
const MOST_COLORS: usize = 1 << 10;
/// Stored particles keep the number of their layer in 8 bits, and the last one stands for none.
const MOST_LAYERS: usize = 255;

#[derive(Clone, Debug, PartialEq)]
pub struct Effect {
    pub name: String,
    pub layers: Vec<Layer>,
}

impl Effect {
    /// Reads an effect. Every layer starts with its name in brackets.
    pub fn parse(name: &str, text: &str) -> Result<Self, String> {
        let mut layers: Vec<Layer> = Vec::new();
        // Which layer becomes which. They can only be found once all of them are known.
        let mut wishes = Vec::new();
        for (line, entry) in entries(text) {
            let explain = |e: String| format!("line {line}: {e}");
            match entry.map_err(explain)? {
                Entry::Name(name) => layers.push(Layer::new(name)),
                Entry::Value(key, value) => {
                    let place = layers.len();
                    let layer = layers.last_mut();
                    let layer = layer
                        .ok_or_else(|| explain("expected a name like [flakes] first".into()))?;
                    if key == "then" {
                        wishes.push((line, place - 1, value));
                    } else {
                        layer.set(key, value).map_err(explain)?;
                    }
                }
            }
        }
        for (line, layer, next) in wishes {
            let explain = |e: &str| format!("line {line}: {e}");
            let mut after = layers.iter().skip(layer + 1);
            let found = after.position(|layer| layer.name == next);
            let found = found
                .ok_or_else(|| explain(&format!("there is no layer `{next}` further down")))?;
            let found = layer + 1 + found;
            if layers[layer].is_air() {
                return Err(explain("`then` needs a source, see `from`"));
            }
            if layers[found].is_air() {
                return Err(explain(&format!("`{next}` needs a source, see `from`")));
            }
            layers[layer].then = Some(found);
        }
        if layers.is_empty() {
            return Err("there are no layers".into());
        }
        // What is above them has a color, too.
        let bare = |layer: &&Layer| {
            layer.is_air() && layer.colors.is_empty() && layer.numbers.within != 2.0
        };
        if let Some(layer) = layers.iter().find(bare) {
            return Err(format!(
                "[{}] has no color, and no source to take it from",
                layer.name
            ));
        }
        Ok(Self {
            name: name.into(),
            layers,
        })
    }

    /// Writes it as [`Effect::parse`] reads it.
    pub fn write(&self) -> String {
        let layers = self.layers.iter().map(|layer| {
            let then = layer.then.map(|then| self.layers[then].name.as_str());
            layer.write(then)
        });
        layers.collect::<Vec<_>>().join("\n")
    }

    /// Whether all of it fills the air, and nothing starts at a source.
    pub fn is_air(&self) -> bool {
        self.layers.iter().all(Layer::is_air)
    }
}

/// How the particles of one color look. `Paint` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Paint {
    pub albedo: [f32; 3],
    pub emission: f32,
    /// How much of their light comes from all sides.
    pub even: f32,
}

// SAFETY: `repr(C)`, and all of it is `f32`s, so there is no padding.
unsafe impl Pod for Paint {}

/// `Layer` in the shader.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LayerView {
    numbers: NumbersView,
    size: [f32; STEPS],
    /// Where its colors start, and how many there are. None if the source decides.
    pub first_color: u32,
    pub colors: u32,
    fades: u32,
    /// Whether it lives again and again, in the air.
    changes: u32,
    spare: [u32; 3],
    /// The layer that comes after it, or [`MOST_LAYERS`].
    then: u32,
}

// SAFETY: `repr(C)`, and every field is made of 4-byte numbers, so there is no padding.
unsafe impl Pod for LayerView {}

/// All layers of all effects for the GPU, one after the other, and all colors. The first of those are
/// the materials of the world, for particles that take the color of their source.
pub fn tables(
    effects: &[Effect],
    world: &[Material],
) -> Result<(Vec<LayerView>, Vec<Paint>), String> {
    let pure = world.iter().take(materials::NAMES.len());
    let mut paints: Vec<Paint> = pure
        .map(|material| Paint {
            albedo: material.albedo,
            emission: material.emission,
            even: 0.0,
        })
        .collect();
    let mut views = Vec::new();
    for effect in effects {
        let before = views.len();
        for layer in &effect.layers {
            views.push(LayerView {
                numbers: (&layer.numbers).into(),
                size: layer.size.0,
                first_color: paints.len() as u32,
                colors: layer.colors.len() as u32,
                fades: u32::from(layer.fades),
                changes: u32::from(layer.changes()),
                spare: [0; 3],
                then: layer.then.map_or(MOST_LAYERS, |then| before + then) as u32,
            });
            paints.extend(layer.colors.iter().enumerate().map(|(i, color)| {
                let (albedo, emission) = match *color {
                    Color::Material(voxel) => {
                        let material = world[usize::from(voxel)];
                        (material.albedo, material.emission)
                    }
                    Color::Own(albedo) => (albedo, 0.0),
                };
                Paint {
                    albedo,
                    emission: emission + layer.glow(i),
                    even: layer.numbers.even,
                }
            }));
        }
    }
    if paints.len() > MOST_COLORS {
        return Err(format!("effects have more than {MOST_COLORS} colors"));
    }
    if views.len() > MOST_LAYERS {
        return Err(format!("effects have more than {MOST_LAYERS} layers"));
    }
    Ok((views, paints))
}

#[cfg(test)]
mod tests {
    use super::*;
    use brick_world::{DEFAULT_MATERIALS, parse_materials};

    #[test]
    fn effects_have_layers_with_numbers_and_colors() {
        let text = "[a]\nfrom = line\nfall = 0.5 2\nfade = snow #ff0000  # two\nglow = 3\n\
                    shine = 1 0.5\nthen = b\n[b]\nfrom = ball\nfall = -1\ncolor = lava";
        let effect = Effect::parse("test", text).unwrap();
        let [a, b] = &effect.layers[..] else {
            panic!("two layers")
        };
        assert_eq!((a.numbers.fall, a.numbers.fall_to), (0.5, 2.0));
        assert_eq!((b.numbers.fall, b.numbers.fall_to), (-1.0, -1.0));
        assert_eq!((a.then, b.then), (Some(1), None));
        let world = parse_materials(DEFAULT_MATERIALS).unwrap();
        let effects = vec![effect; 2];
        let (layers, colors) = tables(&effects, &world).unwrap();
        let pure = materials::NAMES.len();
        assert_eq!((layers.len(), colors.len()), (4, pure + 6));
        assert_eq!(
            (layers[2].first_color, layers[2].colors),
            (pure as u32 + 3, 2)
        );
        assert_eq!((layers[2].then, layers[3].then), (3, 255));
        let lava = world[usize::from(materials::LAVA)];
        assert_eq!(colors[pure + 1].albedo, [1.0, 0.0, 0.0]);
        let written = Effect::parse("test", &effects[0].write()).unwrap();
        assert_eq!(written, effects[0]);
        let glow = [0, 1, 2].map(|i| colors[pure + i].emission);
        assert_eq!(glow, [3.0, 1.5, lava.emission]);
        assert_eq!(colors[usize::from(materials::LAVA)].albedo, lava.albedo);
        assert!(tables(&vec![effects[0].clone(); 128], &world).is_err());
    }

    #[test]
    fn mistakes_are_explained() {
        for (text, message) in [
            ("fall = 2", "line 1: expected a name like [flakes] first"),
            (
                "then = b\n[b]\nfrom = ball",
                "line 1: expected a name like [flakes] first",
            ),
            ("[a]\nfal = 2", "line 2: unknown key `fal`"),
            (
                "[a]\nfall = 1 99",
                "line 2: `fall` must be between -10 and 20",
            ),
            ("[a]\nwind = 0 1", "line 2: invalid value `0 1` for `wind`"),
            ("[a]\ncolor = snw", "line 2: unknown material `snw`"),
            (
                "[a]\nfrom = sword",
                "line 2: `from` is one of air, ball, line, box, ring",
            ),
            (
                "[a]\nsize = 1 x",
                "line 2: `size` needs numbers from 0 to 100",
            ),
            (
                "[a]\nfrom = ball\n[b]\nfrom = ball\nthen = a",
                "line 5: there is no layer `a` further down",
            ),
            (
                "[a]\nthen = b\n[b]\nfrom = ball",
                "line 2: `then` needs a source, see `from`",
            ),
            (
                "[a]\nfrom = ball\nthen = b\n[b]\ncolor = snow",
                "line 3: `b` needs a source, see `from`",
            ),
            (
                "[a]\nfall = 2",
                "[a] has no color, and no source to take it from",
            ),
            ("", "there are no layers"),
        ] {
            assert_eq!(Effect::parse("test", text).unwrap_err(), message);
        }
    }
}
