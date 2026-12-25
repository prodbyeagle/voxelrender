//! What particles start from: things that burst once, and things that go on until they are stopped, like
//! a torch or a burning sword.

use crate::effect::Effect;
use crate::layer::Layer;
use crate::pool::Pool;
use brick_core::Pod;
use brick_world::{Voxel, main_material, materials};

/// New particles of a layer that can start in one frame, each at a source of its own.
pub const MOST_ORDERS: usize = 1024;
/// A source that moves further than this in one frame, in meters, was put somewhere else.
const LEAP: f32 = 8.0;
/// Ages are rounded up or down by chance, so that some live a little longer than they should.
const LATE: (f64, f64) = (1.05, 0.2);

/// Where a source is, and what it is like. That is all the game ever says about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// In voxels of the world.
    pub at: [f64; 3],
    /// Which way it points: the blade of a sword, the middle of a ring, or up.
    pub axis: [f32; 3],
    /// What it is made of, for layers without a color of their own.
    pub material: Voxel,
    /// Multiplies the number of particles.
    pub strength: f32,
    /// In m/s, for bursts. Those that go on know it from how they move.
    pub speed: [f32; 3],
}

impl Default for Place {
    fn default() -> Self {
        Self {
            at: [0.0; 3],
            axis: [0.0, 1.0, 0.0],
            material: materials::STONE,
            strength: 1.0,
            speed: [0.0; 3],
        }
    }
}

/// A source that goes on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceId(u32);

#[derive(Debug)]
struct Running {
    id: SourceId,
    effect: usize,
    place: Place,
    last: Place,
    /// Parts of particles that every layer still has to make.
    owed: Vec<f32>,
}

/// Particles of one layer that start in this frame, along the way of their source.
#[derive(Clone, Copy, Debug)]
struct Order {
    /// Among those of all effects.
    layer: u32,
    from: Place,
    to: Place,
    /// Where they are stored.
    slot: u32,
    count: u32,
    seed: u32,
}

/// `Order` in the shader. Positions are relative to the camera and in voxels, like speeds.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct OrderView {
    from: [f32; 3],
    /// The number of its first particle among all that start in this frame.
    first: u32,
    to: [f32; 3],
    slot: u32,
    from_axis: [f32; 3],
    layer: u32,
    to_axis: [f32; 3],
    material: u32,
    speed: [f32; 3],
    seed: u32,
}

// SAFETY: `repr(C)`, and every field is a 4-byte number or an array of them, so there is no padding.
unsafe impl Pod for OrderView {}

#[derive(Debug, Default)]
pub struct Sources {
    running: Vec<Running>,
    orders: Vec<Order>,
    pool: Pool,
    /// Seconds that have passed for all of them.
    now: f64,
    /// That have passed since the last frame.
    step: f32,
    next_id: u32,
    seed: u32,
}

impl Sources {
    /// Lets everything start at once that an effect has for that.
    pub fn burst(&mut self, effects: &[Effect], effect: usize, place: &Place, share: f32) {
        for (i, layer) in emitters(effects, effect) {
            let count = layer.numbers.at_once * place.strength * share;
            // Small numbers come out right on average.
            let count = (count + self.chance()) as usize;
            self.order(effects, (effect, i), (*place, *place), count);
        }
    }

    /// The same, and goes on with everything that has a rate.
    pub fn start(
        &mut self,
        effects: &[Effect],
        effect: usize,
        place: &Place,
        share: f32,
    ) -> SourceId {
        self.burst(effects, effect, place, share);
        self.next_id += 1;
        let id = SourceId(self.next_id);
        self.running.push(Running {
            id,
            effect,
            place: *place,
            last: *place,
            owed: Vec::new(),
        });
        id
    }

    /// Particles start all along the way from where the source was in the last frame.
    pub fn move_to(&mut self, id: SourceId, place: &Place) {
        if let Some(running) = self.running.iter_mut().find(|running| running.id == id) {
            running.place = *place;
        }
    }

    /// Particles that are there already live on.
    pub fn stop(&mut self, id: SourceId) {
        self.running.retain(|running| running.id != id);
    }

    /// Forgets all particles, and all sources with them.
    pub fn clear(&mut self) {
        *self = Self {
            next_id: self.next_id,
            ..Self::default()
        };
    }

    /// Lets time pass. `share` multiplies the number of particles, and `meters` is the size of a voxel.
    pub fn advance(&mut self, effects: &[Effect], seconds: f32, share: f32, meters: f32) {
        self.now += f64::from(seconds);
        self.step += seconds;
        self.pool.free(self.now);
        if seconds <= 0.0 {
            return;
        }
        for i in 0..self.running.len() {
            let running = &mut self.running[i];
            let (effect, mut last, mut place) = (running.effect, running.last, running.place);
            running.last = place;
            let way: [f32; 3] = std::array::from_fn(|a| (place.at[a] - last.at[a]) as f32 * meters);
            let mut length = way.iter().map(|c| c * c).sum::<f32>().sqrt();
            if length > LEAP {
                (last, length) = (place, 0.0);
            }
            place.speed = way.map(|c| if length > 0.0 { c / seconds } else { 0.0 });
            for (layer, about) in emitters(effects, effect) {
                let numbers = &about.numbers;
                let wanted = numbers.per_second * seconds + numbers.per_meter * length;
                let running = &mut self.running[i];
                running.owed.resize(effects[effect].layers.len(), 0.0);
                let owed = &mut running.owed[layer];
                *owed += wanted * place.strength * share;
                let count = *owed as usize;
                *owed -= count as f32;
                self.order(effects, (effect, layer), (last, place), count);
            }
        }
    }

