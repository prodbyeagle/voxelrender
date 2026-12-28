//! What lies around the listener, further than the eye can see: asks the generator, so that the
//! beach behind the forest can be heard before it is loaded.

use brick_gen::{Terrain, WaterKind};
use brick_trees::Rustle;
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

/// Meters between the places that are looked at. They stay where they are when the listener moves.
pub const CELL: f32 = 3.0;
/// How far away things can be heard, in meters.
pub const REACH: f32 = 54.0;
/// How far away waves at the shore have half their power left, how far they carry, and how many cells
/// of them it takes.
pub const SEA: (f32, f32) = (5.0, 48.0);
pub const SEA_ENOUGH: f32 = 5.0;
/// After moving this far, it is time to look again, in meters.
const STALE: f32 = 2.0;
/// Smaller water than this is a pond, wherever it is, in cells.
const SMALLEST_SEA: usize = 160;
const SMALLEST_RIVER: usize = 24;

/// What sounds all the time, without anybody doing anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sea,
    River,
    Lake,
    Leaves,
    Needles,
    Sand,
}

/// Something at a place that sounds.
#[derive(Clone, Copy, Debug)]
pub struct Source {
    pub kind: Kind,
    pub at: [f32; 3],
    /// From 0 to 1.
    pub strength: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cell {
    /// The surface of the ground or the water, in meters.
    pub at: [f32; 3],
    pub biome: usize,
    pub trees: f32,
    pub is_water: bool,
    /// On land at the edge of a river or a lake.
    pub shore: bool,
    /// On land at the edge of the sea.
    pub coast: bool,
}

#[derive(Default)]
pub struct Survey {
    pub sources: Vec<Source>,
    pub cells: Vec<Cell>,
}

impl Survey {
    /// Looks at everything around a place given in meters.
    pub fn new(terrain: &Terrain, [x, z]: [f32; 2]) -> Self {
        let voxel = terrain.settings().scale.meters();
        let radius = (REACH / CELL) as i32;
        let side = 2 * radius + 1;
        let [first_x, first_z] = [x, z].map(|c| (c / CELL).round() as i32 - radius);
        let place = |i: i32| [(first_x + i % side) as f32, (first_z + i / side) as f32];
        let site = |i: i32| {
            let [x, z] = place(i).map(|c| (c * CELL / voxel) as i32);
            terrain.site(x, z, f64::from(CELL * 0.25 / voxel))
        };
        let mut sites: Vec<_> = (0..side * side).map(site).collect();
        let mut water: Vec<_> = sites.iter().map(|site| site.water).collect();
        find_ponds(&mut water, side as usize);
        sites
            .iter_mut()
            .zip(water)
            .for_each(|(site, water)| site.water = water);
        let mut survey = Self::default();
        for (i, site) in sites.iter().enumerate() {
            let (column, row) = (i as i32 % side, i as i32 / side);
            let [cell_x, cell_z] = place(i as i32).map(|c| c * CELL);
            if (cell_x - x).hypot(cell_z - z) > REACH {
                continue;
            }
            let at = [cell_x, site.height.max(0) as f32 * voxel, cell_z];
            let around = [(1, 0), (-1, 0), (0, 1), (0, -1)].map(|(dx, dz)| {
                let (column, row) = (column + dx, row + dz);
                let inside = (0..side).contains(&column) && (0..side).contains(&row);
                inside.then(|| &sites[(column + row * side) as usize])
            });
            let meets =
                |kind: Option<WaterKind>| around.iter().flatten().any(|other| other.water == kind);
            let mut add = |kind, strength| {
                survey.sources.push(Source { kind, at, strength });
            };
            match site.water {
                // Waves break at the shore. Further out, the sea is nearly silent.
                Some(WaterKind::Sea) => add(Kind::Sea, if meets(None) { 1.0 } else { 0.005 }),
                Some(WaterKind::River) => add(Kind::River, 1.0),
                Some(WaterKind::Lake) if meets(None) => add(Kind::Lake, 1.0),
                Some(WaterKind::Lake) => {}
                None => {
                    let biome = &terrain.biomes()[site.biome];
                    for (kind, sound) in [
                        (Kind::Needles, Rustle::Needles),
                        (Kind::Leaves, Rustle::Leaves),
                    ] {
                        let share = terrain.rustling(site.biome, sound);
                        if share > 0.0 {
                            add(kind, site.trees * share);
                        }
                    }
                    if biome.dunes > 0.0 {
                        add(Kind::Sand, biome.dunes.min(1.0));
                    }
                }
            }
            let coast = meets(Some(WaterKind::Sea)) && site.water.is_none();
            let fresh = meets(Some(WaterKind::River)) || meets(Some(WaterKind::Lake));
            survey.cells.push(Cell {
                at,
                biome: site.biome,
                trees: site.trees,
                is_water: site.water.is_some(),
                shore: site.water.is_none() && fresh,
                coast,
            });
        }
        survey
    }
}

/// Turns water that is too small to be a sea or a river into lakes. It belongs together where it
/// touches. What goes on beyond the edge may be large, so it stays what it is.
fn find_ponds(water: &mut [Option<WaterKind>], side: usize) {
    let mut seen = vec![false; water.len()];
    for start in 0..water.len() {
        if water[start].is_none() || seen[start] {
            continue;
        }
        seen[start] = true;
        let mut body = vec![start];
        let mut next = 0;
        while let Some(&i) = body.get(next) {
            next += 1;
            let (x, z) = (i % side, i / side);
            let around = [
                (x > 0).then(|| i - 1),
                (x + 1 < side).then_some(i + 1),
                (z > 0).then(|| i - side),
                (z + 1 < side).then_some(i + side),
            ];
            for i in around.into_iter().flatten() {
                if water[i].is_some() && !seen[i] {
                    seen[i] = true;
                    body.push(i);
                }
            }
        }
        let is_cut_off = body.iter().any(|i| {
            let (x, z) = (i % side, i / side);
            x == 0 || z == 0 || x + 1 == side || z + 1 == side
        });
        if is_cut_off {
            continue;
        }
        for i in &body {
            let smallest = match water[*i] {
                Some(WaterKind::Sea) => SMALLEST_SEA,
                Some(WaterKind::River) => SMALLEST_RIVER,
                _ => 0,
            };
            if body.len() < smallest {
                water[*i] = Some(WaterKind::Lake);
            }
        }
    }
}

/// Everything of one kind, as it arrives at the listener.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Heard {
    /// From 0 to 1.
    pub gain: f32,
    /// Where most of it comes from, and how much it comes from everywhere, from 0 to 1.
    pub direction: [f32; 3],
    pub spread: f32,
    /// On average, in meters. What is close counts more.
    pub distance: f32,
}

