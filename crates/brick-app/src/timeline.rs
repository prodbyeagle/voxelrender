//! The timeline in the debug menu: when work ran on each thread over the last seconds, like the
//! waterfall in a browser's network tools. Below it, the most recent work with its duration.

use brick_core::trace::{self, Lane, Span};
use brick_ui::{Align, Color, Fill, Rect, Style, Ui, theme};
use std::time::{Duration, Instant};

/// How much time the timeline shows, up to now.
const WINDOW: Duration = Duration::from_millis(2000);
/// Width of the lane names, and the height of a lane.
const LABEL: f32 = 104.0;
const LANE_HEIGHT: f32 = 22.0;
/// Spans listed below the timeline, newest first.
const LISTED: usize = 14;
/// Bars shorter than this get no text.
const LABELED: f32 = 56.0;
const GPU: Color = [0.56, 0.80, 1.0, 1.0];

fn color(lane: Lane) -> Color {
    match lane {
        Lane::Main => theme::ACCENT,
        Lane::Generation => theme::WARNING,
        Lane::Gpu => GPU,
    }
}

fn ms(duration: Duration) -> String {
    format!("{:.1} ms", duration.as_secs_f64() * 1000.0).replace('.', ",")
}

fn name_of(span: &Span) -> String {
    match span.level {
        Some(level) => format!("{} · Ring {level}", span.name),
        None => span.name.to_string(),
    }
}

pub fn show(ui: &mut Ui) {
    let now = Instant::now();
    let earliest = now.checked_sub(WINDOW).unwrap_or(now);
    let spans = trace::spans_since(earliest);

    let area = ui.reserve(LANE_HEIGHT * Lane::ALL.len() as f32 + 6.0);
    let bars = Rect::new(area.x + LABEL, area.y, area.width - LABEL, area.height);
    let per_second = bars.width / WINDOW.as_secs_f32();
    for (row, lane) in Lane::ALL.into_iter().enumerate() {
        let y = area.y + row as f32 * LANE_HEIGHT;
        let middle = y + LANE_HEIGHT * 0.5;
        ui.painter.text(
            lane.name(),
            [area.x, middle],
            Style::Small,
            Align::Left,
            theme::TEXT_DIM,
        );
        for span in spans.iter().filter(|s| s.lane == lane) {
            let at = |t: Instant| {
                bars.x + t.saturating_duration_since(earliest).as_secs_f32() * per_second
            };
            let (left, right) = (at(span.start), at(span.end));
            let width = (right - left).max(1.5);
            let fill = Fill {
                color: color(lane),
                radius: 3.0,
                ..Fill::default()
            };
            ui.painter
                .rect(Rect::new(left, y + 3.0, width, LANE_HEIGHT - 6.0), fill);
            if width >= LABELED {
                let text = name_of(span);
                ui.painter.text(
                    &text,
                    [left + 4.0, middle],
                    Style::Small,
                    Align::Left,
                    [0.07, 0.07, 0.09, 1.0],
                );
            }
        }
    }

    let slowest = spans
        .iter()
        .max_by_key(|s| s.end.duration_since(s.start))
        .map(|s| (name_of(s), s.end.duration_since(s.start)));
    match slowest {
        Some((name, duration)) => ui.line(
            &format!("Längster Vorgang, letzte 2 s: {name}"),
            &ms(duration),
        ),
        None => ui.line("Letzte 2 s", "nichts gerechnet"),
    }

    let mut latest: Vec<&Span> = spans.iter().collect();
    latest.sort_by_key(|s| std::cmp::Reverse(s.end));
    ui.heading("Letzte Vorgänge");
    for span in latest.into_iter().take(LISTED) {
        let ago = now.saturating_duration_since(span.end);
        let left = format!("{}  ·  vor {}", name_of(span), ms(ago));
        let right = format!(
            "{}  {}",
            span.lane.name(),
            ms(span.end.duration_since(span.start))
        );
        ui.line(&left, &right);
    }
}