    fn order(
        &mut self,
        effects: &[Effect],
        (effect, layer): (usize, usize),
        (from, to): (Place, Place),
        count: usize,
    ) {
        if count == 0 || self.orders.len() == MOST_ORDERS {
            return;
        }
        let life = longest_life(&effects[effect].layers, layer);
        let until = self.now + life * LATE.0 + LATE.1;
        let (slot, count) = self.pool.take(count, until);
        let before: usize = effects[..effect].iter().map(|e| e.layers.len()).sum();
        self.seed = self.seed.wrapping_add(0x9E37_79B9);
        self.orders.push(Order {
            layer: (before + layer) as u32,
            from,
            to,
            slot,
            count,
            seed: self.seed,
        });
    }

    /// A number from 0 to 1.
    fn chance(&mut self) -> f32 {
        self.seed = self
            .seed
            .wrapping_mul(0x0019_660D)
            .wrapping_add(0x3C6E_F35F);
        (self.seed >> 8) as f32 / (1 << 24) as f32
    }

    /// Everything that starts in this frame, with the number of particles, and the seconds since the
    /// last frame. `eye` is where the camera is, in voxels.
    pub fn take_orders(&mut self, eye: [f64; 3], meters: f32) -> (Vec<OrderView>, u32, f32) {
        let mut first = 0;
        let near = |at: [f64; 3]| std::array::from_fn(|a| (at[a] - eye[a]) as f32);
        let views = self.orders.drain(..).map(|order| {
            let view = OrderView {
                from: near(order.from.at),
                first,
                to: near(order.to.at),
                slot: order.slot,
                from_axis: order.from.axis,
                layer: order.layer,
                to_axis: order.to.axis,
                material: u32::from(main_material(order.to.material)),
                speed: order.to.speed.map(|speed| speed / meters),
                seed: order.seed,
            };
            first += order.count;
            view
        });
        let views = views.collect();
        (views, first, std::mem::take(&mut self.step))
    }

    /// The first place in the buffer that is in use, and how many there are from there on.
    pub fn used(&self) -> (u32, u32) {
        self.pool.used()
    }
}

/// The layers of an effect that start at a source.
fn emitters(effects: &[Effect], effect: usize) -> impl Iterator<Item = (usize, &Layer)> {
    let layers = effects[effect].layers.iter().enumerate();
    layers.filter(|(_, layer)| !layer.is_air())
}

/// How long a particle lives at most, with all that it becomes, in seconds.
fn longest_life(layers: &[Layer], layer: usize) -> f64 {
    let next = std::iter::successors(Some(layer), |i| layers[*i].then);
    next.map(|i| f64::from(layers[i].numbers.life.max(layers[i].numbers.life_to)))
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn effects() -> Vec<Effect> {
        let text = "[a]\nfrom = ball\nper_second = 90\nper_meter = 10\nlife = 2\nthen = b\n\
                    [b]\nfrom = ball\nat_once = 7\nlife = 1 3";
        vec![Effect::parse("test", text).unwrap()]
    }

    /// Moves a source along x at 3 m/s, for two seconds. Returns every order.
    fn run(rate: f32) -> Vec<Order> {
        let effects = effects();
        let mut sources = Sources::default();
        let mut place = Place::default();
        let id = sources.start(&effects, 0, &place, 1.0);
        let mut orders = std::mem::take(&mut sources.orders);
        for _ in 0..(2.0 * rate) as usize {
            place.at[0] += f64::from(3.0 / rate / 0.075);
            sources.move_to(id, &place);
            sources.advance(&effects, 1.0 / rate, 1.0, 0.075);
            orders.append(&mut sources.orders);
        }
        orders
    }

    #[test]
    fn as_many_start_at_every_frame_rate_and_without_gaps() {
        for rate in [24.0, 60.0, 240.0] {
            let orders = run(rate);
            let of = |layer: u32| orders.iter().filter(move |order| order.layer == layer);
            let count: u32 = of(0).map(|order| order.count).sum();
            // 90 per second, and 10 for each of 6 meters.
            assert!((238..=240).contains(&count), "{count} at {rate} FPS");
            assert_eq!(of(1).map(|order| order.count).sum::<u32>(), 7);
            for order in of(0) {
                assert!((order.to.speed[0] - 3.0).abs() < 0.01);
                assert!(order.to.at[0] > order.from.at[0]);
            }
        }
    }

    #[test]
    fn particles_have_a_place_until_the_last_of_them_is_gone() {
        let effects = effects();
        let mut sources = Sources::default();
        let id = sources.start(&effects, 0, &Place::default(), 1.0);
        sources.advance(&effects, 1.0, 1.0, 0.075);
        sources.stop(id);
        assert_eq!(sources.used().1, 97);
        // Two seconds as the first layer, and up to three as the second.
        sources.advance(&effects, 4.9, 1.0, 0.075);
        assert_eq!(sources.used().1, 90);
        sources.advance(&effects, 0.8, 1.0, 0.075);
        assert_eq!(sources.used().1, 0);
    }

    #[test]
    fn a_source_that_is_put_elsewhere_leaves_nothing_on_the_way() {
        let effects = effects();
        let mut sources = Sources::default();
        let id = sources.start(&effects, 0, &Place::default(), 1.0);
        sources.orders.clear();
        let far = Place {
            at: [9000.0, 0.0, 0.0],
            ..Place::default()
        };
        sources.move_to(id, &far);
        sources.advance(&effects, 0.1, 1.0, 0.075);
        let [order] = sources.orders[..] else {
            panic!("one order")
        };
        assert_eq!(
            (order.count, order.from.at, order.to.speed),
            (9, far.at, [0.0; 3])
        );
    }
}
