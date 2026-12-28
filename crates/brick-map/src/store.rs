//! Keeps tiles in memory that the GPU can read, and decides which ones are shown.

use crate::Status;
use crate::levels::Levels;
use crate::tiles::{Cell, Key, TILE, TILE_CELLS, Tile, WATER_POINTS, Workers};
use brick_gen::Terrain;
use brick_gpu::{Buffer, Device};
use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Arc;

/// Tiles that there is room for. 24 KB each.
const ROOM: usize = 1024;
/// Frames after which the GPU is done with a tile that is no longer shown.
const FRAMES: u64 = 4;
/// How quickly cells take the shape of another level, and how quickly late tiles rise, per second.
/// The first one goes up with every further level that is still to come.
const CHANGE: f32 = 3.2;
const RISE: f32 = 2.5;
/// Cells that a piece of land may have across. There are only this many while the view zooms out.
pub const MOST_ACROSS: f64 = 20.0 * TILE as f64;

struct Entry {
    slot: u32,
    /// How far it has risen, from 0 to 1.
    risen: f32,
    has_crowns: bool,
    /// When it was last wanted, and when it was last on screen.
    used: u64,
    seen: u64,
    /// For finding heights without asking the GPU.
    heights: Box<[[i16; 2]]>,
}

/// One tile of what is shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub slot: u32,
    pub risen: f32,
    pub has_crowns: bool,
}

/// A round piece of land, in meters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Disc {
    pub middle: [f64; 2],
    pub radius: f64,
}

pub struct Store {
    pub levels: Levels,
    pub cells: Buffer,
    pub water: Buffer,
    entries: HashMap<Key, Entry>,
    free: Vec<u32>,
    /// Slots that the GPU may still read, and since when nobody else does.
    retired: VecDeque<(u64, u32)>,
    workers: Workers,
    frame: u64,
    /// The level that is shown, and how far its cells have taken their own shape: at 0, they look
    /// like those of the next coarser level.
    pub level: usize,
    pub shape: f32,
    /// Whether anything was ever complete.
    pub is_ready: bool,
    /// Tiles on screen, and those that are still to be made.
    shown: usize,
    missing: usize,
}

impl Store {
    pub fn new(device: &Device) -> Self {
        Self {
            levels: Levels::new(Default::default()),
            cells: device.new_zeroed_buffer(ROOM * TILE_CELLS * size_of::<Cell>()),
            water: device.new_zeroed_buffer(ROOM * WATER_POINTS * size_of::<[u8; 4]>()),
            entries: HashMap::new(),
            free: (0..ROOM as u32).rev().collect(),
            retired: VecDeque::new(),
            workers: Workers::new(),
            frame: 0,
            level: 0,
            shape: 1.0,
            is_ready: false,
            shown: 0,
            missing: 0,
        }
    }

    pub fn status(&self) -> Status {
        Status {
            level: self.level,
            cell: self.levels.cell(self.level),
            shown: self.shown,
            loaded: self.entries.len(),
            missing: self.missing,
        }
    }

    pub fn set_terrain(&mut self, terrain: Arc<Terrain>) {
        self.levels = Levels::new(terrain.settings().scale);
        self.workers.set_terrain(terrain, self.levels);
        for (_, entry) in self.entries.drain() {
            self.retired.push_back((self.frame, entry.slot));
        }
        self.is_ready = false;
    }

    /// The tiles of a level that a disc reaches into, the closest to its middle first.
    fn tiles(&self, level: usize, disc: Disc) -> Vec<Key> {
        let disc = self.fit(level, disc);
        let width = f64::from(self.levels.cell(level)) * f64::from(TILE);
        let range = |a: usize| {
            let at = |c: f64| (c / width).floor() as i32;
            at(disc.middle[a] - disc.radius)..=at(disc.middle[a] + disc.radius)
        };
        // From the middle of the disc to the closest point of a tile.
        let distance = |at: [i32; 2]| {
            let [x, z] = [0, 1].map(|a| {
                let from = f64::from(at[a]) * width;
                disc.middle[a].clamp(from, from + width) - disc.middle[a]
            });
            x.hypot(z)
        };
        let mut tiles: Vec<([i32; 2], f64)> = range(1)
            .flat_map(|z| range(0).map(move |x| [x, z]))
            .map(|at| (at, distance(at)))
            .filter(|(_, distance)| *distance < disc.radius)
            .collect();
        tiles.sort_by(|a, b| a.1.total_cmp(&b.1));
        tiles.into_iter().map(|(at, _)| Key { level, at }).collect()
    }

