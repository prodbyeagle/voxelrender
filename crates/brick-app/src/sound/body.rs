//! What the player's own body can be heard doing.

use super::bank::Sound;

/// Steps per second when walking, at what speed that is, in m/s, for somebody 1.8 m tall.
const STEPS: f32 = 2.35;
const WALK: f32 = 4.0;
const STROKES: f32 = 0.95;
/// Nobody hears the landing of hops that are shorter than this many seconds.
const HOP: f32 = 0.12;
/// Who was out of the water for less than this many seconds was only bobbing up and down.
const BOB: f32 = 0.7;

/// How the body stands and moves. Lengths are in meters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Footing {
    /// The middle of the soles.
    pub soles: [f64; 3],
    pub height: f32,
    pub on_ground: bool,
    pub swimming: bool,
    /// Upward, in m/s.
    pub rise: f32,
    /// What steps sound like here, if one can tell.
    pub ground: Option<Sound>,
    /// Whether the feet are in water, or in plants.
    pub wading: bool,
    pub in_plants: bool,
}

/// `force` is 1 for walking, and for falling from about the body's own height.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Step { sound: Sound, force: f32 },
    Rustle { force: f32 },
    Jump,
    Land { sound: Sound, force: f32 },
    Splash { force: f32 },
    Stroke { force: f32 },
}

pub struct Body {
    last: Option<Footing>,
    /// How far the next step or stroke has come, from 0 to 1.
    stride: f32,
    airborne: f32,
    /// The fastest fall since leaving the ground, in m/s.
    fall: f32,
    /// Seconds since the body was last swimming.
    dry: f32,
    /// What the ground was when the feet last touched it.
    ground: Option<Sound>,
}

impl Default for Body {
    fn default() -> Self {
        Self {
            last: None,
            stride: 0.0,
            airborne: 0.0,
            fall: 0.0,
            dry: BOB,
            ground: None,
        }
    }
}

impl Body {
    /// Follows the body for a frame and tells what can be heard of it.
    pub fn follow(&mut self, now: &Footing, seconds: f32, mut hear: impl FnMut(Event)) {
        let last = self.last.replace(*now);
        self.ground = now.ground.or(self.ground);
        let Some(last) = last else { return };
        let moved = [0, 2].map(|a| (now.soles[a] - last.soles[a]) as f32);
        let distance = moved[0].hypot(moved[1]);
        // Traveling to another place is not walking.
        if seconds <= 0.0 || distance > 3.0 {
            self.stride = 0.0;
            return;
        }
        // Small bodies are slower, and take shorter steps more often.
        let size = (now.height / 1.8).max(0.05);
        let pace = distance / seconds / (WALK * size.sqrt());
        let falling_from = |speed: f32| speed / (2.0 * 25.0 * size * now.height).sqrt();

        if now.swimming {
            if self.dry >= BOB {
                hear(Event::Splash {
                    force: falling_from(self.fall.max(-last.rise)).clamp(0.15, 2.0),
                });
                self.stride = 0.5;
            }
            let effort = (pace / 0.6).min(1.5);
            if effort > 0.15 {
                self.stride += STROKES * seconds * effort.sqrt();
            }
            if self.stride >= 1.0 {
                self.stride = 0.0;
                hear(Event::Stroke { force: effort });
            }
            (self.airborne, self.fall, self.dry) = (0.0, 0.0, 0.0);
            return;
        }
        self.dry += seconds;

        if !now.on_ground {
            if last.on_ground && now.rise > 0.0 {
                hear(Event::Jump);
            }
            self.airborne += seconds;
            self.fall = self.fall.max(-now.rise);
            return;
        }
        let sound = if now.wading {
            Some(Sound::Wade)
        } else {
            self.ground
        };
        if self.airborne > HOP
            && let Some(sound) = sound
        {
            let force = falling_from(self.fall.max(-last.rise)).clamp(0.3, 3.0);
            hear(Event::Land { sound, force });
            if now.wading && force > 0.8 {
                hear(Event::Splash { force: force * 0.4 });
            }
            self.stride = 0.3;
        }
        (self.airborne, self.fall) = (0.0, 0.0);

        if pace < 0.03 {
            // The first step comes soon after setting off.
            self.stride = 0.7;
            return;
        }
        // Who is faster takes both longer steps and more of them.
        self.stride += STEPS * size.powf(-0.25) * pace.powf(0.55) * seconds;
        if self.stride >= 1.0 {
            self.stride %= 1.0;
            let force = pace.powf(0.8).clamp(0.12, 1.7);
            if let Some(sound) = sound {
                hear(Event::Step { sound, force });
            }
            if now.in_plants && !now.wading {
                hear(Event::Rustle { force });
            }
        }
    }

    /// Forgets where the body was.
    pub fn leave(&mut self) {
        *self = Self::default();
    }
}
