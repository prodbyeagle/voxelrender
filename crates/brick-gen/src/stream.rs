//! Keeps the rings centered on the viewer, generating what comes into range in the background.

use crate::Terrain;
use crate::terrain::{Filling, Grounds};
use brick_core::trace::{self, Lane};
use brick_core::warn;
use brick_world::{BRICK_SIZE, Brick, Cell, MAX_BRICKS, PALETTE_SIZE};
use brick_world::{
    CellBox, RING_CELLS, RING_LEVELS, RING_VOXELS, RingUpdate, Voxels, WaterTexel, cell_index,
    is_plant, materials::AIR, measure_empty_space,
};
use std::cell;
use std::cmp::Reverse;
use std::num::NonZero;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const CELLS: i32 = RING_CELLS as i32;
/// Rings move in steps of this many cells.
const SHIFT_CELLS: i32 = 8;
/// How far the viewer may be from a ring's center before it moves, in cells. More than half a
/// step, so that walking back and forth across a line does not move the ring every time.
const SLACK_CELLS: i32 = 6;
/// A ring starts as a tower this many cells wide around the viewer, and then grows to its full size
/// in steps. The first one takes a fraction of the time, and holds what matters most. It has the full
/// height, as most of the time goes into columns of land, and each would be worked out once more for
/// every step upwards.
const CORE_CELLS: i32 = 56;
const GROW_CELLS: i32 = 48;
/// A ring is no use once the viewer is this close to the end of what is filled, in cells.
const MARGIN_CELLS: i32 = 10;
/// Rings look this many seconds ahead, but no further than some cells.
const LOOK_AHEAD: f32 = 0.35;
const MAX_LEAD_CELLS: i32 = 8;

/// Where the viewer is, and where it is going, in voxels and voxels per second.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Focus {
    pub position: [i32; 3],
    pub velocity: [i32; 3],
    /// Whether nobody sees the world yet. Rings are then built whole, which is faster than letting
    /// them grow from the inside.
    pub at_once: bool,
    /// How many rings are wanted.
    pub rings: usize,
}

impl Focus {
    /// The point a ring should be centered on.
    fn target(&self, level: usize) -> [i32; 3] {
        let limit = (MAX_LEAD_CELLS * BRICK_SIZE as i32) << level;
        std::array::from_fn(|a| {
            let lead = self.velocity[a] as f32 * LOOK_AHEAD;
            self.position[a] + (lead as i32).clamp(-limit, limit)
        })
    }
}

struct Ring {
    origin: [i32; 3],
    filled: CellBox,
    cells: Arc<[Cell]>,
    water: Vec<WaterTexel>,
}

const FULL: CellBox = [[0; 3], [CELLS; 3]];

impl Ring {
    /// The cell a world position is in. May lie outside of the ring.
    fn cell_at(&self, level: usize, position: [i32; 3]) -> [i32; 3] {
        let size = (BRICK_SIZE as i32) << level;
        std::array::from_fn(|a| (position[a] - self.origin[a]).div_euclid(size))
    }

    fn is_full(&self) -> bool {
        self.filled == FULL
    }
}

/// Builds rings, reusing what the last version of each already holds.
pub struct Builder {
    terrain: Arc<Terrain>,
    threads: usize,
    rings: [Option<Ring>; RING_LEVELS],
    /// Brick slots that were used before and are free again.
    free: Vec<u32>,
    /// Slots from here on were never used.
    next: u32,
    last_timings: BuildTimings,
}

/// Time spent in the main phases of the most recently built ring.
#[derive(Clone, Copy, Debug, Default)]
pub struct BuildTimings {
    pub fill: Duration,
    pub slots: Duration,
    pub empty_space: Duration,
    pub reuse: Duration,
}

impl Builder {
    pub fn new(terrain: Arc<Terrain>, threads: usize) -> Self {
        Self {
            terrain,
            threads,
            rings: Default::default(),
            free: Vec::new(),
            next: 0,
            last_timings: BuildTimings::default(),
        }
    }

    pub fn last_timings(&self) -> BuildTimings {
        self.last_timings
    }

