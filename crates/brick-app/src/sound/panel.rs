//! Shows what can be heard and why, and plays sounds on request.

use super::{Bus, Note, SHOWN, Sound, Sounds};
use crate::menu::small_buttons;
use brick_ui::theme::PX;
use brick_ui::{Align, Dropdown, Fill, Group, Heading, Rect, Size, Toggle, Ui, faded, theme};

const WIDTH: f32 = 220.0 * PX;
const RADAR: f32 = 84.0 * PX;
/// Meters from the middle of the radar to its edge.
const RADAR_REACH: f32 = 50.0;
const LINE: f32 = 10.0 * PX;
const MOST_LINES: usize = 11;
const SOUNDS_PER_ROW: usize = 3;

/// The choices that are only there for trying things out.
#[derive(Default)]
pub struct Debug {
    /// Whether the panel is there.
    pub visible: bool,
    /// Pretends to be under water, or in a cave.
    pub water: bool,
    pub cave: bool,
    pub muted: [bool; 4],
    /// The only bus that can be heard, counted from 1. 0 for all.
    pub solo: usize,
    /// To be played next.
    pub play: Option<Sound>,
}

/// The part of the debug menu about sound.
pub fn show_controls(ui: &mut Ui, debug: &mut Debug) {
    Group::new("Ton testen").show(ui, |ui| {
        Toggle::new("Ton-Anzeige", &mut debug.visible).show(ui);
        Toggle::new("Wie unter Wasser", &mut debug.water).show(ui);
        Toggle::new("Wie in einer Höhle", &mut debug.cave).show(ui);
        let buses = ["Alle", "Welt", "Wasser", "Körper", "Menü"];
        Dropdown::new("Solo", &buses, &mut debug.solo).show(ui);
        for (name, muted) in buses[1..].iter().zip(&mut debug.muted) {
            Toggle::new(&format!("Stumm: {name}"), muted).show(ui);
        }
    });
    Heading::new("Klänge abspielen").show(ui);
    let labels = Sound::ALL.iter().map(|sound| (sound.recipe().label, None));
    if let Some(i) = small_buttons(ui, SOUNDS_PER_ROW, labels) {
        debug.play = Some(Sound::ALL[i]);
    }
}

/// Draws the panel at the left edge of the window, with its upper edge at some height.
pub fn show_panel(ui: &mut Ui, sounds: &mut Sounds, y: f32) {
    let x = theme::MARGIN;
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
    let quieter = |note: &Note| note.gain * (1.0 - note.age / SHOWN);
    notes.sort_by(|a, b| quieter(b).total_cmp(&quieter(a)));
    notes.truncate(MOST_LINES);

    let height = 82.0 + RADAR + 12.0 + LINE * MOST_LINES as f32 + theme::PADDING;
    let area = Rect::new(x, y, WIDTH, height);
    ui.painter.rect(area, theme::GLASS.fill);
    let (left, right) = (x + theme::PADDING, x + WIDTH - theme::PADDING);
    let mut top = y + 20.0;
    let mut line = |ui: &mut Ui, name: &str, value: &str| {
        let painter = &mut ui.painter;
        let dim = theme::MIST;
        painter.text(name, [left, top], Size::Small, Align::Left, dim);
        painter.text(value, [right, top], Size::Small, Align::Right, theme::WHITE);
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
        ui.painter.rect(track, Fill::plain(theme::DEEP_STORM));
        let color = if peak > 0.9 {
            theme::BRICK
        } else {
            theme::GOLD
        };
        ui.painter.rect(filled, Fill::plain(color));
        top += 9.0;
    }
    top += 4.0;
    radar(ui, &notes, sounds.impression.yaw, [left, top]);

    let seen = sounds.impression;
    let (name_x, mut row) = (left + RADAR + 14.0, top + 8.0);
    let water = format!("{:.1} m", seen.depth).replace('.', ",");
    let echo = format!("{:.1} s", seen.echo_seconds).replace('.', ",");
    let walls = match seen.closed {
        0.0..0.01 => "–".into(),
        _ => format!("{:.0} m", seen.size),
    };
    let ground = seen.ground.map_or("–", |sound| sound.recipe().label);
    for (name, value) in [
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
        let dim = theme::MIST;
        painter.text(name, [name_x, row], Size::Small, Align::Left, dim);
        painter.text(
            &value,
            [right, row],
            Size::Small,
            Align::Right,
            theme::WHITE,
        );
        row += 11.0 * PX;
    }

    let mut row = top + RADAR + 16.0;
    for note in &notes {
        let fade = 1.0 - note.age / SHOWN * 0.8;
        let distance = note.at.iter().map(|c| c * c).sum::<f32>().sqrt();
        let distance = match distance {
            0.0..0.5 => "ringsum".into(),
            _ => format!("{distance:.0} m"),
        };
        let dull = format!("{:.1} kHz", note.cutoff / 1000.0).replace('.', ",");
        let painter = &mut ui.painter;
        let [text, dim] = [theme::WHITE, theme::MIST].map(|color| faded(color, fade));
        let name = note.sound.recipe().label;
        painter.text(name, [left, row], Size::Small, Align::Left, text);
        let column = |share: f32| left + (right - left) * share;
        painter.text(
            &distance,
            [column(0.58), row],
            Size::Small,
            Align::Right,
            dim,
        );
        painter.text(&dull, [column(0.80), row], Size::Small, Align::Right, dim);
        let gain = percent(note.gain);
        painter.text(&gain, [right, row], Size::Small, Align::Right, text);
        row += LINE;
    }
}

/// Where everything is, seen from above, with what is ahead at the top.
fn radar(ui: &mut Ui, notes: &[Note], yaw: f32, [x, y]: [f32; 2]) {
    let middle = [x + RADAR * 0.5, y + RADAR * 0.5];
    let area = Rect::new(x, y, RADAR, RADAR);
    ui.painter.rect(
        area,
        Fill {
            border: theme::INK,
            border_width: PX,
            ..Fill::round(theme::DEEP_STORM, RADAR * 0.5)
        },
    );
    let accent = theme::GOLD;
    let mut mark = |at: [f32; 2], size: f32, color| {
        let mark = Rect::new(at[0] - size * 0.5, at[1] - size * 0.5, size, size);
        ui.painter.rect(mark, Fill::round(color, size * 0.5));
    };
    mark([middle[0], y + 7.0], 3.0, theme::MIST);
    mark(middle, 5.0, theme::WHITE);
    let (sin, cos) = yaw.sin_cos();
    for note in notes {
        let [dx, _, dz] = note.at;
        let distance = dx.hypot(dz);
        if distance < 0.5 {
            continue;
        }
        let (right, ahead) = (dx * cos + dz * sin, dx * sin - dz * cos);
        // Close things get more room than distant ones.
        let reach = (distance / RADAR_REACH).min(1.0).sqrt() * RADAR * 0.47 / distance;
        let at = [middle[0] + right * reach, middle[1] - ahead * reach];
        let color = match note.sound.bus() {
            Bus::Water => [0.45, 0.75, 1.0, 1.0],
            Bus::World => [0.6, 0.95, 0.6, 1.0],
            _ => accent,
        };
        mark(at, 4.0 + 8.0 * note.gain.sqrt().min(1.0), color);
    }
}
