//! Sums up the holes that a run without a window showed. See `--holes`.

use brick_core::{FrameStats, info};
use brick_render::{Holes, RingState};
use std::time::{Duration, Instant};

/// Frames per second that the game is played at, for `--walk` and while holes are counted. Rings are
/// copied and turned into rectangles over a number of frames, so the rate matters for those.
pub const RATE: f32 = 120.0;

/// Frames at the start that are not timed. The first one makes the rectangles of all rings at once.
const WARM_UP: usize = 10;
/// Pixels in a million that may be coarser than they should be in an image that counts as sharp.
const SHARP: f64 = 1000.0;

/// Holds a run to real time. The world is loaded in the background, and a run that is slower than
/// the game would leave it more time than it has there.
pub struct Pace {
    next: Instant,
    late: usize,
}

impl Pace {
    pub fn new() -> Self {
        Self {
            next: Instant::now(),
            late: 0,
        }
    }

    /// Waits until the next frame is due.
    pub fn wait(&mut self) {
        self.next += Duration::from_secs_f32(1.0 / RATE);
        let now = Instant::now();
        match self.next.checked_duration_since(now) {
            Some(left) => std::thread::sleep(left),
            None => {
                self.late += 1;
                self.next = now;
            }
        }
    }
}

/// One kind of pixel over all frames.
#[derive(Default)]
struct Kind {
    frames: usize,
    sum: f64,
    worst: f64,
    worst_frame: usize,
}

impl Kind {
    fn add(&mut self, frame: usize, count: u32, looked: u32) {
        let share = f64::from(count) / f64::from(looked.max(1)) * 1e6;
        self.frames += usize::from(count > 0);
        self.sum += share;
        if share > self.worst {
            (self.worst, self.worst_frame) = (share, frame);
        }
    }
}

/// All frames of a run.
#[derive(Default)]
pub struct Report {
    frames: usize,
    missing: Kind,
    cracks: Kind,
    coarser: Kind,
    levels: [u64; brick_world::RING_LEVELS],
    /// From the start of a frame until the GPU was done with it.
    times: FrameStats,
    arrival: Option<Arrival>,
}

/// What happens after a flight has stopped, see `--stop`.
struct Arrival {
    stop: usize,
    /// The last frames in which the image was too coarse, and in which rings were not complete.
    blurry: usize,
    incomplete: usize,
    /// The share of pixels that were too coarse, added up over all frames.
    blur: f64,
}

impl Report {
    pub fn new(stop: Option<u64>) -> Self {
        let arrival = stop.map(|stop| {
            let stop = stop as usize;
            Arrival {
                stop,
                blurry: stop,
                incomplete: stop,
                blur: 0.0,
            }
        });
        Self {
            arrival,
            ..Self::default()
        }
    }

    /// `coverage` is the share of the world that is loaded, from 0 to 1.
    pub fn add_coverage(&mut self, frame: usize, coverage: f32) {
        if let Some(arrival) = &mut self.arrival
            && coverage < 1.0
        {
            arrival.incomplete = arrival.incomplete.max(frame);
        }
    }

    pub fn add_frame(&mut self, frame: usize, time: Duration) {
        if frame >= WARM_UP {
            self.times.push(time.as_secs_f64() * 1000.0);
        }
    }

    pub fn add(&mut self, frame: usize, holes: Holes) {
        self.frames += 1;
        self.missing.add(frame, holes.missing, holes.looked);
        self.cracks.add(frame, holes.cracks, holes.looked);
        self.coarser.add(frame, holes.coarser, holes.looked);
        if let Some(arrival) = self.arrival.as_mut().filter(|a| frame >= a.stop) {
            let coarser = f64::from(holes.coarser) / f64::from(holes.looked.max(1));
            arrival.blur += coarser;
            if coarser * 1e6 > SHARP {
                arrival.blurry = frame;
            }
        }
        for (sum, count) in self.levels.iter_mut().zip(holes.levels) {
            *sum += u64::from(count);
        }
    }

    /// Prints one line for each kind. `brick-bench` reads them.
    pub fn print(&self, pace: &Pace, rings: &[RingState]) {
        let kinds = [
            ("missing", &self.missing),
            ("cracks", &self.cracks),
            ("coarser", &self.coarser),
        ];
        for (name, kind) in kinds {
            info!(
                "{name}: in {} of {} frames, mean {:.1} ppm, worst {:.0} ppm in frame {}",
                kind.frames,
                self.frames,
                kind.sum / self.frames.max(1) as f64,
                kind.worst,
                kind.worst_frame,
            );
        }
        info!("holes by level: {:?}", self.levels);
        if let Some(times) = self.times.summary() {
            info!("frame: {times}");
        }
        info!("late: {} frames", pace.late);
        if let Some(arrival) = &self.arrival {
            let ms = |frame: usize| (frame - arrival.stop) as f32 / RATE * 1000.0;
            info!(
                "arrival: sharp {:.0} ms, complete {:.0} ms, like {:.0} ms with all of it too coarse",
                ms(arrival.blurry),
                ms(arrival.incomplete),
                arrival.blur / f64::from(RATE) * 1000.0,
            );
        }
        for ring in rings {
            info!(
                "ring {}: {:.0} % filled, {:.0} cells off center, {:.0} % of its room used",
                ring.level,
                ring.filled * 100.0,
                ring.off_center,
                ring.used_room * 100.0,
            );
        }
    }
}