    /// Takes back the slots of an update's `freed` list, once nothing reads them anymore.
    pub fn release(&mut self, slots: Vec<u32>) {
        self.free.extend(slots);
    }

    /// Does the most urgent piece of work, or returns `None` if every ring is as it should be.
    pub fn advance(&mut self, focus: Focus) -> Option<RingUpdate> {
        // First, rings the viewer is not inside of. From coarse to fine, as each one is a visible
        // step up from the last. A stale ring leaves a hole where the viewer is, however fast the
        // viewer moves, so it is rebuilt at once.
        for level in (0..focus.rings).rev() {
            if self.surrounds(level, focus.position) {
                continue;
            }
            // A ring the viewer only just left keeps its detail, and moves and grows toward the
            // viewer. Only a ring the viewer is far from starts again from its core.
            if self.is_near(level, focus) {
                return Some(self.improve(level, focus));
            }
            return Some(self.start(level, focus));
        }
        // Then the one that lacks the most: rings that are off center, or not full yet. Of several
        // that lack the same, the finest, as detail close to the viewer is easier to notice.
        let (_, Reverse(level)) = (0..focus.rings)
            .filter_map(|level| Some((self.missing(level, focus)?, Reverse(level))))
            .max()?;
        Some(self.improve(level, focus))
    }

    /// Builds the core of a ring from nothing.
    fn start(&mut self, level: usize, focus: Focus) -> RingUpdate {
        let half = CORE_CELLS / 2;
        let (low, high) = (CELLS / 2 - half, CELLS / 2 + half);
        let core = [[low, 0, low], [high, CELLS, high]];
        let filled = if focus.at_once { FULL } else { core };
        self.build(level, centered(level, focus.target(level)), filled)
    }

    /// Centers a ring if it needs to be, and grows it by a step.
    fn improve(&mut self, level: usize, focus: Focus) -> RingUpdate {
        let (origin, grown) = self.next_step(level, focus);
        let filled = grown.map(|corner| corner.map(|cell| cell.clamp(0, CELLS)));
        self.build(level, origin, if focus.at_once { FULL } else { filled })
    }

    /// Where a loaded ring should be, and what is filled there once it has grown by a step in every
    /// direction. That box may reach out of the ring.
    fn next_step(&self, level: usize, focus: Focus) -> ([i32; 3], CellBox) {
        let ring = self.rings[level].as_ref().expect("the ring is loaded");
        let origin = if self.off_center(level, focus) > SLACK_CELLS {
            centered(level, focus.target(level))
        } else {
            ring.origin
        };
        let cell_size = (BRICK_SIZE as i32) << level;
        let moved: [i32; 3] = std::array::from_fn(|a| (origin[a] - ring.origin[a]) / cell_size);
        let [low, high] = ring.filled;
        let grown = [
            std::array::from_fn(|a| low[a] - moved[a] - GROW_CELLS),
            std::array::from_fn(|a| high[a] - moved[a] + GROW_CELLS),
        ];
        (origin, grown)
    }

    fn surrounds(&self, level: usize, position: [i32; 3]) -> bool {
        self.rings[level].as_ref().is_some_and(|ring| {
            let at = ring.cell_at(level, position);
            let [low, high] = ring.filled;
            (0..3).all(|a| at[a] >= low[a] + MARGIN_CELLS && at[a] < high[a] - MARGIN_CELLS)
        })
    }

    /// Whether one step of [`Builder::improve`] would leave the viewer inside a loaded ring. Checked
    /// in the ring's new position, since moving it moves what it already holds.
    fn is_near(&self, level: usize, focus: Focus) -> bool {
        if self.rings[level].is_none() {
            return false;
        }
        let (origin, [low, high]) = self.next_step(level, focus);
        let cell_size = (BRICK_SIZE as i32) << level;
        (0..3).all(|a| {
            let at = (focus.position[a] - origin[a]).div_euclid(cell_size);
            at >= low[a] + MARGIN_CELLS && at < high[a] - MARGIN_CELLS
        })
    }

