//! What leads the player to a waypoint while playing: a strip with the directions at the top, a
//! picture where the waypoint is, and short notes.

use crate::map::{describe_distance, distance, label};
use crate::waypoints::{ICONS, Waypoint, Waypoints};
use brick_gen::Terrain;
use brick_render::Camera;
use brick_ui::{Align, Color, Fill, Rect, Style, Ui, theme};
use std::f32::consts::{PI, TAU};

/// Closer than this, in meters, the player has arrived.
const ARRIVED: f64 = 2.5;
/// Further away than this from every target, one can arrive again.
const LEFT: f64 = 5.0;
const NOTE_SECONDS: f32 = 3.5;
const FADE: f32 = 0.4;
/// The strip: its width in points, and how much of the way around it shows, in radians.
const STRIP: f32 = 380.0;
const STRIP_ANGLE: f32 = 2.4;
const TOP: f32 = 30.0;
/// Pictures of waypoints stay this far from the edges of the window.
const MARGIN: f32 = 46.0;
/// How high above the ground pictures float, in meters.
const ABOVE: f64 = 2.2;

#[derive(Default)]
pub struct Guide {
    /// What to tell the player, and for how many more seconds.
    note: Option<(String, f32)>,
    /// Where the target is that heights below are about.
    known: Option<[f64; 2]>,
    /// Height of the ground at the target, in meters.
    ground: f64,
    /// Whether the player was far enough away since the target was chosen.
    was_away: bool,
}

/// Where the camera is, in meters.
fn eye(camera: &Camera, terrain: &Terrain) -> [f64; 3] {
    let meters = f64::from(terrain.settings().scale.meters());
    camera.position.map(|c| c * meters)
}

impl Guide {
    /// For when the land has changed.
    pub fn forget_land(&mut self) {
        self.known = None;
    }

    pub fn tell(&mut self, text: String) {
        self.note = Some((text, NOTE_SECONDS));
    }

    /// Looks whether the player has arrived. Returns true in the moment that they do, and the way
    /// there is over.
    pub fn update(
        &mut self,
        terrain: &Terrain,
        camera: &Camera,
        points: &mut Waypoints,
        seconds: f32,
    ) -> bool {
        if let Some((_, left)) = &mut self.note {
            *left -= seconds;
        }
        self.note.take_if(|(_, left)| *left <= 0.0);
        let Some(target) = points.target() else {
            self.known = None;
            return false;
        };
        if self.known != Some(target.at) {
            self.known = Some(target.at);
            self.ground = ground_at(terrain, target.at);
            self.was_away = false;
        }
        let [x, _, z] = eye(camera, terrain);
        let away = distance([x, z], target.at);
        self.was_away |= away > LEFT;
        if away > ARRIVED || !self.was_away {
            return false;
        }
        self.tell(format!("Angekommen: {}", target.name));
        points.set_target(None);
        true
    }

    /// Where the light on the target stands, in voxels, and its color as on screen. `None` without
    /// a target.
    pub fn beacon(&self, terrain: &Terrain, points: &Waypoints) -> Option<([f64; 3], [f32; 3])> {
        let target = points.target()?;
        self.known?;
        let meters = f64::from(terrain.settings().scale.meters());
        let [x, z] = target.at;
        let at = [x, self.ground, z].map(|c| c / meters);
        Some((at, ICONS[target.icon].color))
    }

    pub fn show(
        &self,
        ui: &mut Ui,
        terrain: &Terrain,
        camera: &Camera,
        points: &Waypoints,
        size: (f32, f32),
    ) {
        if let Some(target) = points.target().filter(|_| self.known.is_some()) {
            let eye = eye(camera, terrain);
            show_strip(ui, camera, eye, target, size);
            self.show_target(ui, camera, eye, target, size);
        }
        if let Some((text, left)) = &self.note {
            let opacity = (left / FADE).min(1.0);
            show_note(ui, text, size, opacity);
        }
    }