    /// As much of a disc as there is room for at a level. While the view zooms out, the level that
    /// is still shown is too fine for all of it.
    pub fn fit(&self, level: usize, disc: Disc) -> Disc {
        let most = MOST_ACROSS * 0.5 * f64::from(self.levels.cell(level));
        Disc {
            radius: disc.radius.min(most),
            ..disc
        }
    }

    fn has_all(&self, keys: &[Key]) -> bool {
        keys.iter().all(|key| self.entries.contains_key(key))
    }

    /// Follows the view: loads what is missing, and changes levels once all of the next one is
    /// there. `goal` is the disc that the view is heading for.
    pub fn update(&mut self, disc: Disc, goal: Disc, seconds: f32) {
        self.frame += 1;
        self.take_finished();
        let wanted = self.levels.for_width(disc.radius * 2.0);
        self.change_level(wanted, disc, seconds);

        // A little more than what is shown, for when the view moves.
        let around = |disc: Disc, share: f64| Disc {
            radius: disc.radius * share,
            ..disc
        };
        let shown = self.tiles(self.level, disc);
        let mut keys = shown.clone();
        let next = self.next_level(wanted);
        if next < self.level {
            keys.extend(self.tiles(next, disc));
        } else if next > self.level {
            // It has fewer tiles, and shows more land.
            keys = self.tiles(next, disc);
            keys.extend(&shown);
        }
        keys.extend(self.tiles(self.levels.for_width(goal.radius * 2.0), goal));
        if self.level == wanted {
            keys.extend(self.tiles(self.level, around(disc, 1.25)));
        }
        // The discs overlap. Each tile is wanted once, as urgently as its first mention.
        let mut seen = HashSet::new();
        keys.retain(|key| seen.insert(*key));
        keys.truncate(ROOM * 3 / 4);
        for key in &keys {
            if let Some(entry) = self.entries.get_mut(key) {
                entry.used = self.frame;
            }
        }
        for key in &shown {
            if let Some(entry) = self.entries.get_mut(key) {
                entry.risen = (entry.risen + seconds * RISE).min(1.0);
                entry.seen = self.frame;
            }
        }
        // What is not on screen has all the time in the world to rise.
        let hidden = |entry: &&mut Entry| entry.seen != self.frame;
        for entry in self.entries.values_mut().filter(hidden) {
            entry.risen = 1.0;
        }
        keys.retain(|key| !self.entries.contains_key(key));
        (self.shown, self.missing) = (shown.len(), keys.len());
        self.workers.want(keys.into_iter());
    }

    /// The level to change to first on the way to another.
    fn next_level(&self, wanted: usize) -> usize {
        match wanted.cmp(&self.level) {
            std::cmp::Ordering::Less => self.level - 1,
            std::cmp::Ordering::Equal => self.level,
            std::cmp::Ordering::Greater => self.level + 1,
        }
    }

