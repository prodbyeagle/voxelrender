//! Which land the player has seen. The map hides the rest under fog.
//!
//! The land is divided into squares of 4 m. Each holds how well it is known, from 0 to 255, so that
//! the edge of what is known is soft. Coarser levels hold the averages of four squares of the one
//! before, for looking at more land than there is room for on the screen.

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

/// Width of the finest squares in meters.
const SQUARE: f64 = 4.0;
/// Squares along each side of a chunk.
const SIDE: i32 = 64;
const CHUNK: usize = (SIDE * SIDE) as usize;
const LEVELS: usize = 6;
/// Share of the reach within which everything is known for certain.
const CERTAIN: f64 = 0.62;
/// What a file starts with.
const MAGIC: &[u8] = b"BRICKMAP1\n";

type Chunks = HashMap<(usize, [i32; 2]), Arc<[u8; CHUNK]>>;

/// Part of a level: how well its squares were known before, and how well they are now.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Window {
    pub first: [i32; 2],
    pub size: [i32; 2],
    pub values: Vec<[u8; 2]>,
}

#[derive(Clone, Default)]
pub struct Explored {
    chunks: Chunks,
    /// As it was when the map was last closed. What came since then clears up when it is opened.
    before: Chunks,
    /// New with every change, and never the same as that of another one that was changed.
    revision: u64,
}

fn next_revision() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Relaxed) + 1
}

fn locate(at: [i32; 2]) -> ([i32; 2], usize) {
    let [x, z] = at.map(|c| c.rem_euclid(SIDE));
    (at.map(|c| c.div_euclid(SIDE)), (x + z * SIDE) as usize)
}

fn value_in(chunks: &Chunks, level: usize, at: [i32; 2]) -> u8 {
    let (chunk, index) = locate(at);
    chunks.get(&(level, chunk)).map_or(0, |c| c[index])
}

impl Explored {
    /// Marks the land around a place as known, as far as `reach`, in meters. Returns whether any of
    /// it was new.
    pub fn reveal(&mut self, at: [f64; 2], reach: f64) -> bool {
        let first = at.map(|c| ((c - reach) / SQUARE).floor() as i32);
        let last = at.map(|c| ((c + reach) / SQUARE).floor() as i32);
        let mut is_new = false;
        for z in first[1]..=last[1] {
            for x in first[0]..=last[0] {
                let [dx, dz] = [f64::from(x) - at[0] / SQUARE, f64::from(z) - at[1] / SQUARE];
                let away = (dx + 0.5).hypot(dz + 0.5) * SQUARE;
                let known = (reach - away) / (reach * (1.0 - CERTAIN));
                let known = (known.clamp(0.0, 1.0) * 255.0) as u8;
                if known > value_in(&self.chunks, 0, [x, z]) {
                    self.set(0, [x, z], known);
                    is_new = true;
                }
            }
        }
        if is_new {
            self.revision = next_revision();
            self.average(first, last);
        }
        is_new
    }

    fn set(&mut self, level: usize, at: [i32; 2], value: u8) {
        let (chunk, index) = locate(at);
        let chunk = self
            .chunks
            .entry((level, chunk))
            .or_insert_with(|| Arc::new([0; CHUNK]));
        Arc::make_mut(chunk)[index] = value;
    }

    /// Works out the coarser levels again, for a part of the finest one.
    fn average(&mut self, mut first: [i32; 2], mut last: [i32; 2]) {
        for level in 1..LEVELS {
            first = first.map(|c| c.div_euclid(2));
            last = last.map(|c| c.div_euclid(2));
            for z in first[1]..=last[1] {
                for x in first[0]..=last[0] {
                    let sum: u32 = [(0, 0), (1, 0), (0, 1), (1, 1)]
                        .iter()
                        .map(|(dx, dz)| [2 * x + dx, 2 * z + dz])
                        .map(|at| u32::from(value_in(&self.chunks, level - 1, at)))
                        .sum();
                    self.set(level, [x, z], (sum / 4) as u8);
                }
            }
        }
    }

    /// How well a place is known, from 0 to 1.
    pub fn at(&self, place: [f64; 2]) -> f32 {
        let at = place.map(|c| c / SQUARE - 0.5);
        let corner = at.map(|c| c.floor() as i32);
        let [tx, tz] = at.map(|c| (c - c.floor()) as f32);
        let value = |dx, dz| {
            let at = [corner[0] + dx, corner[1] + dz];
            f32::from(value_in(&self.chunks, 0, at)) / 255.0
        };
        let row = |dz| value(0, dz) + (value(1, dz) - value(0, dz)) * tx;
        row(0) + (row(1) - row(0)) * tz
    }

