//! Grows a tree out of simple bodies: limbs, balls of leaves, fronds and caps. Everything is in
//! meters, with the middle of the trunk's foot at zero.
//!
//! Leaves come first and branches second: balls of leaves spread over the crown, each as far from
//! the others as possible, and then every ball gets a branch from wherever it is shortest and still
//! leads upwards. Branches that share a way become thicker, like in real trees.

use crate::kind::{Form, Kind};
use crate::random::Random;
use brick_core::{Vec3, math::vec3};
use std::f32::consts::{PI, TAU};

/// A piece of wood that changes its radius from one end to the other.
#[derive(Clone, Copy, Debug)]
pub struct Limb {
    pub ends: [Vec3; 2],
    pub radii: [f32; 2],
}

/// A ball of leaves, flatter below than above.
#[derive(Clone, Copy, Debug)]
pub struct Clump {
    pub middle: Vec3,
    pub radius: f32,
    /// Its height above the middle.
    pub up: f32,
    /// How much lighter than others it is.
    pub tone: f32,
}

/// A flat branch full of needles, or the leaf of a palm.
#[derive(Clone, Copy, Debug)]
pub struct Frond {
    pub foot: Vec3,
    pub direction: [f32; 2],
    pub length: f32,
    /// Half of its width.
    pub half: f32,
    pub thick: f32,
    /// How much it rises at first, and how much it hangs at its end, as a share of the length.
    pub lift: f32,
    pub droop: f32,
    pub feathered: bool,
}

/// Leaves that hang down in a line.
#[derive(Clone, Copy, Debug)]
pub struct Strand {
    pub top: Vec3,
    pub length: f32,
}

/// The hat of a mushroom, with places of its spots as directions from its middle.
#[derive(Clone, Debug)]
pub struct Cap {
    /// In the middle of the rim.
    pub middle: Vec3,
    pub radius: f32,
    pub up: f32,
    pub spots: Vec<(Vec3, f32)>,
}

#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// The line that the trunk follows, from the foot up. It stays visible at every distance.
    pub spine: Vec<Vec3>,
    pub limbs: Vec<Limb>,
    pub clumps: Vec<Clump>,
    pub fronds: Vec<Frond>,
    pub strands: Vec<Strand>,
    pub caps: Vec<Cap>,
}

/// Trunks go this far into the ground, so that slopes do not show their undersides.
pub const DEPTH: f32 = 0.45;
/// Between points of trunks and branches.
const STEP: f32 = 0.16;

fn mix([a, b]: [f32; 2], t: f32) -> f32 {
    a + (b - a) * t
}

/// Grows a tree. `size` goes from 0 for the smallest of its kind to 1 for the largest.
pub fn grow(kind: &Kind, size: f32, seed: u32) -> Plan {
    let mut grower = Grower {
        kind,
        size,
        height: mix(kind.height, size),
        random: Random::new(seed),
        plan: Plan::default(),
    };
    match kind.form {
        Form::Round | Form::Oval | Form::Umbrella => grower.crowned(),
        Form::Cone => grower.cone(),
        Form::Palm => grower.palm(),
        Form::Mushroom => grower.mushrooms(),
        Form::Cactus => grower.cactus(),
    }
    grower.plan
}

/// A point on the trunk or a branch.
struct Node {
    at: Vec3,
    /// The one before it. The foot has itself.
    parent: usize,
    /// How much hangs on it.
    load: f32,
}

struct Grower<'a> {
    kind: &'a Kind,
    size: f32,
    height: f32,
    random: Random,
    plan: Plan,
}

