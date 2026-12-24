//! Squares of land as they are shown, and the threads that work them out.

use crate::levels::{LEVELS, Levels};
use brick_core::Pod;
use brick_gen::{Spot, Terrain};
use brick_world::materials::AIR;
use std::collections::VecDeque;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;

/// Cells along each side of a tile. As in `shaders/map.metal`.
pub const TILE: i32 = 32;
pub const TILE_CELLS: usize = (TILE * TILE) as usize;
/// Columns of bricks along each side.
const COLUMNS: i32 = 4;
/// Cells between places where the color of water is looked up, and how many of those there are.
const WATER_STEP: i32 = 4;
const WATER_SIDE: i32 = TILE / WATER_STEP + 1;
pub const WATER_POINTS: usize = (WATER_SIDE * WATER_SIDE) as usize;

const WET: u8 = 1;
const COARSE_WET: u8 = 2;

/// `Cell` in `shaders/map.metal`. Heights are in steps of its level. What starts with `coarse` is
/// what the next coarser level shows there, from which cells take their shape.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    /// Below 0 where there is water, which itself is always at 0.
    pub ground: i16,
    pub coarse_ground: i16,
    top: u8,
    coarse_top: u8,
    soil: u8,
    rock: u8,
    /// Of what stands on the ground, above it. Nothing does if both ends are 0.
    low: u8,
    high: u8,
    coarse_low: u8,
    coarse_high: u8,
    crown: u8,
    coarse_crown: u8,
    /// Of trunks and branches.
    bark: u8,
    /// `WET` and `COARSE_WET`.
    flags: u8,
    /// Where the crown stands, seen from here: how much higher in steps, and how many cells away
    /// along x and z.
    foot: i16,
    foot_cells: [i8; 2],
    /// How far bark reaches up in it. Leaves start there.
    stem: u8,
    /// Structures end on an even number of bytes.
    spare: u8,
}

unsafe impl Pod for Cell {}

impl Cell {
    fn has_crown(&self) -> bool {
        self.high > 0 || self.coarse_high > 0
    }
}

/// Which level, and which tile along x and z.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub level: usize,
    pub at: [i32; 2],
}

pub struct Tile {
    pub cells: Vec<Cell>,
    /// Colors of water on a coarse grid, as roots, for dark ones to stay apart.
    pub water: Vec<[u8; 4]>,
    /// Whether anything stands on the ground.
    pub has_crowns: bool,
}

impl Tile {
    pub fn new(terrain: &Terrain, levels: &Levels, key: Key) -> Self {
        let own = terrain.overview(
            levels.in_world(key.level),
            key.at.map(|c| c * COLUMNS),
            COLUMNS,
        );
        // The coarsest level has none to take its shape from.
        let next = (key.level + 1).min(LEVELS);
        let half = COLUMNS / 2;
        let coarse = terrain.overview(levels.in_world(next), key.at.map(|c| c * half), half);
        let cells: Vec<Cell> = own
            .iter()
            .enumerate()
            .map(|(i, spot)| {
                let [x, z] = [i as i32 % TILE, i as i32 / TILE].map(|c| c / 2);
                let coarse = &coarse[(x + z * TILE / 2) as usize];
                cell(levels, (key.level, spot), (next, coarse))
            })
            .collect();
        let is_wet = cells.iter().any(|cell| cell.flags != 0);
        let water = |i: i32| {
            let corner = [i % WATER_SIDE, i / WATER_SIDE].map(|c| c * WATER_STEP);
            let [x, z] =
                [0, 1].map(|a| (key.at[a] * TILE + corner[a]) << levels.in_world(key.level));
            let [r, g, b] = terrain
                .water_color(x, z)
                .map(|c| (c.clamp(0.0, 1.0).sqrt() * 255.0).round() as u8);
            [r, g, b, 0]
        };
        Self {
            has_crowns: cells.iter().any(Cell::has_crown),
            water: if is_wet {
                (0..WATER_POINTS as i32).map(water).collect()
            } else {
                Vec::new()
            },
            cells,
        }
    }
}

