//! Particles in the game. Every file in `assets/particles` is an effect with its name. `build.rs` lists
//! them for those who have no such folder, and `assets` finds new ones.

use brick_core::Config;
use brick_core::math::smoothstep;
use brick_gen::stage;
use brick_particles::Effect;
use brick_render::{Place, Renderer, SourceId};
use brick_world::{Scale, Voxel, materials};

/// Names and contents of all effects, in the order of their names.
pub const FILES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/effects.rs"));

/// The place of an effect in the list.
fn find(effects: &[Effect], name: &str) -> Option<usize> {
    effects.iter().position(|effect| effect.name == name)
}

/// Fills the air with what the weather brings.
pub fn show_weather(renderer: &mut Renderer, config: &Config) {
    if let Some(snow) = find(renderer.effects(), "snow") {
        renderer.set_air(snow, config.snow);
    }
}

/// Seconds between two bursts, and for a sword to be swung to one side and back.
const PAUSE: f32 = 2.5;
const SWING: f32 = 1.5;
/// How far the hand is above the stand, and the middle of the blade from the hand, in meters.
const HAND: f32 = 0.45;
const BLADE: f32 = 0.33;
/// What bursts are made of, one after the other.
const BROKEN: [Voxel; 4] = [
    materials::STONE,
    materials::GRASS,
    materials::RED_SAND,
    materials::CRYSTAL,
];

/// How the source of an effect moves, when it is only shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    /// Stands still.
    Rest,
    /// Is swung like a sword, for what leaves something behind where it moves.
    Swing,
    /// Goes off again and again.
    Burst,
    /// Faces the viewer, for a ring with something in it.
    Face,
    Circle,
    /// Falls from above.
    Drop,
}

impl Act {
    /// The one that suits an effect.
    pub fn of(effect: &Effect) -> Self {
        let any = |has: fn(&brick_particles::Numbers) -> bool| {
            effect.layers.iter().any(|layer| has(&layer.numbers))
        };
        if any(|n| n.per_meter > 0.0) {
            Self::Swing
        } else if !any(|n| n.per_second > 0.0) {
            Self::Burst
        } else if effect.name.starts_with("portal") {
            Self::Face
        } else {
            Self::Rest
        }
    }

    /// Where the source is after some time, and which way it points. `stand` is what it is shown on, in
    /// meters.
    pub fn place(self, [x, y, z]: [f64; 3], seconds: f32, bursts: u32, scale: Scale) -> Place {
        let ([dx, dy, dz], axis) = match self {
            Self::Rest => ([0.0, 0.05, 0.0], [0.0, 1.0, 0.0]),
            Self::Burst => ([0.0, 0.2, 0.0], [0.0, 1.0, 0.0]),
            Self::Face => ([0.0, 0.65, 0.0], [0.0, 0.0, 1.0]),
            Self::Swing => {
                // Waits on one side, comes down fast, and waits on the other.
                let turn = (seconds / SWING).rem_euclid(2.0);
                let across = smoothstep(0.55, 0.85, turn) - smoothstep(1.55, 1.85, turn);
                let (sin, cos) = (1.25 - 2.5 * across).sin_cos();
                let axis = [sin, cos, 0.35];
                let [ax, ay, az] = axis.map(|a| a * BLADE);
                ([ax, HAND + ay, az], axis)
            }
            Self::Circle => {
                let (sin, cos) = (seconds * 2.6).sin_cos();
                ([0.55 * cos, 0.35, 0.55 * sin], [0.0, 1.0, 0.0])
            }
            Self::Drop => {
                let fallen = seconds.rem_euclid(1.6).min(0.6) / 0.6;
                let height = 0.05 + 1.5 * (1.0 - fallen * fallen);
                ([0.0, height, 0.0], [0.0, 1.0, 0.0])
            }
        };
        let at = [x + f64::from(dx), y + f64::from(dy), z + f64::from(dz)];
        Place {
            at: at.map(|c| c / f64::from(scale.meters())),
            axis,
            material: BROKEN[bursts as usize % BROKEN.len()],
            ..Place::default()
        }
    }
}