impl Grower<'_> {
    /// The radius of the trunk at the foot. Young trees are slender.
    fn foot(&self) -> f32 {
        self.kind.trunk * 0.5 * (self.height / self.kind.height[1]).powf(0.9)
    }

    /// The line of a crooked trunk up to a height.
    fn spine(&mut self, top: f32) -> Vec<Vec3> {
        let phases = [self.random.angle(), self.random.angle()];
        let reach = self.kind.bend * self.height * 0.12;
        let count = (top / STEP).ceil().max(1.0) as usize;
        (0..=count)
            .map(|i| {
                let y = top * i as f32 / count as f32;
                let turn = self.kind.twist * TAU * y / self.height;
                let [x, z] = phases.map(|phase| ((turn + phase).sin() - phase.sin()) * reach);
                vec3(x, y, z)
            })
            .collect()
    }

    /// Adds limbs along a line, with a radius for each point from 0 to 1 of the way.
    fn stem(&mut self, line: &[Vec3], radius: impl Fn(f32) -> f32) {
        let last = (line.len() - 1).max(1) as f32;
        for (i, ends) in line.windows(2).enumerate() {
            self.plan.limbs.push(Limb {
                ends: [ends[0], ends[1]],
                radii: [i, i + 1].map(|i| radius(i as f32 / last)),
            });
        }
    }

    /// The part of the trunk under the ground, and roots around it.
    fn roots(&mut self, foot: f32) {
        self.plan.limbs.push(Limb {
            ends: [vec3(0.0, -DEPTH, 0.0), Vec3::default()],
            radii: [foot; 2],
        });
        if self.kind.roots <= 0.0 {
            return;
        }
        let count = if foot > 0.15 { 5 } else { 3 };
        let first = self.random.angle();
        let high = foot * (0.8 + 0.7 * self.kind.roots);
        for i in 0..count {
            let angle = first + (i as f32 + self.random.between(-0.25, 0.25)) * TAU / count as f32;
            let length = foot * (1.0 + self.random.between(0.7, 1.5) * self.kind.roots);
            let (sin, cos) = angle.sin_cos();
            // Steep at the trunk and flat on the ground.
            let knee = vec3(cos * length * 0.55, high * 0.28, sin * length * 0.55);
            let points = [
                vec3(cos * foot * 0.4, high, sin * foot * 0.4),
                knee,
                vec3(cos * length, -0.12, sin * length),
            ];
            self.stem(&points, |t| foot * (0.6 - 0.38 * t));
        }
    }

    /// Trees with balls of leaves on branches.
    fn crowned(&mut self) {
        let kind = self.kind;
        let crown = mix(kind.width, self.size) * self.random.between(0.92, 1.06);
        let count = (kind.clumps * (0.35 + 0.65 * self.size)).round().max(1.0) as usize;
        // Young trees have few balls, which are larger for their size.
        let ball = crown * 0.5 * kind.clump * (1.6 - 0.6 * self.size);
        let up = ball * kind.flat;
        let low = (self.height * kind.bare + up * 0.7).min(self.height - up);
        let high = self.height - up;
        // How far the trunk goes on through the crown before it is only branches.
        let lead = match kind.form {
            Form::Oval => 0.95,
            Form::Umbrella => 0.0,
            _ => 0.45,
        };
        let fork = match kind.form {
            // They split far below their leaves.
            Form::Umbrella => self.height * kind.bare * 0.55,
            _ => (low - up * 0.5).max(self.height * kind.bare * 0.75),
        };
        let spine = self.spine(fork + (high - fork) * lead);
        let axis = |y: f32| {
            let near = spine.partition_point(|at| at.y < y).min(spine.len() - 1);
            spine[near]
        };

        let mut middles: Vec<Vec3> = Vec::with_capacity(count);
        let top = axis(high);
        middles.push(vec3(top.x, high, top.z));
        while middles.len() < count {
            // Of some places, the one that is furthest from all others.
            let mut best = (0.0, Vec3::default());
            for _ in 0..12 {
                let t = self.random.unit();
                let out = match kind.form {
                    Form::Umbrella => 1.0,
                    Form::Oval => (PI * (0.13 + 0.8 * t)).sin().powf(0.8),
                    _ if t < 0.3 => 0.72 + 0.28 * t / 0.3,
                    _ => (1.0 - ((t - 0.3) / 0.76).powi(2)).max(0.0).sqrt(),
                };
                let reach = (crown * 0.5 - ball).max(0.0) * out;
                let (sin, cos) = self.random.angle().sin_cos();
                let away = reach * self.random.between(0.12, 1.0).sqrt();
                let y = low + (high - low) * t;
                let at = vec3(cos * away, y, sin * away) + axis(y) - vec3(0.0, axis(y).y, 0.0);
                let gap = middles
                    .iter()
                    .map(|other| {
                        let d = at - *other;
                        vec3(d.x, d.y / kind.flat.min(1.0), d.z).length()
                    })
                    .fold(f32::INFINITY, f32::min);
                if gap > best.0 {
                    best = (gap, at);
                }
            }
            if best.0 == 0.0 {
                break;
            }
            middles.push(best.1);
        }

        let foot = self.foot();
        self.roots(foot);
        let to_top = self.branches(&spine, &middles, foot, fork);
        for middle in middles {
            let scale = self.random.between(0.8, 1.12);
            let clump = Clump {
                middle,
                radius: ball * scale,
                up: up * scale,
                tone: self.random.between(-0.3, 0.3),
            };
            if !kind.leaves.is_empty() {
                self.hang(&clump);
                self.plan.clumps.push(clump);
            }
        }
        // Bare trees may lose their thin branches from afar.
        self.plan.spine = if kind.leaves.is_empty() {
            spine
        } else {
            to_top
        };
    }

    /// Leaves that hang from the lower edge of a ball.
    fn hang(&mut self, clump: &Clump) {
        if self.kind.strands <= 0.0 {
            return;
        }
        let around = TAU * clump.radius;
        for _ in 0..(around / 0.16) as usize {
            let (sin, cos) = self.random.angle().sin_cos();
            let away = clump.radius * self.random.between(0.55, 1.0);
            let top = clump.middle + vec3(cos * away, 0.0, sin * away);
            let length = self.kind.strands * self.random.between(0.25, 1.0) * self.size.max(0.4);
            // Nothing touches the ground, so that one can see what is under the tree.
            let length = length.min(top.y - self.random.between(0.35, 0.8));
            if length > 0.1 {
                self.plan.strands.push(Strand { top, length });
            }
        }
    }

    /// Connects every ball of leaves with the trunk, or with a branch that is already there. Returns
    /// the way from the foot to the first of them, which is the one on top.
    fn branches(&mut self, spine: &[Vec3], targets: &[Vec3], foot: f32, fork: f32) -> Vec<Vec3> {
        let mut nodes: Vec<Node> = spine
            .iter()
            .enumerate()
            .map(|(i, at)| Node {
                at: *at,
                parent: i.saturating_sub(1),
                load: 0.0,
            })
            .collect();
        let trunk = nodes.len();
        // Where branches of umbrellas leave each other. Further up, they would only make a pole.
        let split = match self.kind.form {
            Form::Umbrella => fork + (self.height - fork) * 0.25,
            _ => f32::INFINITY,
        };
        let mut order: Vec<Vec3> = targets.to_vec();
        let from_trunk = |at: &Vec3| {
            let near = spine.iter().map(|s| (*s - *at).length());
            near.fold(f32::INFINITY, f32::min)
        };
        let mut top = 0;
        order.sort_by(|a, b| from_trunk(a).total_cmp(&from_trunk(b)));
        for target in order {
            let cost = |node: &Node| {
                let way = target - node.at;
                let flat = way.x.hypot(way.z);
                // Branches lead upwards, or at least do not start above their end.
                way.length() + (flat * 0.45 - way.y).max(0.0) * 1.6
            };
            let start = nodes
                .iter()
                .enumerate()
                .filter(|(i, node)| node.at.y <= split && (*i >= trunk || node.at.y >= fork))
                .min_by(|a, b| cost(a.1).total_cmp(&cost(b.1)))
                .map_or(trunk - 1, |(i, _)| i);
            let from = nodes[start].at;
            let way = target - from;
            let count = (way.length() / STEP).ceil().max(1.0) as usize;
            // They leave the trunk sideways and then turn up.
            let sag = way.x.hypot(way.z) * 0.22;
            let sway = vec3(
                self.random.between(-1.0, 1.0),
                0.0,
                self.random.between(-1.0, 1.0),
            ) * (way.length() * 0.18 * self.kind.bend.max(0.15));
            let mut parent = start;
            for i in 1..=count {
                let t = i as f32 / count as f32;
                let arc = (t * PI).sin();
                nodes.push(Node {
                    at: from + way * t + sway * (t * TAU).sin() - vec3(0.0, sag * arc, 0.0),
                    parent,
                    load: 0.0,
                });
                parent = nodes.len() - 1;
            }
            nodes[parent].load += 1.0;
            if target == targets[0] {
                top = parent;
            }
            if self.kind.leaves.is_empty() {
                self.twigs(&mut nodes, parent, count);
            }
        }
        // Children always come after their parents.
        for i in (1..nodes.len()).rev() {
            let load = nodes[i].load;
            let parent = nodes[i].parent;
            nodes[parent].load += load;
        }
        let all = nodes[0].load.max(1.0);
        let radius = |node: &Node| {
            // Trunks get thinner on their way up, too.
            let rise = (node.at.y / self.height).clamp(0.0, 1.0);
            foot * (node.load / all).sqrt() * (1.0 - 0.45 * rise)
        };
        for (i, node) in nodes.iter().enumerate().skip(1) {
            let parent = &nodes[node.parent];
            let thin = radius(node);
            // A thin branch does not start as thick as the trunk.
            let thick = if i < trunk {
                radius(parent)
            } else {
                radius(parent).min(thin * 1.35)
            };
            self.plan.limbs.push(Limb {
                ends: [parent.at, node.at],
                radii: [thick, thin],
            });
        }
        let mut way = vec![nodes[top].at];
        while top != 0 {
            top = nodes[top].parent;
            way.push(nodes[top].at);
        }
        way.reverse();
        way
    }

    /// Bare trees show their thin branches, so they get some more of them.
    fn twigs(&mut self, nodes: &mut Vec<Node>, end: usize, count: usize) {
        for _ in 0..3 {
            let back = self.random.between(0.0, count as f32 * 0.7) as usize;
            let start = end - back;
            let from = nodes[start].at;
            let length = self.random.between(0.25, 0.75) * (0.5 + 0.5 * self.size);
            let (sin, cos) = self.random.angle().sin_cos();
            let way = vec3(cos, self.random.between(0.2, 1.1), sin).normalized() * length;
            let mut parent = start;
            for i in 1..=3 {
                nodes.push(Node {
                    at: from + way * (i as f32 / 3.0),
                    parent,
                    load: if i == 3 { 0.35 } else { 0.0 },
                });
                parent = nodes.len() - 1;
            }
        }
    }

    /// Conifers: rings of branches around a straight trunk.
    fn cone(&mut self) {
        let kind = self.kind;
        let spread = mix(kind.width, self.size) * 0.5;
        let foot = self.foot();
        let spine = self.spine(self.height - 0.15);
        self.roots(foot);
        self.stem(&spine, |t| foot * (1.0 - 0.85 * t));
        let low = self.height * kind.bare;
        let mut turn = self.random.angle();
        let mut y = low;
        while y < self.height - 0.3 {
            let t = (y - low) / (self.height - low);
            // The lowest branches are shorter again, as they get no light.
            let shade = 0.7 + 0.3 * (t * 7.0).min(1.0);
            let reach = spread * (1.0 - t).powf(0.85) * shade + 0.1;
            let gap = 0.24 + 0.16 * (1.0 - t) * kind.flat;
            let at = spine.partition_point(|at| at.y < y).min(spine.len() - 1);
            let middle = vec3(spine[at].x, y, spine[at].z);
            let count = (3.0 + reach * 2.6).round();
            for i in 0..count as usize {
                let angle = turn + (i as f32 + self.random.between(-0.3, 0.3)) * TAU / count;
                let (sin, cos) = angle.sin_cos();
                let length = reach * self.random.between(0.72, 1.12);
                self.plan.fronds.push(Frond {
                    foot: middle + vec3(0.0, self.random.between(-0.35, 0.35) * gap, 0.0),
                    direction: [cos, sin],
                    length,
                    half: (length * 0.34).max(0.13),
                    thick: 0.085,
                    lift: 0.12,
                    droop: kind.strands.min(1.0) * self.random.between(0.7, 1.2),
                    feathered: false,
                });
            }
            // One cannot look through the middle.
            self.plan.clumps.push(Clump {
                middle,
                radius: reach * 0.42,
                up: gap * 0.9,
                tone: -0.3,
            });
            turn += 2.4;
            y += gap;
        }
        let tip = spine[spine.len() - 1];
        self.plan.clumps.push(Clump {
            middle: tip - vec3(0.0, 0.15, 0.0),
            radius: 0.11,
            up: 0.3,
            tone: 0.3,
        });
        self.plan.spine = spine;
    }

    fn palm(&mut self) {
        let foot = self.foot();
        let spread = mix(self.kind.width, self.size) * 0.5;
        let spine = self.spine(self.height - spread * 0.35);
        self.roots(foot);
        self.stem(&spine, |t| foot * (1.0 - 0.45 * t.min(0.6) / 0.6));
        let top = spine[spine.len() - 1];
        let count = 7 + (self.size * 3.0) as usize;
        let first = self.random.angle();
        for i in 0..count {
            let angle = first + (i as f32 + self.random.between(-0.2, 0.2)) * TAU / count as f32;
            let (sin, cos) = angle.sin_cos();
            // Old leaves hang, young ones stand.
            let young = (i % 3) as f32 * 0.5;
            self.plan.fronds.push(Frond {
                foot: top,
                direction: [cos, sin],
                length: spread * self.random.between(0.8, 1.0),
                half: spread * 0.23,
                thick: 0.06,
                lift: 0.45 + 0.45 * young,
                droop: 1.0 + 0.15 * young,
                feathered: true,
            });
        }
        self.plan.clumps.push(Clump {
            middle: top,
            radius: foot * 1.5,
            up: foot * 1.4,
            tone: 0.0,
        });
        self.plan.spine = spine;
    }

    /// One large mushroom, sometimes with small ones at its foot.
    fn mushrooms(&mut self) {
        let radius = mix(self.kind.width, self.size) * 0.5 * self.random.between(0.85, 1.1);
        self.mushroom(Vec3::default(), self.height, radius, self.foot());
        let children = [0, 0, 1, 2][(self.random.unit() * 3.99) as usize];
        for _ in 0..children {
            let share = self.random.between(0.16, 0.3);
            let (sin, cos) = self.random.angle().sin_cos();
            let away = self.foot() * 1.6 + radius * self.random.between(0.25, 0.5);
            let at = vec3(cos * away, 0.0, sin * away);
            self.mushroom(
                at,
                self.height * share,
                radius * share * 1.3,
                self.foot() * 0.4,
            );
        }
    }

    fn mushroom(&mut self, at: Vec3, height: f32, radius: f32, foot: f32) {
        let up = radius * self.kind.flat * self.random.between(0.8, 1.2);
        let rim = height - up;
        let line: Vec<Vec3> = self.spine(rim + up * 0.4).iter().map(|p| *p + at).collect();
        self.plan.limbs.push(Limb {
            ends: [at - vec3(0.0, DEPTH, 0.0), at],
            radii: [foot * 1.25; 2],
        });
        // Thick at the foot, slender in the middle and wider again under the hat.
        self.stem(&line, |t| {
            foot * (0.8 + 0.45 * (1.0 - t).powi(5) + 0.25 * t.powi(4))
        });
        let top = line[line.len() - 1];
        let count = (4.0 + radius * 5.0) as usize;
        let mut spots: Vec<(Vec3, f32)> = Vec::new();
        for i in 0..count {
            // Evenly spread over the dome, with one close to the top.
            let y = 1.0 - (i as f32 + 0.3) / count as f32 * 0.92;
            let angle = i as f32 * 2.4 + self.random.between(-0.4, 0.4);
            let flat = (1.0 - y * y).sqrt();
            let size = self.random.between(0.13, 0.3) * (0.6 + 0.4 * y);
            spots.push((vec3(angle.cos() * flat, y, angle.sin() * flat), size));
        }
        self.plan.caps.push(Cap {
            middle: vec3(top.x, rim, top.z),
            radius,
            up,
            spots,
        });
        if self.plan.spine.is_empty() {
            self.plan.spine = line;
        }
    }

    /// A column with arms that reach out to the side and then grow upwards.
    fn cactus(&mut self) {
        let foot = self.foot();
        let spine = self.spine(self.height - foot);
        self.plan.limbs.push(Limb {
            ends: [vec3(0.0, -DEPTH, 0.0), Vec3::default()],
            radii: [foot * 0.9; 2],
        });
        self.stem(&spine, |t| foot * (0.9 + 0.2 * (t * PI).sin()));
        let arms = (self.kind.clumps * (0.2 + 0.8 * self.size)).round() as usize;
        let first = self.random.angle();
        for i in 0..arms {
            let (sin, cos) = (first + i as f32 * 2.4).sin_cos();
            let start = self.height * self.random.between(0.3, 0.55);
            let near = spine
                .partition_point(|at| at.y < start)
                .min(spine.len() - 1);
            let from = spine[near];
            let out = mix(self.kind.width, self.size) * 0.5 * self.random.between(0.75, 1.0);
            let out = out - foot * 0.7;
            let rise = self.height * self.random.between(0.18, 0.36);
            let knee = 0.6 * foot;
            let points = [
                from,
                from + vec3(cos * (out - knee), 0.02, sin * (out - knee)),
                from + vec3(cos * out, knee, sin * out),
                from + vec3(cos * out, rise.max(knee * 2.0), sin * out),
            ];
            self.stem(&points, |_| foot * 0.68);
        }
        self.plan.spine = spine;
    }
}
