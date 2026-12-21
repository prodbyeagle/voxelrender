//! Records when work starts and ends on each thread, for the timeline in the debug menu.
//!
//! Spans go into one shared buffer that keeps the last few seconds. Recording takes a lock and
//! two clock readings, so it stays on all the time.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long finished spans are kept.
pub const KEEP: Duration = Duration::from_secs(10);

/// Where work happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lane {
    /// The thread that draws the frames and hands rings to the renderer.
    Main,
    /// The threads that generate the world.
    Generation,
    /// The GPU, from the time a frame was sent until it was done.
    Gpu,
    /// The steps of each frame on the GPU, such as light or water, while they are measured.
    GpuSteps,
}

impl Lane {
    pub const ALL: [Lane; 4] = [Lane::Main, Lane::Generation, Lane::Gpu, Lane::GpuSteps];

    pub fn name(self) -> &'static str {
        match self {
            Lane::Main => "Hauptthread",
            Lane::Generation => "Welt erzeugen",
            Lane::Gpu => "GPU",
            Lane::GpuSteps => "GPU-Schritte",
        }
    }
}

/// Whether the steps of each frame on the GPU are measured. Off by default, as measuring them
/// costs a little GPU time.
static GPU_STEPS: AtomicBool = AtomicBool::new(false);

pub fn measures_gpu_steps() -> bool {
    GPU_STEPS.load(Ordering::Relaxed)
}

pub fn measure_gpu_steps(on: bool) {
    GPU_STEPS.store(on, Ordering::Relaxed);
}

#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub lane: Lane,
    pub name: &'static str,
    /// The level of the ring the work is for, if it is for one.
    pub level: Option<u8>,
    pub start: Instant,
    pub end: Instant,
}

static SPANS: Mutex<VecDeque<Span>> = Mutex::new(VecDeque::new());

/// Stores a finished span, and forgets the ones that are too old to show.
pub fn record(span: Span) {
    let mut spans = SPANS.lock().unwrap_or_else(PoisonError::into_inner);
    spans.push_back(span);
    let Some(horizon) = span.end.checked_sub(KEEP) else {
        return;
    };
    while spans.front().is_some_and(|old| old.end < horizon) {
        spans.pop_front();
    }
}

/// Records a span from `start` until now.
pub fn since(lane: Lane, name: &'static str, level: Option<u8>, start: Instant) {
    record(Span {
        lane,
        name,
        level,
        start,
        end: Instant::now(),
    });
}

/// Records a span that ended now and took `ms` milliseconds, for when only the duration is known.
pub fn record_ms(lane: Lane, name: &'static str, ms: f64) {
    let end = Instant::now();
    let start = end
        .checked_sub(Duration::from_secs_f64(ms.max(0.0) / 1000.0))
        .unwrap_or(end);
    record(Span {
        lane,
        name,
        level: None,
        start,
        end,
    });
}

/// Times the work until the guard is dropped.
pub struct Guard {
    lane: Lane,
    name: &'static str,
    level: Option<u8>,
    start: Instant,
}

impl Drop for Guard {
    fn drop(&mut self) {
        since(self.lane, self.name, self.level, self.start);
    }
}

pub fn span(lane: Lane, name: &'static str) -> Guard {
    Guard {
        lane,
        name,
        level: None,
        start: Instant::now(),
    }
}

/// The spans that ended at or after `earliest`, oldest first.
pub fn spans_since(earliest: Instant) -> Vec<Span> {
    let spans = SPANS.lock().unwrap_or_else(PoisonError::into_inner);
    spans
        .iter()
        .filter(|s| s.end >= earliest)
        .copied()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_are_found_by_their_end() {
        let before = Instant::now();
        {
            let _guard = span(Lane::Main, "test span");
        }
        let found = spans_since(before);
        assert!(
            found
                .iter()
                .any(|s| s.name == "test span" && s.lane == Lane::Main)
        );
        assert!(spans_since(Instant::now() + Duration::from_secs(1)).is_empty());
    }
}
