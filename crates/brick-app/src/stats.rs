//! The statistics in the corner: frame rate, GPU time, resolution and position.

use brick_core::FrameStats;
use brick_ui::{Align, Fill, Rect, Style, Ui, theme};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub const AREA: Rect = Rect::new(14.0, 14.0, 244.0, 128.0);
const INTERVAL: Duration = Duration::from_millis(400);
/// Frames in the graph, one point wide each, and the frame time at its top edge.
const GRAPH_FRAMES: usize = 212;
const GRAPH_MS: f32 = 25.0;
const GRAPH_HEIGHT: f32 = 26.0;
/// Frames slower than this are marked: below 60 per second, motion is not smooth.
const SLOW_MS: f32 = 1000.0 / 58.0;

pub struct Stats {
    pub visible: bool,
    /// Since the numbers were last updated.
    frames: FrameStats,
    gpu: FrameStats,
    due: Instant,
    recent: VecDeque<f32>,
    frame_ms: f32,
    gpu_ms: f32,
}

impl Default for Stats {
    fn default() -> Self {
        Self {
            visible: true,
            frames: FrameStats::default(),
            gpu: FrameStats::default(),
            due: Instant::now(),
            recent: VecDeque::new(),
            frame_ms: 0.0,
            gpu_ms: 0.0,
        }
    }
}

impl Stats {
    pub fn push_frame(&mut self, ms: f64) {
        self.frames.push(ms);
        if self.recent.len() == GRAPH_FRAMES {
            self.recent.pop_front();
        }
        self.recent.push_back(ms as f32);
    }

    pub fn push_gpu(&mut self, ms: f64) {
        self.gpu.push(ms);
    }

    /// Draws the panel. `details` are the lines at the bottom.
    pub fn show(&mut self, ui: &mut Ui, details: [&str; 2]) {
        let now = Instant::now();
        if now >= self.due
            && let (Some(frames), Some(gpu)) = (self.frames.summary(), self.gpu.summary())
        {
            (self.frame_ms, self.gpu_ms) = (frames.mean, gpu.mean);
            self.frames.clear();
            self.gpu.clear();
            self.due = now + INTERVAL;
        }

        ui.backdrop(AREA);
        let painter = &mut ui.painter;
        let (left, right) = (
            AREA.x + theme::PADDING,
            AREA.x + AREA.width - theme::PADDING,
        );
        let fps = match self.frame_ms {
            0.0 => "–".into(),
            ms => format!("{:.0}", (1000.0 / ms).min(9999.0)),
        };
        let y = AREA.y + 27.0;
        painter.text(&fps, [left, y], Style::Huge, Align::Left, theme::TEXT);
        let after = left + painter.measure(&fps, Style::Huge) + 6.0;
        painter.text(
            "FPS",
            [after, y + 5.0],
            Style::Strong,
            Align::Left,
            theme::TEXT_DIM,
        );
        for (i, (name, ms)) in [("Bild", self.frame_ms), ("GPU", self.gpu_ms)]
            .iter()
            .enumerate()
        {
            let y = AREA.y + 20.0 + 16.0 * i as f32;
            let text = format!("{ms:.1} ms").replace('.', ",");
            painter.text(&text, [right, y], Style::Small, Align::Right, theme::TEXT);
            let dim = theme::TEXT_DIM;
            painter.text(name, [right - 54.0, y], Style::Small, Align::Right, dim);
        }

        let bottom = AREA.y + 50.0 + GRAPH_HEIGHT;
        let start = right - self.recent.len() as f32;
        for (i, ms) in self.recent.iter().enumerate() {
            let height = (ms / GRAPH_MS).min(1.0) * GRAPH_HEIGHT;
            let color = if *ms > SLOW_MS {
                theme::WARNING
            } else {
                theme::ACCENT
            };
            let bar = Rect::new(start + i as f32, bottom - height, 1.0, height);
            let fill = Fill {
                color,
                ..Fill::default()
            };
            painter.rect(bar, fill);
        }

        for (i, line) in details.iter().enumerate() {
            let at = [left, bottom + 15.0 + 15.0 * i as f32];
            painter.text(line, at, Style::Small, Align::Left, theme::TEXT_DIM);
        }
    }
}

/// Shows the most important keys of the game. `opacity` goes from 0 to 1.
pub fn show_hints(ui: &mut Ui, size: (f32, f32), opacity: f32) {
    const HINTS: [(&str, &str); 7] = [
        ("Klick", "Umsehen"),
        ("WASD", "Laufen"),
        ("G", "Fliegen"),
        ("M", "Karte"),
        ("Esc", "Menü"),
        ("F", "Vollbild"),
        ("H", "Anzeige"),
    ];
    show_keys(ui, &HINTS, size, opacity);
}

/// Shows keys and what they do at the bottom of the window. `opacity` goes from 0 to 1.
pub fn show_keys(ui: &mut Ui, keys: &[(&str, &str)], (width, height): (f32, f32), opacity: f32) {
    const GAP: f32 = 18.0;
    let faded = |color: [f32; 4]| [color[0], color[1], color[2], color[3] * opacity];
    let painter = &mut ui.painter;
    let widths: Vec<[f32; 2]> = keys
        .iter()
        .map(|(key, action)| {
            [
                painter.measure(key, Style::Strong) + 6.0,
                painter.measure(action, Style::Body) + GAP,
            ]
        })
        .collect();
    let total = widths.as_flattened().iter().sum::<f32>() - GAP;
    let area = Rect::new(
        (width - total) * 0.5 - theme::PADDING,
        height - 54.0,
        total + 2.0 * theme::PADDING,
        36.0,
    );
    let fill = Fill {
        color: faded(theme::PANEL.color),
        border: faded(theme::PANEL.border),
        radius: 18.0,
        ..theme::PANEL
    };
    painter.rect(area, fill);
    let (mut x, y) = (area.x + theme::PADDING, area.y + area.height * 0.5);
    for ((key, action), [key_width, action_width]) in keys.iter().zip(widths) {
        painter.text(key, [x, y], Style::Strong, Align::Left, faded(theme::TEXT));
        x += key_width;
        painter.text(
            action,
            [x, y],
            Style::Body,
            Align::Left,
            faded(theme::TEXT_DIM),
        );
        x += action_width;
    }
}
