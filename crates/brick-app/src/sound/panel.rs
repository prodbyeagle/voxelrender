//! Shows what can be heard and why, and plays sounds on request.

use super::{Bus, Note, SHOWN, Sound, Sounds};
use brick_ui::{Align, Fill, Rect, Style, Ui, theme};

const WIDTH: f32 = 300.0;
const RADAR: f32 = 124.0;
/// Meters from the middle of the radar to its edge.
const RADAR_REACH: f32 = 50.0;
const LINE: f32 = 15.0;
const MOST_LINES: usize = 11;
const SOUNDS_PER_ROW: usize = 4;

/// The choices that are only there for trying things out.
#[derive(Default)]
pub struct Debug {
    /// Whether the panel is there.
    pub visible: bool,
    /// Pretends to be under water, or in a cave.
    pub water: bool,
    pub cave: bool,
    /// Turns the listener with the head, when headphones with motion sensors are connected.
    pub head: bool,
    /// Takes the head's current direction as straight ahead.
    pub recentre: bool,
    /// What there is to say about following the head.
    pub head_status: &'static str,
    pub muted: [bool; 4],
    /// The only bus that can be heard, counted from 1. 0 for all.
    pub solo: usize,
    /// To be played next.
    pub play: Option<Sound>,
}

/// The part of the debug menu about sound.
pub fn show_controls(ui: &mut Ui, debug: &mut Debug) {
    ui.switch("Ton-Anzeige", &mut debug.visible, false);
    ui.switch("Wie unter Wasser", &mut debug.water, false);
    ui.switch("Wie in einer Höhle", &mut debug.cave, false);
    ui.switch("Kopf verfolgen (AirPods)", &mut debug.head, false);
    if debug.head {
        ui.line(debug.head_status, "");
        if ui.button("Kopf neu zentrieren") {
            debug.recentre = true;
        }
    }
    let buses = ["Alle", "Welt", "Wasser", "Körper", "Menü"];
    ui.choice("Solo", &buses, &mut debug.solo, 0);
    for (name, muted) in buses[1..].iter().zip(&mut debug.muted) {
        ui.switch(&format!("Stumm: {name}"), muted, false);
    }
    ui.heading("Klänge abspielen");
    for row in Sound::ALL.chunks(SOUNDS_PER_ROW) {
        let labels: Vec<&str> = row.iter().map(|sound| sound.recipe().label).collect();
        if let Some(i) = ui.buttons(&labels) {
            debug.play = Some(row[i]);
        }
    }
}