    /// The picture where the target is, or at the edge of the window in its direction.
    fn show_target(
        &self,
        ui: &mut Ui,
        camera: &Camera,
        eye: [f64; 3],
        target: &Waypoint,
        (width, height): (f32, f32),
    ) {
        let [x, z] = target.at;
        let away = distance([eye[0], eye[2]], target.at);
        let offset = [x - eye[0], self.ground + ABOVE - eye[1], z - eye[2]].map(|c| c as f32);
        let along = |axis: [f32; 3]| (0..3).map(|a| offset[a] * axis[a]).sum::<f32>();
        let (forward, right) = (camera.forward(), camera.right());
        let depth = along(forward.to_array());
        let half = (camera.fov * 0.5).tan();
        let aside = along(right.to_array());
        let up = along(right.cross(forward).to_array());
        // Relative to the middle, in halves of the window's height.
        let scale = height * 0.5;
        let limit = [width * 0.5 - MARGIN, height * 0.5 - MARGIN];
        let depth_or_near = depth.max(0.05);
        let mut at = [
            aside / (depth_or_near * half) * scale,
            -up / (depth_or_near * half) * scale,
        ];
        if depth <= 0.05 {
            // Behind the player. Points to the side that is the shorter way around.
            at = [aside.signum() * 1e5, 0.0];
        }
        let out = (at[0] / limit[0]).abs().max((at[1] / limit[1]).abs());
        let is_seen = out <= 1.0;
        if !is_seen {
            at = at.map(|c| c / out);
        }
        let at = [width * 0.5 + at[0], height * 0.5 + at[1]];
        let icon = &ICONS[target.icon];
        let side = if is_seen { 27.0 } else { 22.0 };
        // In the way as little as possible, when looking right at it.
        let to_middle = (at[0] - width * 0.5).hypot(at[1] - height * 0.5);
        let opacity = if to_middle < 40.0 && away < 60.0 {
            0.45
        } else {
            1.0
        };
        let backing = Fill {
            color: [0.05, 0.055, 0.08, 0.55 * opacity],
            border: [icon.color[0], icon.color[1], icon.color[2], 0.9 * opacity],
            border_width: 1.5,
            radius: 9.0,
            softness: 0.0,
        };
        let frame = side + 12.0;
        let area = Rect::new(at[0] - frame * 0.5, at[1] - frame * 0.5, frame, frame);
        ui.painter.rect(area, backing);
        icon.draw(&mut ui.painter, area.inset(6.0), opacity);
        let below = [at[0], at[1] + frame * 0.5 + 13.0];
        label(ui, &describe_distance(away), below, opacity);
        if is_seen && to_middle < 90.0 && !target.name.is_empty() {
            let above = [at[0], at[1] - frame * 0.5 - 13.0];
            label(ui, &target.name, above, 1.0);
        }
    }
}

/// The surface at a place, in meters.
fn ground_at(terrain: &Terrain, at: [f64; 2]) -> f64 {
    let meters = f64::from(terrain.settings().scale.meters());
    let [x, z] = at.map(|c| (c / meters).floor() as i32);
    f64::from(terrain.height(x, z).max(0)) * meters
}