    /// Cells between a ring's center and where it should be.
    fn off_center(&self, level: usize, focus: Focus) -> i32 {
        let ring = self.rings[level].as_ref().expect("the ring is loaded");
        let at = ring.cell_at(level, focus.target(level));
        let distance = at.iter().map(|c| (c - CELLS / 2).abs()).max();
        distance.unwrap_or(0)
    }

    /// How many cells are missing between what is filled of a ring and where it should end, on the
    /// side where it is the most. A coarser ring stands in for them. All rings take up about as much
    /// of the image, so this says how much of it is too coarse. `None` if the ring can wait.
    fn missing(&self, level: usize, focus: Focus) -> Option<i32> {
        let ring = self.rings[level].as_ref().expect("the ring is loaded");
        if ring.is_full() && self.off_center(level, focus) <= SLACK_CELLS {
            return None;
        }
        let at = ring.cell_at(level, focus.target(level));
        let [low, high] = ring.filled;
        let reach = (0..3).map(|a| (at[a] - low[a]).min(high[a] - at[a])).min();
        reach.map(|reach| CELLS / 2 - reach)
    }

    /// Builds a ring so that the given box is filled.
    fn build(&mut self, level: usize, origin: [i32; 3], filled: CellBox) -> RingUpdate {
        let mut timings = BuildTimings::default();
        let phase = Instant::now();
        const N: usize = RING_CELLS;
        let cell_size = (BRICK_SIZE as i32) << level;
        let old = self.rings[level].take();
        let terrain = &self.terrain;
        terrain.grow_trees(level, origin, self.threads);

        let first = origin.map(|o| o / cell_size);
        let grounds = Grounds::new(terrain, level, [first[0], first[2]], CELLS);

        // Each z slab is one job. Bricks are numbered afterwards, in order, so that the result
        // does not depend on how the threads take turns.
        let mut cells = vec![Cell::EMPTY; N * N * N];
        let mut new_bricks: Vec<Vec<(usize, Brick)>> = (0..N).map(|_| Vec::new()).collect();
        let jobs = cells.chunks_mut(N * N).zip(&mut new_bricks).enumerate();
        let jobs = jobs.filter(|(z, _)| (filled[0][2]..filled[1][2]).contains(&(*z as i32)));
        let jobs = Mutex::new(jobs);
        // Growing a ring does not move it.
        let mut water = match &old {
            Some(old) if old.origin == origin => old.water.clone(),
            _ => Vec::new(),
        };
        thread::scope(|scope| {
            if water.is_empty() {
                scope.spawn(|| water = terrain.water_map(level, origin));
            }
            for _ in 0..self.threads {
                scope.spawn(|| {
                    loop {
                        let job = jobs.lock().expect("a generator thread panicked").next();
                        let Some((z, (cells, bricks))) = job else {
                            break;
                        };
                        let slab = Slab {
                            level,
                            origin,
                            filled,
                            z,
                        };
                        slab.fill((terrain, &grounds), old.as_ref(), cells, bricks);
                    }
                });
            }
        });
        timings.fill = phase.elapsed();
        trace::since(Lane::Generation, "Füllen", Some(level as u8), phase);

        let phase = Instant::now();
        let bricks_in_layers = new_bricks.iter().map(Vec::len).collect();
        let mut bricks = Vec::new();
        let mut dropped = 0;
        for (index, brick) in new_bricks.into_iter().flatten() {
            let slot = self.free.pop().or_else(|| {
                let slot = self.next;
                ((slot as usize) < MAX_BRICKS).then(|| {
                    self.next += 1;
                    slot
                })
            });
            cells[index] = match slot {
                Some(slot) => {
                    bricks.push((slot, brick));
                    Cell::brick(slot as usize)
                }
                // Out of room. A plain block looks better than a hole.
                None => {
                    dropped += 1;
                    Cell::uniform(brick_world::materials::STONE)
                }
            };
        }
        if dropped > 0 {
            warn!("ring {level}: no room for {dropped} bricks, which are plain stone now");
        }
        timings.slots = phase.elapsed();
        trace::since(Lane::Generation, "Steckplätze", Some(level as u8), phase);
        let phase = Instant::now();
        measure_empty_space(&mut cells);
        timings.empty_space = phase.elapsed();
        trace::since(Lane::Generation, "Leerer Raum", Some(level as u8), phase);

        let phase = Instant::now();
        let freed = old.map_or(Vec::new(), |old| {
            let moved: [i32; 3] = std::array::from_fn(|a| (origin[a] - old.origin[a]) / cell_size);
            let leaves = |i: usize| {
                let at = [i % N, i / N % N, i / (N * N)];
                let now = |a: usize| at[a] as i32 - moved[a];
                (0..3).any(|a| !(filled[0][a]..filled[1][a]).contains(&now(a)))
            };
            let bricks = old.cells.iter().enumerate();
            let bricks = bricks.filter_map(|(i, cell)| Some((i, cell.as_brick()?)));
            bricks
                .filter(|(i, _)| leaves(*i))
                .map(|(_, slot)| slot as u32)
                .collect()
        });
        timings.reuse = phase.elapsed();
        trace::since(
            Lane::Generation,
            "Wiederverwenden",
            Some(level as u8),
            phase,
        );
        let cells: Arc<[Cell]> = cells.into();
        self.rings[level] = Some(Ring {
            origin,
            filled,
            cells: Arc::clone(&cells),
            water: water.clone(),
        });
        self.last_timings = timings;
        RingUpdate {
            level,
            origin,
            filled,
            cells,
            water,
            bricks,
            bricks_in_layers,
            freed,
        }
    }
}