/// Draws the panel with its top left corner at some place.
pub fn show_panel(ui: &mut Ui, sounds: &mut Sounds, [x, y]: [f32; 2]) {
    if !sounds.debug.visible {
        return;
    }
    let levels = sounds.engine.levels();
    let shown = &mut sounds.levels;
    // Fall slowly, so that one can read them.
    let peaks = [0, 1].map(|i| levels.peaks[i].max(shown.peaks[i] * 0.94));
    let load = levels.load.max(shown.load * 0.98);
    *shown = brick_audio::Levels {
        peaks,
        load,
        ..levels
    };

    let mut notes = sounds.notes.clone();
    let quieter = |note: &Note| note.gain * (1.0 - note.age / SHOWN * f32::from(!is_bed(note)));
    notes.sort_by(|a, b| quieter(b).total_cmp(&quieter(a)));
    notes.truncate(MOST_LINES);

    let height = 82.0 + RADAR + 12.0 + LINE * MOST_LINES as f32 + theme::PADDING;
    ui.backdrop(Rect::new(x, y, WIDTH, height));
    let (left, right) = (x + theme::PADDING, x + WIDTH - theme::PADDING);
    let mut top = y + 20.0;
    let mut line = |ui: &mut Ui, name: &str, value: &str| {
        let painter = &mut ui.painter;
        let dim = theme::TEXT_DIM;
        painter.text(name, [left, top], Style::Small, Align::Left, dim);
        painter.text(value, [right, top], Style::Small, Align::Right, theme::TEXT);
        top += LINE;
    };
    let percent = |share: f32| format!("{:.0} %", share * 100.0);
    let work = format!(
        "{} Stimmen   {} CPU   {} Aussetzer",
        levels.voices,
        format!("{:.1} %", load * 100.0).replace('.', ","),
        levels.late
    );
    line(ui, "Mixer", &work);
    let mut volume = percent(levels.limit);
    // Nothing has been mixed yet at 0.
    if levels.limit > 0.99 || levels.limit == 0.0 {
        volume = "aus".into();
    }
    line(ui, "Begrenzer", &volume);
    for peak in peaks {
        let track = Rect::new(left, top - 4.0, right - left, 5.0);
        let filled = Rect {
            width: track.width * peak.sqrt().min(1.0),
            ..track
        };
        let bar = |color| Fill {
            color,
            radius: 2.5,
            ..Fill::default()
        };
        ui.painter.rect(track, bar([1.0, 1.0, 1.0, 0.14]));
        let color = if peak > 0.9 {
            theme::WARNING
        } else {
            theme::ACCENT
        };
        ui.painter.rect(filled, bar(color));
        top += 9.0;
    }
    top += 4.0;
    let seen = sounds.impression;
    radar(ui, &notes, seen.yaw, seen.turned, [left, top]);

    let (name_x, mut row) = (left + RADAR + 14.0, top + 8.0);
    let water = format!("{:.1} m", seen.depth).replace('.', ",");
    let echo = format!("{:.1} s", seen.echo_seconds).replace('.', ",");
    let walls = match seen.closed {
        0.0..0.01 => "–".into(),
        _ => format!("{:.0} m", seen.size),
    };
    let ground = seen.ground.map_or("–", |sound| sound.recipe().label);
    let head = seen.turned.map_or("–".into(), |turned| {
        let degrees = turned.to_degrees().round();
        match degrees {
            0.0 => "geradeaus".into(),
            1.0.. => format!("{degrees:.0}° rechts"),
            _ => format!("{:.0}° links", -degrees),
        }
    });
    for (name, value) in [
        ("Kopf", head),
        ("Geschlossen", percent(seen.closed)),
        ("Wände", walls),
        ("Hall", echo),
        (
            "Unter Wasser",
            if seen.under_water {
                water
            } else {
                "nein".into()
            },
        ),
        ("Nacht", percent(seen.night)),
        ("Wind", format!("{:.0} m/s", seen.wind)),
        ("Boden", ground.into()),
    ] {
        let painter = &mut ui.painter;
        let dim = theme::TEXT_DIM;
        painter.text(name, [name_x, row], Style::Small, Align::Left, dim);
        painter.text(
            &value,
            [right, row],
            Style::Small,
            Align::Right,
            theme::TEXT,
        );
        row += LINE;
    }

    let mut row = top + RADAR + 16.0;
    for note in &notes {
        let fade = 1.0 - note.age / SHOWN * f32::from(!is_bed(note)) * 0.8;
        let distance = note.at.iter().map(|c| c * c).sum::<f32>().sqrt();
        let distance = match distance {
            0.0..0.5 => "ringsum".into(),
            _ => format!("{distance:.0} m"),
        };
        let dull = format!("{:.1} kHz", note.cutoff / 1000.0).replace('.', ",");
        let color = |c: [f32; 4]| [c[0], c[1], c[2], c[3] * fade];
        let painter = &mut ui.painter;
        let [text, dim] = [color(theme::TEXT), color(theme::TEXT_DIM)];
        let name = note.sound.recipe().label;
        painter.text(name, [left, row], Style::Small, Align::Left, text);
        let column = |share: f32| left + (right - left) * share;
        painter.text(
            &distance,
            [column(0.58), row],
            Style::Small,
            Align::Right,
            dim,
        );
        painter.text(&dull, [column(0.80), row], Style::Small, Align::Right, dim);
        let gain = percent(note.gain);
        painter.text(&gain, [right, row], Style::Small, Align::Right, text);
        row += LINE;
    }
}

