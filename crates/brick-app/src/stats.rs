//! The statistics in the corner: frame rate, GPU time, resolution and position.

use brick_core::FrameStats;
use brick_ui::theme::PX;
use brick_ui::{Anchor, Fact, Fill, Key, Rect, Size, Space, Text, Ui, View, theme};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

const INTERVAL: Duration = Duration::from_millis(400);
/// Frames in the graph, one pixel wide each, and the frame time at its top edge.
const GRAPH_FRAMES: usize = 146;
const GRAPH_MS: f32 = 25.0;
const GRAPH_HEIGHT: f32 = 18.0 * PX;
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

        let fps = match self.frame_ms {
            0.0 => "–".into(),
            ms => format!("{:.0}", (1000.0 / ms).min(9999.0)),
        };
        let panel = View::column()
            .width(GRAPH_FRAMES as f32 * PX + 2.0 * theme::PADDING)
            .pads(theme::PADDING, 7.0 * PX)
            .gap(3.0 * PX)
            .surface(theme::GLASS);
        panel.anchor(Anchor::TopLeft, theme::MARGIN).show(ui, |ui| {
            View::row().show(ui, |ui| {
                Text::new(fps).size(Size::Large).show(ui);
                Text::new("FPS").bold().dim().show(ui);
                Space::fill(ui);
                View::column().width(62.0 * PX).gap(0.0).show(ui, |ui| {
                    for (name, ms) in [("Bild", self.frame_ms), ("GPU", self.gpu_ms)] {
                        let text = format!("{ms:.1} ms").replace('.', ",");
                        Fact::new(name, text).size(Size::Small).show(ui);
                    }
                });
            });
            self.show_graph(ui);
            Space::show(2.0 * PX, ui);
            for line in details {
                Text::new(line).size(Size::Small).dim().show(ui);
            }
        });
    }

    fn show_graph(&self, ui: &mut Ui) {
        let area = ui.reserve(GRAPH_HEIGHT);
        let start = area.right() - self.recent.len() as f32 * PX;
        for (i, ms) in self.recent.iter().enumerate() {
            let height = ((ms / GRAPH_MS).min(1.0) * GRAPH_HEIGHT / PX).ceil() * PX;
            let color = if *ms > SLOW_MS {
                theme::RUST
            } else {
                theme::GLASS.dim
            };
            let bar = Rect::new(start + i as f32 * PX, area.bottom() - height, PX, height);
            ui.painter.rect(bar, Fill::plain(color));
        }
    }
}

/// Shows the most important keys of the game. `opacity` goes from 0 to 1.
pub fn show_hints(ui: &mut Ui, opacity: f32) {
    const HINTS: [(&str, &str); 7] = [
        ("Klick", "Umsehen"),
        ("WASD", "Laufen"),
        ("G", "Fliegen"),
        ("M", "Karte"),
        ("Esc", "Menü"),
        ("F", "Vollbild"),
        ("H", "Anzeige"),
    ];
    show_keys(ui, &HINTS, opacity);
}

/// How wide [`show_keys`] is.
pub fn keys_width(ui: &Ui, keys: &[(&str, &str)]) -> f32 {
    let widths = keys
        .iter()
        .map(|(key, action)| Key::new(key).action(action).width(ui) + theme::WIDE_GAP);
    widths.sum::<f32>() - theme::WIDE_GAP + 2.0 * theme::GAP
}

/// Shows keys and what they do at the bottom of the window. `opacity` goes from 0 to 1.
pub fn show_keys(ui: &mut Ui, keys: &[(&str, &str)], opacity: f32) {
    let bar = View::row()
        .gap(theme::WIDE_GAP)
        .pad(theme::GAP)
        .surface(theme::GLASS)
        .anchor(Anchor::Bottom, theme::MARGIN);
    ui.faded(opacity, |ui| {
        bar.show(ui, |ui| {
            for (key, action) in keys {
                Key::new(key).action(action).show(ui);
            }
        });
    });
}