    fn change_level(&mut self, wanted: usize, disc: Disc, seconds: f32) {
        if !self.is_ready {
            // Nobody sees anything yet.
            (self.level, self.shape) = (wanted, 1.0);
            self.is_ready = self.has_all(&self.tiles(wanted, disc));
            return;
        }
        let left = wanted.abs_diff(self.level);
        let change = seconds * CHANGE * (1.0 + 2.0 * left as f32);
        if wanted > self.level {
            // Cells become like those of the coarser level, which can then take their place without
            // anyone seeing it.
            self.shape = (self.shape - change).max(0.0);
            let next = self.level + 1;
            if self.shape == 0.0 && self.has_all(&self.tiles(next, disc)) {
                (self.level, self.shape) = (next, 1.0);
            }
            return;
        }
        self.shape = (self.shape + change).min(1.0);
        if wanted < self.level && self.shape == 1.0 {
            let next = self.level - 1;
            if self.has_all(&self.tiles(next, disc)) {
                (self.level, self.shape) = (next, 0.0);
            }
        }
    }

    fn take_finished(&mut self) {
        while let Some((since, slot)) = self.retired.front().copied() {
            if since + FRAMES > self.frame {
                break;
            }
            self.retired.pop_front();
            self.free.push(slot);
        }
        let finished: Vec<(Key, Tile)> = self.workers.finished().collect();
        for (key, tile) in finished {
            if self.entries.contains_key(&key) {
                continue;
            }
            let Some(slot) = self.free.pop() else {
                self.make_room();
                // It will be asked for again.
                continue;
            };
            self.cells.write(slot as usize * TILE_CELLS, &tile.cells);
            self.water.write(slot as usize * WATER_POINTS, &tile.water);
            let heights = tile.cells.iter().map(|c| [c.ground, c.coarse_ground]);
            let entry = Entry {
                slot,
                // Only what comes too late is seen on its way up.
                risen: f32::from(!self.is_ready || key.level != self.level),
                has_crowns: tile.has_crowns,
                used: self.frame,
                seen: 0,
                heights: heights.collect(),
            };
            self.entries.insert(key, entry);
        }
        if self.free.len() < ROOM / 8 {
            self.make_room();
        }
    }

    /// Lets go of the tiles that nobody has wanted for the longest time.
    fn make_room(&mut self) {
        // What was let go of counts, though it only comes back after some frames.
        if self.free.len() + self.retired.len() >= ROOM / 8 {
            return;
        }
        let mut old: Vec<(u64, Key)> = self
            .entries
            .iter()
            .filter(|(_, entry)| entry.used + 1 < self.frame)
            .map(|(key, entry)| (entry.used, *key))
            .collect();
        old.sort_by_key(|(used, _)| *used);
        for (_, key) in old.into_iter().take(ROOM / 8) {
            if let Some(entry) = self.entries.remove(&key) {
                self.retired.push_back((self.frame, entry.slot));
            }
        }
    }

    /// The window of tiles that holds a disc: the first tile, how many there are along each axis,
    /// and what is known of each.
    pub fn window(&self, disc: Disc) -> ([i32; 2], [i32; 2], Vec<Option<Shown>>) {
        let width = f64::from(self.levels.cell(self.level)) * f64::from(TILE);
        let tile = |c: f64| (c / width).floor() as i32;
        let first = disc.middle.map(|c| tile(c - disc.radius));
        let last = disc.middle.map(|c| tile(c + disc.radius));
        let size = [0, 1].map(|a| last[a] - first[a] + 1);
        let tiles = (0..size[1]).flat_map(|z| {
            (0..size[0]).map(move |x| Key {
                level: self.level,
                at: [first[0] + x, first[1] + z],
            })
        });
        let shown = tiles.map(|key| {
            self.entries.get(&key).map(|entry| Shown {
                slot: entry.slot,
                risen: entry.risen,
                has_crowns: entry.has_crowns,
            })
        });
        (first, size, shown.collect())
    }

