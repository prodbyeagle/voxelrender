//! The timeline in the debug menu: when work ran on each thread over the last seconds, like the
//! waterfall in a browser's network tools. Below it, what each step of a frame costs on the GPU
//! while that is measured, and the most recent work with its duration.

use crate::{icons, menu};
use brick_core::Config;
use brick_core::trace::{self, Lane, Span};
use brick_ui::theme::PX;
use brick_ui::{Align, Button, Color, Fact, Fill, Group, Heading, Rect, Size, Toggle, Ui, theme};
use std::fmt::Write as _;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// How much time the timeline shows, up to now.
const WINDOW: Duration = Duration::from_millis(2000);
/// Width of the lane names, and the height of a lane.
const LABEL: f32 = 66.0 * PX;
const LANE_HEIGHT: f32 = 14.0 * PX;
/// Spans listed below the timeline, newest first.
const LISTED: usize = 14;
/// Bars shorter than this get no text.
const LABELED: f32 = 56.0;
const GPU: Color = [0.56, 0.80, 1.0, 1.0];
/// Steps on the GPU take turns with these, so that neighbors differ.
const STEP_COLORS: [Color; 4] = [
    [0.56, 0.80, 1.0, 1.0],
    [0.70, 0.62, 1.0, 1.0],
    [0.48, 0.90, 0.78, 1.0],
    [1.0, 0.70, 0.84, 1.0],
];
/// Where the last export was written, shown until the next one.
static LAST_EXPORT: Mutex<Option<String>> = Mutex::new(None);

fn color(span: &Span) -> Color {
    match span.lane {
        Lane::Main => [0.98, 0.47, 0.63, 1.0],
        Lane::Generation => theme::GOLD,
        Lane::Gpu => GPU,
        Lane::GpuSteps => {
            let hash = span.name.bytes().fold(0usize, |h, b| {
                h.wrapping_mul(31).wrapping_add(usize::from(b))
            });
            STEP_COLORS[hash % STEP_COLORS.len()]
        }
    }
}

fn ms(duration: Duration) -> String {
    format!("{:.1} ms", duration.as_secs_f64() * 1000.0).replace('.', ",")
}