/// Adds up sources. Each has half its power left at `near` and none at `far`, and `enough` of them
/// close by are as loud as it gets.
pub fn gather(
    sources: impl Iterator<Item = ([f32; 3], f32)>,
    ear: [f32; 3],
    (near, far): (f32, f32),
    enough: f32,
) -> Heard {
    let (mut power, mut toward, mut distances) = (0.0, [0.0; 3], 0.0);
    for (at, strength) in sources {
        let offset: [f32; 3] = std::array::from_fn(|i| at[i] - ear[i]);
        let distance = offset.iter().map(|o| o * o).sum::<f32>().sqrt();
        // Fades out over the last part of the way, instead of stopping at an edge.
        let left = ((far - distance) / (far * 0.6)).clamp(0.0, 1.0);
        let share = strength * left * left * near * near / (near * near + distance * distance);
        power += share;
        distances += distance * share;
        // What is right here is everywhere.
        let pull = share / distance.max(near * 0.5);
        toward
            .iter_mut()
            .zip(offset)
            .for_each(|(t, o)| *t += o * pull);
    }
    if power < 1e-6 {
        return Heard::default();
    }
    let length = toward.iter().map(|t| t * t).sum::<f32>().sqrt();
    Heard {
        gain: (power / enough).min(1.0).sqrt(),
        direction: toward.map(|t| t / length.max(1e-6)),
        spread: 1.0 - (length / power).min(1.0),
        distance: distances / power,
    }
}