fn cell(levels: &Levels, (level, own): (usize, &Spot), (next, coarse): (usize, &Spot)) -> Cell {
    // One step of the coarser level is two of this one.
    let ground = |level: usize, spot: &Spot| {
        let steps = levels.steps(level, spot.height).round() as i32;
        // The land is always above the water, however flat it is.
        if spot.is_wet {
            steps.min(-1)
        } else {
            steps.max(1)
        }
    };
    let ends = |level: usize, spot: &Spot| match spot.crown {
        Some(crown) => {
            let high = levels.steps(level, crown.high).round().max(1.0) as i32;
            let low = levels.steps(level, crown.low).round() as i32;
            [low.clamp(0, high - 1), high]
        }
        None => [0, 0],
    };
    let byte = |steps: i32| steps.clamp(0, 255) as u8;
    let height = |steps: i32| steps.clamp(i16::MIN.into(), i16::MAX.into()) as i16;
    let [low, high] = ends(level, own);
    let [coarse_low, coarse_high] = ends(next, coarse);
    let crowns = [own.crown, coarse.crown].map(|crown| crown.map(|c| c.material));
    let crown = |i: usize| crowns[i].or(crowns[1 - i]).unwrap_or(AIR) as u8;
    let [foot_x, foot, foot_z] = own.crown.map_or([0; 3], |c| c.foot);
    let cells = |voxels: i32| (voxels >> levels.in_world(level)).clamp(-127, 127) as i8;
    let wet = u8::from(own.is_wet) * WET + u8::from(coarse.is_wet) * COARSE_WET;
    Cell {
        ground: height(ground(level, own)),
        coarse_ground: height(ground(next, coarse) * 2),
        top: own.top as u8,
        coarse_top: coarse.top as u8,
        soil: own.soil as u8,
        rock: own.rock as u8,
        low: byte(low),
        high: byte(high),
        coarse_low: byte(coarse_low * 2),
        coarse_high: byte(coarse_high * 2),
        crown: crown(0),
        coarse_crown: crown(1),
        bark: own.crown.map_or(AIR, |c| c.bark) as u8,
        flags: wet,
        foot: height(levels.steps(level, foot).round() as i32),
        foot_cells: [cells(foot_x), cells(foot_z)],
        stem: byte(
            own.crown
                .map_or(0, |c| levels.steps(level, c.stem).round() as i32),
        ),
        spare: 0,
    }
}

/// Works out tiles in the background, the most urgent one first.
pub struct Workers {
    shared: Arc<Shared>,
    done: Receiver<(u32, Key, Tile)>,
    /// Counts worlds, to throw away tiles of an old one.
    world: u32,
}

struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

#[derive(Default)]
struct Queue {
    terrain: Option<(u32, Arc<Terrain>, Levels)>,
    wanted: VecDeque<Key>,
    /// What threads are at work on.
    running: Vec<Key>,
    is_over: bool,
}