/// The middle of the top of the stand in the middle of the testing ground, in meters.
pub fn middle_stand() -> [f32; 3] {
    let stands = stage::stands();
    stands[stands.len() / 2]
}

struct Exhibit {
    effect: usize,
    act: Act,
    /// In meters.
    stand: [f32; 3],
    source: Option<SourceId>,
    bursts: u32,
}

/// Shows all effects on the stands of the testing ground, or a single one in the middle.
#[derive(Default)]
pub struct Show {
    exhibits: Option<Vec<Exhibit>>,
    seconds: f32,
    only: Option<String>,
}

impl Show {
    pub fn new(only: Option<String>, effects: &[Effect]) -> Result<Self, String> {
        if let Some(name) = only.as_ref().filter(|name| find(effects, name).is_none()) {
            return Err(format!("there is no effect `{name}`"));
        }
        Ok(Self {
            only,
            ..Self::default()
        })
    }

    /// Starts over, for when the world was built anew and all sources are gone.
    pub fn restart(&mut self) {
        self.exhibits = None;
        self.seconds = 0.0;
    }

    fn set_up(&self, effects: &[Effect]) -> Vec<Exhibit> {
        let stands = stage::stands();
        let wanted = |name: &str| self.only.as_ref().is_none_or(|only| only == name);
        let shown = effects.iter().enumerate();
        let shown: Vec<_> = shown
            .filter(|(_, effect)| !effect.is_air() && wanted(&effect.name))
            .collect();
        // Around the middle.
        let first = stands.len().saturating_sub(shown.len()) / 2;
        let places = stands.into_iter().skip(first);
        let exhibits = shown.into_iter().zip(places);
        exhibits
            .map(|((number, effect), stand)| Exhibit {
                effect: number,
                act: Act::of(effect),
                stand,
                source: None,
                bursts: 0,
            })
            .collect()
    }

    pub fn update(
        &mut self,
        renderer: &mut Renderer,
        (config, scale): (&Config, Scale),
        seconds: f32,
    ) {
        self.seconds += seconds;
        let mut exhibits = match self.exhibits.take() {
            Some(exhibits) => exhibits,
            None => self.set_up(renderer.effects()),
        };
        for (i, exhibit) in exhibits.iter_mut().enumerate() {
            let stand = exhibit.stand.map(f64::from);
            let place = exhibit
                .act
                .place(stand, self.seconds, exhibit.bursts, scale);
            if exhibit.act == Act::Burst {
                // Not all at the same time.
                let turns = (self.seconds + i as f32 * 0.6) / PAUSE + 0.8;
                if turns as u32 > exhibit.bursts {
                    exhibit.bursts = turns as u32;
                    renderer.burst(exhibit.effect, &place, config);
                }
            } else if let Some(source) = exhibit.source {
                renderer.move_to(source, &place);
            } else {
                exhibit.source = Some(renderer.start(exhibit.effect, &place, config));
            }
        }
        self.exhibits = Some(exhibits);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brick_particles::tables;
    use brick_world::{DEFAULT_MATERIALS, parse_materials};

    #[test]
    fn the_included_effects_are_valid() {
        let effects: Vec<Effect> = FILES
            .iter()
            .map(|(name, text)| Effect::parse(name, text).unwrap_or_else(|e| panic!("{name}: {e}")))
            .collect();
        assert!(tables(&effects, &parse_materials(DEFAULT_MATERIALS).unwrap()).is_ok());
        let find = |name| find(&effects, name);
        assert!(find("snow").is_some());
        assert!(find("nonsense").is_none());
        // Every one of them has a stand.
        let stands = stage::stands().len();
        assert!(effects.iter().filter(|effect| !effect.is_air()).count() <= stands);
        assert_eq!(Show::default().set_up(&effects).len(), effects.len() - 1);
        assert_eq!(
            Act::of(&effects[find("burning_sword").unwrap()]),
            Act::Swing
        );
        assert_eq!(Act::of(&effects[find("explosion").unwrap()]), Act::Burst);
    }
}