/// Looks around on a thread of its own.
pub struct Surveyor {
    requests: Sender<(Arc<Terrain>, [f32; 2])>,
    results: Receiver<(Arc<Terrain>, Survey)>,
    /// Where and in which world it looked last, or is looking.
    asked: Option<(Arc<Terrain>, [f32; 2])>,
    waiting: bool,
    pub survey: Survey,
}

impl Surveyor {
    pub fn new() -> Self {
        let (requests, jobs) = channel::<(Arc<Terrain>, [f32; 2])>();
        let (finished, results) = channel();
        thread::spawn(move || {
            while let Ok((terrain, at)) = jobs.recv() {
                let survey = Survey::new(&terrain, at);
                if finished.send((terrain, survey)).is_err() {
                    return;
                }
            }
        });
        Self {
            requests,
            results,
            asked: None,
            waiting: false,
            survey: Survey::default(),
        }
    }

    /// Takes a finished survey, and asks for another one if the listener has moved.
    pub fn follow(&mut self, terrain: &Arc<Terrain>, at: [f32; 2]) {
        while let Ok((of, survey)) = self.results.try_recv() {
            self.waiting = false;
            if Arc::ptr_eq(&of, terrain) {
                self.survey = survey;
            }
        }
        let is_current = self.asked.as_ref().is_some_and(|(of, last)| {
            Arc::ptr_eq(of, terrain) && (last[0] - at[0]).hypot(last[1] - at[1]) < STALE
        });
        if !is_current && !self.waiting {
            self.waiting = self.requests.send((terrain.clone(), at)).is_ok();
            self.asked = Some((terrain.clone(), at));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Walks from inland to the sea and returns what one hears of it, in steps of 3 m.
    fn walk_to_the_beach(terrain: &Terrain) -> Option<Vec<(f32, Heard, [f32; 2])>> {
        let voxel = terrain.settings().scale.meters();
        let water = |x: f32, z: f32| {
            let [x, z] = [x, z].map(|c| (c / voxel) as i32);
            terrain.site(x, z, 20.0).water
        };
        // A coast that one can walk to for 90 m without passing other water.
        for i in 0..4000 {
            let angle = i as f32 * 2.399_963;
            let distance = 12.0 * (i as f32).sqrt();
            let [x, z] = [angle.cos() * distance, angle.sin() * distance];
            for (dx, dz) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
                let at = |s: f32| [x + dx * s, z + dz * s];
                let dry = (0..30).all(|s| {
                    let [x, z] = at(s as f32 * -3.0);
                    water(x, z).is_none()
                });
                let wet = (2..20).all(|s| {
                    let [x, z] = at(s as f32 * 3.0);
                    water(x, z) == Some(WaterKind::Sea)
                });
                if !(dry && wet) {
                    continue;
                }
                let steps = (0..30).rev().map(|s| {
                    let distance = s as f32 * 3.0;
                    let [x, z] = at(-distance);
                    let survey = Survey::new(terrain, [x, z]);
                    let sea = survey.sources.iter().filter(|s| s.kind == Kind::Sea);
                    let sea = sea.map(|s| (s.at, s.strength));
                    let heard = gather(sea, [x, 1.0, z], SEA, SEA_ENOUGH);
                    (distance, heard, [dx, dz])
                });
                let steps: Vec<_> = steps.collect();
                // Straight towards the only coast around: nothing heard up to 50 m before it.
                if steps[..=12].iter().all(|step| step.1.gain < 0.02) {
                    return Some(steps);
                }
            }
        }
        None
    }

    #[test]
    fn without_water_none_is_heard() {
        let (biomes, trees) = brick_gen::included();
        let settings = brick_gen::WorldSettings {
            seed: 1,
            water: false,
            ..Default::default()
        };
        let dry = Terrain::new(settings, biomes, &trees);
        let wet = Terrain::with_seed(1);
        let meters = wet.settings().scale.meters();
        let sea = (0..1000)
            .map(|i| i * 500)
            .find(|&x| wet.site(x, 0, 20.0).water.is_some())
            .expect("water along the way");
        let at = [sea as f32 * meters, 0.0];
        assert!(Survey::new(&wet, at).cells.iter().any(|cell| cell.is_water));
        let survey = Survey::new(&dry, at);
        let is_water = |kind| matches!(kind, Kind::Sea | Kind::River | Kind::Lake);
        assert!(!survey.sources.iter().any(|source| is_water(source.kind)));
        assert!(!survey.cells.is_empty());
        for cell in &survey.cells {
            assert!(
                !cell.is_water && !cell.shore && !cell.coast,
                "{:?}",
                cell.at
            );
        }
    }

    #[test]
    fn the_beach_gets_louder_on_the_way_there() {
        let terrains = (1..9).map(Terrain::with_seed);
        let walks: Vec<_> = terrains.filter_map(|t| walk_to_the_beach(&t)).collect();
        assert!(!walks.is_empty(), "no beach found");
        for walk in walks {
            let gains: Vec<String> = walk.iter().map(|w| format!("{:.2}", w.1.gain)).collect();
            println!("{}", gains.join(" "));
            let gain = |i: usize| walk[i].1.gain;
            // Never much quieter than before, although the map moves on in steps.
            let rises = walk
                .windows(2)
                .all(|w| w[1].1.gain > w[0].1.gain * 0.9 - 0.005);
            assert!(rises, "{gains:?}");
            // The water may begin a few meters further on.
            assert!(gain(walk.len() - 1) > 0.35, "{gains:?}");
            // Nothing from 60 m away, and a little from 30 m, from where it is.
            assert!(gain(walk.len() - 21) < 0.02, "{gains:?}");
            let (_, heard, [dx, dz]) = walk[walk.len() - 11];
            assert!((0.02..0.5).contains(&heard.gain), "{gains:?}");
            let ahead = heard.direction[0] * dx + heard.direction[2] * dz;
            assert!(ahead > 0.5, "from {:?}", heard.direction);
        }
    }

    #[test]
    fn what_is_around_is_heard_from_everywhere() {
        let ring = |count: usize| {
            (0..count).map(move |i| {
                let (sin, cos) = (i as f32 / 16.0 * std::f32::consts::TAU).sin_cos();
                ([cos * 20.0, 0.0, sin * 20.0], 1.0)
            })
        };
        let around = gather(ring(16), [0.0; 3], (8.0, REACH), 3.0);
        assert!(around.spread > 0.95);
        let one_side = gather(ring(3), [0.0; 3], (8.0, REACH), 3.0);
        assert!(one_side.spread < 0.1 && one_side.gain < around.gain);
        assert_eq!(
            gather(ring(0), [0.0; 3], (8.0, REACH), 3.0),
            Heard::default()
        );
    }

    #[test]
    fn ponds_are_neither_seas_nor_rivers() {
        const SIDE: usize = 30;
        let mut water = vec![None; SIDE * SIDE];
        for (kind, area) in [
            (WaterKind::Sea, [1..4, 1..4]),
            (WaterKind::River, [6..9, 1..4]),
            (WaterKind::Sea, [20..23, 0..3]),
            (WaterKind::Sea, [1..29, 10..20]),
            (WaterKind::River, [1..29, 25..27]),
        ] {
            let [xs, zs] = area;
            for z in zs {
                xs.clone().for_each(|x| water[x + z * SIDE] = Some(kind));
            }
        }
        find_ponds(&mut water, SIDE);
        let at = |x: usize, z: usize| water[x + z * SIDE];
        assert_eq!(at(1, 1), Some(WaterKind::Lake));
        assert_eq!(at(7, 1), Some(WaterKind::Lake));
        assert_eq!(at(7, 15), Some(WaterKind::Sea));
        assert_eq!(at(7, 26), Some(WaterKind::River));
        assert_eq!(at(21, 1), Some(WaterKind::Sea), "may go on outside");
        assert_eq!(at(5, 1), None);
    }

    #[test]
    fn looking_around_is_quick() {
        let terrain = Terrain::with_seed(1);
        let start = std::time::Instant::now();
        let survey = Survey::new(&terrain, [0.0, 0.0]);
        println!("{} places in {:?}", survey.cells.len(), start.elapsed());
        assert!(start.elapsed().as_millis() < 250);
    }
}