/// The origin of a ring centered on a position, rounded to the nearest step.
fn centered(level: usize, position: [i32; 3]) -> [i32; 3] {
    let step = (BRICK_SIZE as i32 * SHIFT_CELLS) << level;
    position.map(|p| (p + step / 2).div_euclid(step) * step - (RING_VOXELS << level) / 2)
}

/// One layer of cells of a ring.
struct Slab {
    level: usize,
    origin: [i32; 3],
    filled: CellBox,
    z: usize,
}

impl Slab {
    fn fill(
        &self,
        (terrain, grounds): (&Terrain, &Grounds),
        old: Option<&Ring>,
        cells: &mut [Cell],
        bricks: &mut Vec<(usize, Brick)>,
    ) {
        const N: usize = RING_CELLS;
        let cell_size = (BRICK_SIZE as i32) << self.level;
        let first = self.origin.map(|o| o / cell_size);
        let known = |at: [usize; 3]| {
            let old = old?;
            let moved = |a: usize| at[a] as i32 + (self.origin[a] - old.origin[a]) / cell_size;
            let at = [moved(0), moved(1), moved(2)];
            let [low, high] = old.filled;
            let inside = (0..3).all(|a| (low[a]..high[a]).contains(&at[a]));
            inside.then(|| old.cells[cell_index(at.map(|c| c as usize))])
        };
        let [low, high] = self.filled.map(|corner| corner.map(|c| c as usize));
        for x in low[0]..high[0] {
            let mut column = None;
            for y in low[1]..high[1] {
                if let Some(cell) = known([x, y, self.z]) {
                    cells[x + y * N] = cell;
                    continue;
                }
                let column = column.get_or_insert_with(|| {
                    terrain.column(grounds, first[0] + x as i32, first[2] + self.z as i32)
                });
                if old.is_none() && terrain.is_above(column, first[1] + y as i32) {
                    break;
                }
                let voxels = match terrain.brick(grounds, column, first[1] + y as i32) {
                    Filling::Uniform(material) => {
                        if material != AIR {
                            cells[x + y * N] = Cell::uniform(material);
                        }
                        continue;
                    }
                    Filling::Mixed(voxels) => voxels,
                };
                if voxels.iter().all(|v| *v == voxels[0]) {
                    cells[x + y * N] = Cell::uniform(voxels[0]);
                } else {
                    bricks.push((cell_index([x, y, self.z]), pack(&voxels)));
                }
            }
        }
    }
}