    /// From now on, everything that is known counts as known before.
    pub fn settle(&mut self) {
        self.before = self.chunks.clone();
        self.revision = next_revision();
    }

    pub(crate) fn revision(&self) -> u64 {
        self.revision
    }

    /// The level whose squares are as wide as cells of the map, or the finest one.
    pub(crate) fn level_for(cell: f32) -> usize {
        let doublings = (f64::from(cell) / SQUARE).log2().round();
        (doublings.max(0.0) as usize).min(LEVELS - 1)
    }

    pub(crate) fn width(level: usize) -> f64 {
        SQUARE * f64::from(1u32 << level)
    }

    /// The squares of a level from one place to another, in meters.
    pub(crate) fn window(&self, level: usize, from: [f64; 2], to: [f64; 2]) -> Window {
        let width = Self::width(level);
        let first = from.map(|c| (c / width).floor() as i32);
        let last = to.map(|c| (c / width).floor() as i32);
        let size = [0, 1].map(|a| last[a] - first[a] + 1);
        let mut values = vec![[0; 2]; (size[0] * size[1]) as usize];
        // Chunk by chunk, as most of them are not there at all.
        let chunks = |a: usize| first[a].div_euclid(SIDE)..=last[a].div_euclid(SIDE);
        for chunk_z in chunks(1) {
            for chunk_x in chunks(0) {
                let key = (level, [chunk_x, chunk_z]);
                for (i, source) in [&self.before, &self.chunks].into_iter().enumerate() {
                    let Some(chunk) = source.get(&key) else {
                        continue;
                    };
                    let range = |a: usize, chunk: i32| {
                        first[a].max(chunk * SIDE)..=last[a].min(chunk * SIDE + SIDE - 1)
                    };
                    for z in range(1, chunk_z) {
                        for x in range(0, chunk_x) {
                            let to = x - first[0] + (z - first[1]) * size[0];
                            values[to as usize][i] = chunk[locate([x, z]).1];
                        }
                    }
                }
            }
        }
        Window {
            first,
            size,
            values,
        }
    }