/// Whether it plays all the time.
fn is_bed(note: &Note) -> bool {
    super::BEDS.contains(&note.sound)
}

/// How far to the right of the ears and ahead of them something is on the radar, in points.
/// Nothing if it is too close to have a direction.
fn on_radar([dx, _, dz]: [f32; 3], yaw: f32) -> Option<[f32; 2]> {
    let distance = dx.hypot(dz);
    if distance < 0.5 {
        return None;
    }
    let (sin, cos) = yaw.sin_cos();
    // Close things get more room than distant ones.
    let reach = (distance / RADAR_REACH).min(1.0).sqrt() * RADAR * 0.47 / distance;
    Some([(dx * cos + dz * sin) * reach, (dx * sin - dz * cos) * reach])
}

/// Where everything is, seen from above, with what is ahead of the nose at the top. So what is on
/// the right is heard on the right. If the head is followed, a mark on the rim shows the screen.
fn radar(ui: &mut Ui, notes: &[Note], yaw: f32, turned: Option<f32>, [x, y]: [f32; 2]) {
    let dot = |color, size: f32| Fill {
        color,
        radius: size,
        ..Fill::default()
    };
    let middle = [x + RADAR * 0.5, y + RADAR * 0.5];
    let area = Rect::new(x, y, RADAR, RADAR);
    ui.painter.rect(
        area,
        Fill {
            color: [1.0, 1.0, 1.0, 0.05],
            radius: RADAR * 0.5,
            border: [1.0, 1.0, 1.0, 0.16],
            border_width: 1.0,
            softness: 0.0,
        },
    );
    let mut mark = |at: [f32; 2], size: f32, color| {
        let mark = Rect::new(at[0] - size * 0.5, at[1] - size * 0.5, size, size);
        ui.painter.rect(mark, dot(color, size * 0.5));
    };
    mark([middle[0], y + 7.0], 3.0, theme::TEXT_DIM);
    mark(middle, 5.0, theme::TEXT);
    if let Some(turned) = turned {
        let (sin, cos) = turned.sin_cos();
        let rim = RADAR * 0.5;
        mark(
            [middle[0] - sin * rim, middle[1] - cos * rim],
            8.0,
            theme::ACCENT,
        );
    }
    for note in notes {
        let Some([right, ahead]) = on_radar(note.at, yaw) else {
            continue;
        };
        let at = [middle[0] + right, middle[1] - ahead];
        let color = match note.sound.bus() {
            Bus::Water => [0.45, 0.75, 1.0, 1.0],
            Bus::World => [0.6, 0.95, 0.6, 1.0],
            _ => theme::ACCENT,
        };
        mark(at, 4.0 + 8.0 * note.gain.sqrt().min(1.0), color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brick_audio::{Listener, Place};

    #[test]
    fn the_radar_shows_sounds_on_the_side_where_they_are_heard() {
        for step in 0..32 {
            // Some way the ears can point, and a sound in the north-east of them.
            let yaw = step as f32 * 0.2 - 3.0;
            let (sin, cos) = yaw.sin_cos();
            let listener = Listener {
                at: [0.0; 3],
                right: [cos, 0.0, sin],
                ahead: [sin, 0.0, -cos],
            };
            let point = [7.0, 1.0, -7.0];
            let place = Place::At {
                point,
                near: 2.0,
                far: 50.0,
            };
            let ([left, right], _) = place.ears(&listener);
            let [side, _] = on_radar(point, yaw).unwrap();
            assert_eq!(side > 0.0, right.gain > left.gain, "{yaw}");
        }
        assert!(on_radar([0.1, 5.0, 0.0], 0.0).is_none());
    }
}