    /// Height of the surface at a place in meters, as it is shown. `None` where nothing is loaded.
    pub fn height(&self, at: [f64; 2]) -> Option<f32> {
        let width = f64::from(self.levels.cell(self.level));
        let cell = at.map(|c| (c / width).floor() as i32);
        let key = Key {
            level: self.level,
            at: cell.map(|c| c.div_euclid(TILE)),
        };
        let [x, z] = cell.map(|c| c.rem_euclid(TILE));
        let steps = self.entries.get(&key)?.heights[(x + z * TILE) as usize];
        let [own, coarse] = steps.map(|steps| f32::from(steps.max(0)));
        Some((coarse + (own - coarse) * self.shape) * self.levels.step(self.level))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brick_sys::AutoreleasePool;
    use std::thread::sleep;
    use std::time::{Duration, Instant};

    fn disc(middle: [f64; 2], width: f64) -> Disc {
        Disc {
            middle,
            radius: width / 2.0,
        }
    }

    fn settle(store: &mut Store, disc: Disc) {
        let start = Instant::now();
        let wanted = store.levels.for_width(disc.radius * 2.0);
        while !(store.is_ready && store.level == wanted && store.shape == 1.0) {
            store.update(disc, disc, 0.05);
            sleep(Duration::from_millis(1));
            assert!(start.elapsed() < Duration::from_secs(30), "never settles");
        }
    }

    #[test]
    fn it_follows_the_view_through_all_levels() {
        let _pool = AutoreleasePool::new();
        let device = Device::system_default().expect("no Metal device");
        let terrain = Arc::new(Terrain::with_seed(1));
        let mut store = Store::new(&device);
        store.set_terrain(terrain.clone());
        for (middle, width) in [
            ([0.0, 0.0], 9000.0),
            ([300.0, 200.0], 90.0),
            ([900.0, -4000.0], 1500.0),
        ] {
            let disc = disc(middle, width);
            settle(&mut store, disc);
            let (_, size, tiles) = store.window(disc);
            assert_eq!(tiles.len() as i32, size[0] * size[1]);
            assert!(tiles.iter().flatten().count() > 20);
            assert!(store.height(middle).is_some());
        }
        // Up close, the map is as high as the world.
        let near = disc([300.0, 200.0], 60.0);
        settle(&mut store, near);
        let meters = terrain.settings().scale.meters();
        let voxel = |c: f64| (c / f64::from(meters)) as i32;
        let real = terrain.height(voxel(300.0), voxel(200.0)).max(0) as f32 * meters;
        assert!((store.height([300.0, 200.0]).unwrap() - real).abs() < 0.4);
    }

    #[test]
    fn a_tile_is_wanted_once() {
        let _pool = AutoreleasePool::new();
        let device = Device::system_default().expect("no Metal device");
        let mut store = Store::new(&device);
        store.set_terrain(Arc::new(Terrain::with_seed(1)));
        let disc = disc([0.0, 0.0], 3000.0);
        store.update(disc, disc, 0.05);
        let around = Disc {
            radius: disc.radius * 1.25,
            ..disc
        };
        assert_eq!(store.missing, store.tiles(store.level, around).len());
    }

    #[test]
    fn it_lets_go_of_no_more_than_needed() {
        let _pool = AutoreleasePool::new();
        let device = Device::system_default().expect("no Metal device");
        let mut store = Store::new(&device);
        for x in 0..ROOM - 100 {
            let entry = Entry {
                slot: store.free.pop().unwrap(),
                risen: 1.0,
                has_crowns: false,
                used: 0,
                seen: 0,
                heights: Box::new([]),
            };
            let at = [x as i32, 0];
            store.entries.insert(Key { level: 0, at }, entry);
        }
        for frame in 10..10 + FRAMES {
            store.frame = frame;
            store.take_finished();
        }
        assert_eq!(store.retired.len(), ROOM / 8);
    }

    #[test]
    fn it_never_runs_out_of_room() {
        let _pool = AutoreleasePool::new();
        let device = Device::system_default().expect("no Metal device");
        let mut store = Store::new(&device);
        store.set_terrain(Arc::new(Terrain::with_seed(1)));
        for i in 0..40 {
            let disc = disc([f64::from(i) * 4000.0, 0.0], 3000.0);
            store.is_ready = false;
            settle(&mut store, disc);
            assert!(store.entries.len() <= ROOM);
            assert!(store.has_all(&store.tiles(store.level, disc)));
        }
    }
}