/// Packs a brick. Where too many materials meet, as happens far away at the borders of biomes, the
/// rarest ones turn into the most common one. Plants go first, as nobody misses a single one.
fn pack(voxels: &Voxels) -> Brick {
    if let Ok(brick) = Brick::pack(voxels) {
        return brick;
    }
    let mut counts: Vec<(usize, u16)> = Vec::new();
    for voxel in voxels.iter().filter(|v| **v != 0) {
        match counts.iter_mut().find(|(_, material)| material == voxel) {
            Some((count, _)) => *count += 1,
            None => counts.push((1, *voxel)),
        }
    }
    counts.sort_by_key(|(count, voxel)| (is_plant(*voxel), Reverse((*count, *voxel))));
    let common = &counts[..PALETTE_SIZE];
    let keep = |voxel: &u16| *voxel == 0 || common.iter().any(|(_, material)| material == voxel);
    let reduced = voxels.map(|voxel| match voxel {
        _ if keep(&voxel) => voxel,
        _ if is_plant(voxel) => 0,
        _ => common[0].1,
    });
    Brick::pack(&reduced).expect("the materials fit")
}

/// Runs a [`Builder`] on background threads.
///
/// It builds one ring at a time, and only when asked. A ring built ahead of time would be centered on
/// where the viewer was, and be late already when it gets into view.
pub struct Streamer {
    focus: cell::Cell<Focus>,
    /// Whether an answer to the last request is still to come.
    is_waiting: cell::Cell<bool>,
    requests: Sender<Focus>,
    updates: Receiver<Option<RingUpdate>>,
    released: Sender<Vec<u32>>,
}

impl Streamer {
    pub fn new(terrain: Arc<Terrain>, focus: Focus) -> Self {
        let (requests, wanted) = channel();
        let (sender, updates) = channel();
        let (released, slots) = channel();
        thread::spawn(move || work(terrain, &wanted, &sender, &slots));
        Self {
            focus: cell::Cell::new(focus),
            is_waiting: cell::Cell::new(false),
            requests,
            updates,
            released,
        }
    }

    /// Where the viewer is, for the next ring that is asked for.
    pub fn set_focus(&self, focus: Focus) {
        self.focus.set(focus);
    }

    /// Asks for the most urgent ring. Best done shortly before there is a use for it. Does nothing
    /// while the last one that was asked for is not there yet.
    pub fn request(&self) {
        if !self.is_waiting.replace(true) {
            // Fails only if the generator is gone. The world then stays as it is.
            let _ = self.requests.send(self.focus.get());
        }
    }

    /// The ring that was asked for, once it is finished.
    pub fn poll(&self) -> Option<RingUpdate> {
        let answer = self.updates.try_recv().ok()?;
        self.is_waiting.set(false);
        answer
    }

    /// Asks for the next ring and waits for it. Returns `None` once everything around the viewer is
    /// in place.
    pub fn wait(&self) -> Option<RingUpdate> {
        self.request();
        self.is_waiting.set(false);
        self.updates.recv().expect("world generation failed")
    }

    /// See [`Builder::release`].
    pub fn release(&self, slots: Vec<u32>) {
        // Fails only if the generator is gone, and then nobody needs the slots.
        let _ = self.released.send(slots);
    }
}

fn cores() -> usize {
    thread::available_parallelism().map_or(1, NonZero::get)
}

/// Threads that build rings while the game runs. Two cores are left to the renderer and the system.
pub fn background_threads() -> usize {
    cores().saturating_sub(2).max(1)
}