impl Shared {
    /// A thread that panicked leaves nothing half done in the queue.
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Workers {
    pub fn new() -> Self {
        let shared = Arc::new(Shared {
            queue: Mutex::default(),
            changed: Condvar::new(),
        });
        let (sender, done) = channel();
        // Leave some cores to the game and to everything else.
        let cores = thread::available_parallelism().map_or(1, |n| n.get());
        for _ in 0..(cores / 2).clamp(1, 5) {
            let (shared, sender) = (shared.clone(), sender.clone());
            thread::spawn(move || work(&shared, &sender));
        }
        Self {
            shared,
            done,
            world: 0,
        }
    }

    pub fn set_terrain(&mut self, terrain: Arc<Terrain>, levels: Levels) {
        self.world += 1;
        let mut queue = self.shared.lock();
        queue.terrain = Some((self.world, terrain, levels));
        queue.wanted.clear();
        queue.running.clear();
    }

    /// Replaces what is still to be done. The first one is the most urgent.
    pub fn want(&self, keys: impl Iterator<Item = Key>) {
        let mut queue = self.shared.lock();
        let wanted = keys.filter(|key| !queue.running.contains(key)).collect();
        queue.wanted = wanted;
        if !queue.wanted.is_empty() {
            self.shared.changed.notify_all();
        }
    }

    /// Tiles that were finished since the last call.
    pub fn finished(&self) -> impl Iterator<Item = (Key, Tile)> {
        let current = |(world, key, tile)| (world == self.world).then_some((key, tile));
        self.done.try_iter().filter_map(current)
    }
}

impl Drop for Workers {
    fn drop(&mut self) {
        self.shared.lock().is_over = true;
        self.shared.changed.notify_all();
    }
}

fn work(shared: &Shared, done: &Sender<(u32, Key, Tile)>) {
    loop {
        let mut queue = shared.lock();
        let (key, (world, terrain, levels)) = loop {
            if queue.is_over {
                return;
            }
            let next = queue.wanted.pop_front();
            if let (Some(key), Some(terrain)) = (next, queue.terrain.clone()) {
                queue.running.push(key);
                break (key, terrain);
            }
            queue = shared
                .changed
                .wait(queue)
                .unwrap_or_else(PoisonError::into_inner);
        };
        drop(queue);
        let tile = Tile::new(&terrain, &levels, key);
        // Before it is taken off the list, or it could be asked for again in between.
        let is_open = done.send((world, key, tile)).is_ok();
        shared.lock().running.retain(|k| *k != key);
        if !is_open {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_level_starts_as_the_coarser_one() {
        let terrain = Terrain::with_seed(1);
        let levels = Levels::new(terrain.settings().scale);
        for level in [0, 3, 6] {
            let fine = Tile::new(&terrain, &levels, Key { level, at: [6, -3] });
            let coarse_key = Key {
                level: level + 1,
                at: [3, -2],
            };
            let coarse = Tile::new(&terrain, &levels, coarse_key);
            for (i, cell) in fine.cells.iter().enumerate() {
                let i = i as i32;
                // The tile covers the lower left quarter of the coarser one.
                let at = i % TILE / 2 + (i / TILE / 2 + TILE / 2) * TILE;
                let other = coarse.cells[at as usize];
                assert_eq!(cell.coarse_ground, other.ground * 2);
                assert_eq!(cell.coarse_top, other.top);
                assert_eq!(cell.coarse_high, other.high.saturating_mul(2));
                assert_eq!(cell.flags & COARSE_WET != 0, other.flags & WET != 0);
            }
        }
    }

    #[test]
    fn land_is_above_water() {
        let terrain = Terrain::with_seed(1);
        let levels = Levels::new(terrain.settings().scale);
        let key = Key {
            level: 8,
            at: [0, 0],
        };
        let tile = Tile::new(&terrain, &levels, key);
        let is_wet = |cell: &Cell| cell.flags & WET != 0;
        assert!(tile.cells.iter().any(is_wet) && !tile.cells.iter().all(is_wet));
        assert!(tile.cells.iter().all(|c| is_wet(c) == (c.ground < 0)));
    }

    #[test]
    fn workers_do_what_is_wanted_of_the_newest_world() {
        let mut workers = Workers::new();
        let set = |workers: &mut Workers, seed| {
            let terrain = Arc::new(Terrain::with_seed(seed));
            let levels = Levels::new(terrain.settings().scale);
            workers.set_terrain(terrain.clone(), levels);
            (terrain, levels)
        };
        let keys = [0, 1, 2, 3].map(|x| Key {
            level: 5,
            at: [x, 0],
        });
        set(&mut workers, 1);
        workers.want(keys.into_iter());
        let (terrain, levels) = set(&mut workers, 2);
        workers.want(keys.into_iter());
        let mut found = Vec::new();
        let start = Instant::now();
        while found.len() < 4 && start.elapsed() < Duration::from_secs(20) {
            found.extend(workers.finished());
            thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(found.len(), 4);
        for (key, tile) in found {
            assert!(tile.cells == Tile::new(&terrain, &levels, key).cells);
        }
    }
}