    /// For keeping it in a file. Long runs of the same value take two bytes.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut chunks: Vec<_> = self.chunks.iter().filter(|((l, _), _)| *l == 0).collect();
        chunks.sort_by_key(|((_, at), _)| *at);
        let mut bytes = MAGIC.to_vec();
        for ((_, at), chunk) in chunks {
            for c in at {
                bytes.extend(c.to_le_bytes());
            }
            for run in chunk.chunk_by(|a, b| a == b) {
                for part in run.chunks(256) {
                    bytes.extend([(part.len() - 1) as u8, part[0]]);
                }
            }
        }
        bytes
    }

    /// Reads what [`Explored::to_bytes`] writes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, String> {
        let mut rest = bytes.strip_prefix(MAGIC).ok_or("not a map")?;
        let mut explored = Self::default();
        while !rest.is_empty() {
            let (at, after) = rest.split_first_chunk::<8>().ok_or("it ends too early")?;
            rest = after;
            let (x, z) = at.split_at(4);
            let number = |bytes: &[u8]| i32::from_le_bytes(bytes.try_into().expect("four bytes"));
            let at = [number(x), number(z)];
            let mut chunk = Vec::with_capacity(CHUNK);
            while chunk.len() < CHUNK {
                let ([length, value], after) =
                    rest.split_first_chunk::<2>().ok_or("it ends too early")?;
                rest = after;
                chunk.resize(chunk.len() + usize::from(*length) + 1, *value);
            }
            let chunk: Box<[u8; CHUNK]> = chunk
                .into_boxed_slice()
                .try_into()
                .map_err(|_| "a run is too long")?;
            // Far more than anyone can walk, and squares can still be counted.
            if at.iter().any(|c| c.unsigned_abs() > 1 << 20) {
                return Err("a place is too far away".into());
            }
            explored.chunks.insert((0, at), chunk.into());
        }
        let places: Vec<[i32; 2]> = explored.chunks.keys().map(|(_, at)| *at).collect();
        for at in places {
            let first = at.map(|c| c * SIDE);
            explored.average(first, first.map(|c| c + SIDE - 1));
        }
        explored.settle();
        Ok(explored)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn land_is_known_where_one_was() {
        let mut explored = Explored::default();
        assert_eq!(explored.at([0.0, 0.0]), 0.0);
        assert!(explored.reveal([-300.0, 40.0], 50.0));
        assert!(!explored.reveal([-300.0, 40.0], 50.0), "nothing new");
        assert_eq!(explored.at([-300.0, 40.0]), 1.0);
        assert_eq!(explored.at([-300.0, 95.0]), 0.0);
        let edge = explored.at([-300.0, 82.0]);
        assert!((0.1..0.9).contains(&edge), "{edge}");
        // Walking on never hides anything.
        explored.reveal([-260.0, 40.0], 50.0);
        assert_eq!(explored.at([-300.0, 40.0]), 1.0);
    }

    #[test]
    fn coarse_levels_are_averages() {
        let mut explored = Explored::default();
        explored.reveal([10.0, -500.0], 200.0);
        for level in 0..LEVELS {
            let window = explored.window(level, [-1000.0, -1500.0], [1000.0, 500.0]);
            let width = Explored::width(level);
            let sum: f64 = window.values.iter().map(|v| f64::from(v[1]) / 255.0).sum();
            let area = sum * width * width;
            // Between the part that is certain and all of it.
            let most = std::f64::consts::PI * 200.0 * 200.0;
            assert!((most * 0.38..most).contains(&area), "level {level}: {area}");
        }
    }

    #[test]
    fn windows_tell_what_is_new() {
        let mut explored = Explored::default();
        explored.reveal([0.0, 0.0], 40.0);
        explored.settle();
        explored.reveal([300.0, 0.0], 40.0);
        let window = explored.window(0, [-20.0, -20.0], [320.0, 20.0]);
        let at = |x: f64| {
            let [x, z] = [x, 0.0].map(|c| (c / SQUARE).floor() as i32);
            let [x, z] = [x - window.first[0], z - window.first[1]];
            window.values[(x + z * window.size[0]) as usize]
        };
        assert_eq!(at(0.0), [255, 255]);
        assert_eq!(at(300.0), [0, 255]);
        assert_eq!(at(150.0), [0, 0]);
    }

    #[test]
    fn it_can_be_kept_in_a_file() {
        let mut explored = Explored::default();
        for i in 0..40 {
            explored.reveal([f64::from(i) * 31.0 - 700.0, f64::from(i * i)], 60.0);
        }
        let bytes = explored.to_bytes();
        assert!(bytes.len() < 60_000, "{}", bytes.len());
        let read = Explored::from_bytes(&bytes).unwrap();
        assert!(read.chunks == explored.chunks);
        for broken in [&bytes[..bytes.len() - 1], b"hello", &bytes[..14]] {
            assert!(Explored::from_bytes(broken).is_err());
        }
        assert!(Explored::from_bytes(MAGIC).is_ok());
    }

    #[test]
    fn places_too_far_away_are_refused() {
        // A chunk that is known everywhere: 16 runs of 256 squares.
        let file = |x: i32| {
            let place = [x.to_le_bytes(), 0i32.to_le_bytes()].concat();
            [MAGIC, &place, &[255; 32]].concat()
        };
        assert!(Explored::from_bytes(&file(1 << 20)).is_ok());
        for x in [i32::MIN, i32::MAX, -(1 << 20) - 1] {
            let error = Explored::from_bytes(&file(x)).err();
            assert_eq!(error.as_deref(), Some("a place is too far away"), "{x}");
        }
    }

    #[test]
    fn no_two_worlds_have_the_same_revision() {
        let mut explored = Explored::default();
        explored.reveal([0.0, 0.0], 40.0);
        let bytes = explored.to_bytes();
        let [a, b] = [(); 2].map(|()| Explored::from_bytes(&bytes).unwrap());
        assert_ne!(a.revision(), b.revision());
    }

    #[test]
    fn revealing_is_quick() {
        let mut explored = Explored::default();
        let start = std::time::Instant::now();
        for i in 0..100 {
            explored.reveal([f64::from(i) * 4.0, 0.0], 100.0);
        }
        // One of these for every 4 m that the player moves.
        assert!(start.elapsed().as_millis() < 300, "{:?}", start.elapsed());
    }
}