/// Answers every request with a ring, or with `None` if there is nothing left to do. Ends together
/// with the [`Streamer`].
fn work(
    terrain: Arc<Terrain>,
    requests: &Receiver<Focus>,
    updates: &Sender<Option<RingUpdate>>,
    slots: &Receiver<Vec<u32>>,
) {
    let (all, background) = (cores(), background_threads());
    let mut builder = Builder::new(terrain, all);
    for focus in requests {
        // While there is nothing to see yet, nothing else needs a core.
        builder.threads = if focus.at_once { all } else { background };
        slots.try_iter().for_each(|slots| builder.release(slots));
        if updates.send(builder.advance(focus)).is_err() {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use brick_core::bytes_of;
    use brick_world::World;

    /// With caves, which are off by default.
    fn world() -> Arc<Terrain> {
        let settings = crate::WorldSettings {
            caves: 1.0,
            ..Default::default()
        };
        let (biomes, trees) = crate::included();
        Arc::new(Terrain::new(settings, biomes, &trees))
    }

    /// 64-bit FNV-1a.
    fn fingerprint(update: &RingUpdate) -> u64 {
        let bricks: Vec<Brick> = update.bricks.iter().map(|(_, brick)| *brick).collect();
        let cells = bytes_of(&update.cells).iter().chain(bytes_of(&bricks));
        let bytes = cells.chain(bytes_of(&update.water));
        bytes.fold(0xCBF2_9CE4_8422_2325, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01B3)
        })
    }

    #[test]
    fn worlds_only_change_on_purpose() {
        let mut builder = Builder::new(world(), 8);
        let hash = [0, 4]
            .map(|level| fingerprint(&builder.build(level, centered(level, [0, 100, 0]), FULL)));
        // If you changed the generator deliberately, update these values.
        assert_eq!(
            hash,
            [0x9674_e6f6_489a_373e, 0xa413_745b_3419_6b27],
            "new hashes: {hash:#018x?}"
        );
    }

    /// Moving a ring must give the same world as building it from scratch, without losing slots.
    #[test]
    fn moving_a_ring_matches_building_it_anew() {
        let here = centered(1, [0, 100, 0]);
        let there = centered(1, [300, 40, -170]);
        let half = [[10, 20, 0], [CELLS, 100, 90]];
        let mut moving = Builder::new(world(), 8);
        let first = moving.build(1, here, half);
        let second = moving.build(1, there, FULL);
        let fresh = Builder::new(world(), 3).build(1, there, FULL);
        assert_eq!(second.origin, fresh.origin);

        let used = |cells: &[Cell]| cells.iter().filter(|c| c.as_brick().is_some()).count();
        let kept = first.bricks.len() - second.freed.len();
        assert_eq!(used(&second.cells), kept + second.bricks.len());
        assert!(kept > 1000, "nothing was reused");

        let mut worlds = [World::default(), World::default()];
        worlds[0].apply(&first);
        worlds[0].apply(&second);
        worlds[1].apply(&fresh);
        let [moved, fresh] = worlds;
        assert!(moved.same_voxels(&fresh, 1));
    }

    /// Runs a builder until it is done and returns how many updates that took.
    fn settle(builder: &mut Builder, focus: Focus) -> usize {
        let updates = std::iter::from_fn(|| {
            let update = builder.advance(focus)?;
            builder.release(update.freed);
            Some(())
        });
        updates.take(200).count()
    }

    #[test]
    fn every_ring_ends_up_full_and_centered() {
        let mut builder = Builder::new(world(), 8);
        for position in [[0, 100, 0], [40, 9000, 700], [900, 100, 0]] {
            let focus = Focus {
                position,
                velocity: [0; 3],
                at_once: false,
                rings: RING_LEVELS,
            };
            assert!(settle(&mut builder, focus) < 100, "never settles");
            for level in 0..RING_LEVELS {
                assert!(builder.rings[level].as_ref().unwrap().is_full());
                assert!(builder.off_center(level, focus) <= SLACK_CELLS);
            }
        }
    }

    #[test]
    fn landing_brings_back_detail_first() {
        let mut builder = Builder::new(world(), 8);
        let at = |y| Focus {
            position: [0, y, 0],
            velocity: [0; 3],
            at_once: false,
            rings: RING_LEVELS,
        };
        settle(&mut builder, at(9000));
        // The four finest rings do not reach the ground from up there. Each needs one step.
        for level in (0..4).rev() {
            assert_eq!(builder.advance(at(100)).unwrap().level, level);
            assert!(builder.surrounds(level, [0, 100, 0]));
        }
    }

    /// A ring that is a little off center can wait for those of which there is only the core.
    #[test]
    fn the_ring_that_lacks_the_most_comes_first() {
        const COARSEST: usize = 5;
        let mut builder = Builder::new(world(), 8);
        let at = |x| Focus {
            position: [x, 100, 0],
            velocity: [0; 3],
            at_once: false,
            rings: COARSEST + 1,
        };
        settle(&mut builder, at(0));
        // Two steps of the coarsest ring. The finest ones are far behind then.
        let there = at((2 * SHIFT_CELLS * BRICK_SIZE as i32) << COARSEST);
        while !(0..=COARSEST).all(|level| builder.surrounds(level, there.position)) {
            builder.advance(there);
        }
        assert!(!builder.rings[0].as_ref().unwrap().is_full());
        assert!(builder.off_center(COARSEST, there) > SLACK_CELLS);
        let order: Vec<_> = std::iter::from_fn(|| Some(builder.advance(there)?.level)).collect();
        assert_eq!(order.last(), Some(&COARSEST), "{order:?}");
        assert!(order.len() > 4, "{order:?}");
    }

    #[test]
    fn a_ring_left_behind_is_rebuilt_even_when_flying_fast() {
        let mut builder = Builder::new(world(), 8);
        let at = |position, velocity| Focus {
            position,
            velocity,
            at_once: false,
            rings: RING_LEVELS,
        };
        settle(&mut builder, at([0, 100, 0], [0; 3]));
        // Far from the rings, at a speed at which the finest ones used to be left stale.
        let fast = at([3000, 100, 0], [3000, 0, 0]);
        assert!(settle(&mut builder, fast) < 100, "never settles");
        for level in 0..RING_LEVELS {
            assert!(
                builder.surrounds(level, fast.position),
                "level {level} has a hole"
            );
        }
    }

    #[test]
    fn a_ring_just_left_behind_keeps_its_detail() {
        let mut builder = Builder::new(world(), 8);
        let at = |position| Focus {
            position,
            velocity: [0; 3],
            at_once: false,
            rings: RING_LEVELS,
        };
        settle(&mut builder, at([0, 100, 0]));
        // Just past the edge of the full finest ring, which then has to move and grow.
        let origin = builder.rings[0].as_ref().unwrap().origin;
        let just_outside = [origin[0] + 185 * 8, origin[1] + 96 * 8, origin[2] + 96 * 8];
        let focus = at(just_outside);
        assert!(!builder.surrounds(0, focus.position));
        let update = builder.advance(focus).expect("the ring is left behind");
        assert_eq!(update.level, 0);
        let [low, high] = update.filled;
        assert!(high[0] - low[0] > CORE_CELLS, "fell back to the core");
    }

    /// A ring that waits to be taken must not have others behind it that go stale.
    #[test]
    fn rings_are_built_for_where_the_viewer_is_when_asking() {
        let at = |x| Focus {
            position: [x, 100, 0],
            velocity: [0; 3],
            at_once: false,
            rings: 1,
        };
        let next = |streamer: &Streamer| {
            streamer.request();
            let deadline = Instant::now() + Duration::from_secs(60);
            while Instant::now() < deadline {
                if let Some(update) = streamer.poll() {
                    return update;
                }
                thread::sleep(Duration::from_millis(1));
            }
            panic!("no ring arrived");
        };
        let streamer = Streamer::new(world(), at(0));
        assert_eq!(next(&streamer).origin, centered(0, [0, 100, 0]));
        // Time in which a generator that works ahead would have built the next one.
        thread::sleep(Duration::from_millis(300));
        streamer.set_focus(at(5000));
        assert_eq!(next(&streamer).origin, centered(0, [5000, 100, 0]));
    }

    #[test]
    fn bricks_with_too_many_materials_keep_the_common_ones() {
        // The common one comes last, so that the first ones seen are not the ones to keep.
        let voxels: Voxels = std::array::from_fn(|i| if i < 112 { (i % 30) as u16 } else { 100 });
        let brick = pack(&voxels);
        assert!((112..512).all(|i| brick.get(i) == 100));
        // Air stays air, and everything solid stays solid.
        assert!((0..512).all(|i| (brick.get(i) == 0) == (voxels[i] == 0)));
    }
}