/// The directions around the player, with the target among them.
fn show_strip(
    ui: &mut Ui,
    camera: &Camera,
    eye: [f64; 3],
    target: &Waypoint,
    (width, _): (f32, f32),
) {
    const NAMES: [&str; 8] = ["N", "NO", "O", "SO", "S", "SW", "W", "NW"];
    let strip = STRIP.min(width - 40.0);
    let middle = width * 0.5;
    // Where a direction is on the strip, and how well one can see it.
    let place = |angle: f32| {
        let off = (angle - camera.yaw + PI).rem_euclid(TAU) - PI;
        let share = off / (STRIP_ANGLE * 0.5);
        let fade = ((1.0 - share.abs()) * 3.5).clamp(0.0, 1.0);
        (middle + share * strip * 0.5, share, fade)
    };
    let painter = &mut ui.painter;
    let [r, g, b, a] = theme::PANEL.color;
    let backing = Fill {
        color: [r, g, b, a * 0.55],
        radius: 14.0,
        ..Fill::default()
    };
    let area = Rect::new(middle - strip * 0.5, TOP - 14.0, strip, 28.0);
    painter.rect(area, backing);
    for i in 0..24 {
        let (x, _, fade) = place(i as f32 * TAU / 24.0);
        if fade <= 0.0 {
            continue;
        }
        if i % 3 == 0 {
            let is_main = i % 6 == 0;
            let style = if is_main { Style::Strong } else { Style::Small };
            let color: Color = [1.0, 1.0, 1.0, fade * if is_main { 0.95 } else { 0.55 }];
            painter.text(NAMES[i / 3], [x, TOP], style, Align::Center, color);
        } else {
            let fill = Fill {
                color: [1.0, 1.0, 1.0, 0.28 * fade],
                ..Fill::default()
            };
            painter.rect(Rect::new(x - 0.75, TOP - 3.0, 1.5, 6.0), fill);
        }
    }
    let angle = ((target.at[0] - eye[0]) as f32).atan2(-(target.at[1] - eye[2]) as f32);
    let (_, share, _) = place(angle);
    let x = middle + share.clamp(-1.0, 1.0) * (strip * 0.5 - 10.0);
    let icon = &ICONS[target.icon];
    let side = 18.0;
    let backing = Fill {
        color: [0.05, 0.055, 0.08, 0.95],
        radius: 6.0,
        ..Fill::default()
    };
    let area = Rect::new(x - side * 0.5, TOP - side * 0.5, side, side);
    painter.rect(area.inset(-4.0), backing);
    icon.draw(painter, area, 1.0);
}

fn show_note(ui: &mut Ui, text: &str, (width, height): (f32, f32), opacity: f32) {
    let faded = |color: Color| [color[0], color[1], color[2], color[3] * opacity];
    let painter = &mut ui.painter;
    let wide = painter.measure(text, Style::Title) + 44.0;
    let area = Rect::new((width - wide) * 0.5, height * 0.17, wide, 44.0);
    let fill = Fill {
        color: faded(theme::PANEL.color),
        border: faded(theme::PANEL.border),
        radius: 22.0,
        ..theme::PANEL
    };
    painter.rect(area, fill);
    let at = [width * 0.5, area.y + 22.0];
    painter.text(text, at, Style::Title, Align::Center, faded(theme::TEXT));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::waypoints::FLAG;

    fn camera_at(terrain: &Terrain, x: f64) -> Camera {
        let meters = f64::from(terrain.settings().scale.meters());
        Camera {
            position: [x / meters, 0.0, 0.0],
            yaw: 0.0,
            pitch: 0.0,
            fov: 1.2,
        }
    }

    #[test]
    fn one_arrives_only_after_a_walk() {
        let terrain = Terrain::with_seed(1);
        let mut points = Waypoints::default();
        for x in [0.0, 100.0] {
            points.add(Waypoint {
                icon: FLAG,
                at: [x, 0.0],
                name: "Ziel".into(),
            });
        }
        let mut guide = Guide::default();
        let mut go = |points: &mut Waypoints, x| {
            guide.update(&terrain, &camera_at(&terrain, x), points, 0.1)
        };
        // Right where one stands.
        points.set_target(Some(0));
        assert!(!go(&mut points, 0.5));
        points.set_target(Some(1));
        for x in [1.0, 50.0, 97.0] {
            assert!(!go(&mut points, x));
        }
        assert!(points.target().is_some());
        assert!(go(&mut points, 98.0));
        assert!(points.target().is_none());
        assert!(!go(&mut points, 98.0));
    }
}