/// What each step costs on the GPU in an average frame, most expensive first, in milliseconds.
/// Frames are counted on the GPU lane, so the first seconds after measuring begins come out low.
fn step_costs(spans: &[Span]) -> Vec<(&'static str, f64)> {
    let frames = spans.iter().filter(|s| s.lane == Lane::Gpu).count().max(1);
    let mut costs: Vec<(&'static str, f64)> = Vec::new();
    for span in spans.iter().filter(|s| s.lane == Lane::GpuSteps) {
        let ms = span.end.duration_since(span.start).as_secs_f64() * 1000.0;
        match costs.iter_mut().find(|(name, _)| *name == span.name) {
            Some((_, sum)) => *sum += ms,
            None => costs.push((span.name, ms)),
        }
    }
    for (_, sum) in &mut costs {
        *sum /= frames as f64;
    }
    costs.sort_by(|a, b| b.1.total_cmp(&a.1));
    costs
}

fn name_of(span: &Span) -> String {
    match span.level {
        Some(level) => format!("{} · Ring {level}", span.name),
        None => span.name.to_string(),
    }
}

/// The spans as semicolon-separated lines, with decimal commas for a German spreadsheet. Times are
/// in milliseconds, counted from `now`.
fn csv(now: Instant, spans: &[Span]) -> String {
    let mut text = String::from("Spur;Vorgang;Ring;Beginn vor Export (ms);Dauer (ms)\n");
    for span in spans {
        let level = span.level.map_or(String::new(), |l| l.to_string());
        let ago = now.saturating_duration_since(span.start).as_secs_f64() * 1000.0;
        let duration = span.end.duration_since(span.start).as_secs_f64() * 1000.0;
        let _ = writeln!(
            text,
            "{};{};{};{:.2};{:.2}",
            span.lane.name(),
            span.name,
            level,
            ago,
            duration
        );
    }
    text.replace('.', ",")
}

/// Writes every span that is kept as a CSV file on the desktop.
fn export(now: Instant) -> std::io::Result<PathBuf> {
    let since = now - trace::KEEP;
    let text = csv(now, &trace::spans_since(since));
    let seconds = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let home = PathBuf::from(std::env::var_os("HOME").unwrap_or_default());
    let path = home.join(format!("Desktop/brickstorm-ablauf-{seconds}.csv"));
    std::fs::write(&path, text)?;
    Ok(path)
}

pub fn show(ui: &mut Ui, config: &mut Config) {
    let now = Instant::now();
    let earliest = now - WINDOW;
    let spans = trace::spans_since(earliest);

    if Button::new("Bericht als CSV speichern")
        .icon(icons::DISK)
        .show(ui)
    {
        let result = match export(now) {
            Ok(path) => format!("{}", path.display()),
            Err(error) => format!("Fehler: {error}"),
        };
        *LAST_EXPORT.lock().unwrap_or_else(PoisonError::into_inner) = Some(result);
    }
    if let Some(last) = LAST_EXPORT
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
    {
        Fact::new("Zuletzt gespeichert", last).show(ui);
    }
    Group::new("").show(ui, |ui| {
        let mut measures = trace::measures_gpu_steps();
        let toggle = Toggle::new("GPU-Schritte messen", &mut measures);
        toggle.icon(icons::CLOCK).show(ui);
        if measures != trace::measures_gpu_steps() {
            trace::measure_gpu_steps(measures);
        }
    });

    Heading::new("Letzte 2 s").show(ui);
    let area = ui.reserve(LANE_HEIGHT * Lane::ALL.len() as f32 + 2.0 * PX);
    let bars = Rect::new(area.x + LABEL, area.y, area.width - LABEL, area.height);
    let mut ground = theme::WALL.fill;
    (ground.pattern, ground.color) = (Default::default(), theme::DEEP_STORM);
    (ground.radius, ground.light) = (2.0 * PX, [0.0; 4]);
    ui.painter.rect(bars, ground);
    let bars = bars.inset(PX);
    let per_second = bars.width / WINDOW.as_secs_f32();
    let dim = ui.surface().dim;
    for (row, lane) in Lane::ALL.into_iter().enumerate() {
        let y = bars.y + row as f32 * LANE_HEIGHT;
        let middle = y + LANE_HEIGHT * 0.5;
        let at = [area.x, middle];
        ui.painter
            .text(lane.name(), at, Size::Small, Align::Left, dim);
        for span in spans.iter().filter(|s| s.lane == lane) {
            let at = |t: Instant| {
                bars.x + t.saturating_duration_since(earliest).as_secs_f32() * per_second
            };
            let (left, right) = (at(span.start), at(span.end));
            let width = (right - left).max(1.5);
            let bar = Rect::new(left, y + 2.0 * PX, width, LANE_HEIGHT - 4.0 * PX);
            ui.painter.rect(bar, Fill::round(color(span), PX));
            if width >= LABELED {
                let text = name_of(span);
                ui.painter.text(
                    &text,
                    [left + 2.0 * PX, middle],
                    Size::Small,
                    Align::Left,
                    theme::INK,
                );
            }
        }
    }

    let slowest = spans
        .iter()
        .max_by_key(|s| s.end.duration_since(s.start))
        .map(|s| (name_of(s), s.end.duration_since(s.start)));
    match slowest {
        Some((name, duration)) => {
            Fact::new(&format!("Längster Vorgang: {name}"), ms(duration)).show(ui);
        }
        None => Fact::new("Längster Vorgang", "nichts gerechnet").show(ui),
    }

    if trace::measures_gpu_steps() {
        let costs = step_costs(&spans);
        let total: f64 = costs.iter().map(|(_, ms)| ms).sum();
        Group::new("GPU pro Bild, letzte 2 s").show(ui, |ui| {
            for (name, cost) in &costs {
                let share = cost / total.max(f64::EPSILON) * 100.0;
                let value = format!("{cost:.2} ms  ·  {share:.0} %").replace('.', ",");
                Fact::new(name, value).show(ui);
            }
            let total = format!("{total:.2} ms").replace('.', ",");
            Fact::new("Alle Schritte", total).show(ui);
        });
    }
    menu::show_sections(ui, config, menu::TIMELINE);
    Fact::new("Schatten, Bloom, Kantenglättung", "Seite Bild").show(ui);

    let mut latest: Vec<&Span> = spans.iter().collect();
    latest.sort_by_key(|s| std::cmp::Reverse(s.end));
    Group::new("Letzte Vorgänge").show(ui, |ui| {
        for span in latest.into_iter().take(LISTED) {
            let ago = now.saturating_duration_since(span.end);
            let left = format!("{}  ·  vor {}", name_of(span), ms(ago));
            let right = format!(
                "{}  {}",
                span.lane.name(),
                ms(span.end.duration_since(span.start))
            );
            Fact::new(&left, right).size(Size::Small).show(ui);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_cost_their_mean_per_frame() {
        let now = Instant::now();
        let span = |lane, name, ms: u64| Span {
            lane,
            name,
            level: None,
            start: now,
            end: now + Duration::from_millis(ms),
        };
        let spans = [
            span(Lane::Gpu, "GPU", 9),
            span(Lane::Gpu, "GPU", 9),
            span(Lane::GpuSteps, "Wasser", 1),
            span(Lane::GpuSteps, "Licht", 4),
            span(Lane::GpuSteps, "Wasser", 1),
            span(Lane::GpuSteps, "Licht", 2),
            span(Lane::GpuSteps, "Licht", 2),
        ];
        assert_eq!(step_costs(&spans), [("Licht", 4.0), ("Wasser", 1.0)]);
    }

    #[test]
    fn export_lists_each_span_with_its_timing() {
        let now = Instant::now();
        let span = Span {
            lane: Lane::Generation,
            name: "Füllen",
            level: Some(3),
            start: now - Duration::from_millis(40),
            end: now - Duration::from_millis(10),
        };
        let text = csv(now, &[span]);
        let mut lines = text.lines();
        assert_eq!(
            lines.next(),
            Some("Spur;Vorgang;Ring;Beginn vor Export (ms);Dauer (ms)")
        );
        let row = lines.next().unwrap();
        assert!(
            row.starts_with("Welt erzeugen;Füllen;3;40,00;30,00"),
            "{row}"
        );
    }
}
