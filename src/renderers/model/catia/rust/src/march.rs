//! Follows the line along which two surfaces meet.

use crate::support::{along, cross, distance, dot, norm, scaled, sub, unit, Support, V3};

/// Sine of the angle between two surfaces below which they touch rather than
/// cross: the line between them is then not defined well enough to follow.
const TOUCHING: f64 = 5e-3;
/// Largest turn of one step, as its cosine (40 degrees).
const TURN: f64 = 0.766;
/// Most steps along one edge.
const MAX_STEPS: usize = 600;

/// A point on both surfaces and the direction of their common line there.
#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub at: V3,
    pub way: V3,
}

/// The two surfaces of an edge, and how exactly to follow it.
pub struct Pair<'a, 's> {
    pub supports: [&'a Support<'s>; 2],
    /// How far a point may lie from the surfaces.
    pub exact: f64,
    /// How far the curve between two nodes may lie from them.
    pub fit: f64,
    /// Distance from the start at which following it makes no sense any more.
    pub reach: f64,
}

/// Point and direction halfway along the cubic between two nodes.
fn middle(a: &Node, b: &Node) -> (V3, V3) {
    let pull = handle(a, b);
    let at = scaled(along(along(a.at, b.at, 1.0), sub(a.way, b.way), 0.75 * pull), 0.5);
    (at, along(sub(b.at, a.at), along(a.way, b.way, 1.0), -0.5 * pull))
}

/// Distance of the inner control points from the ends of the cubic between
/// two nodes. On a circle the cubic then stays within a millionth of it.
pub fn handle(a: &Node, b: &Node) -> f64 {
    let half = ((1.0 + dot(a.way, b.way).clamp(-1.0, 1.0)) / 2.0).sqrt();
    distance(a.at, b.at) * 2.0 / (3.0 * (1.0 + half))
}

impl Pair<'_, '_> {
    /// The point of the common line near `point`.
    pub fn settle(&self, point: V3) -> Option<Node> {
        let [first, second] = self.supports;
        let mut at = point;
        let mut last = f64::INFINITY;
        for _ in 0..12 {
            let (a, b) = (first.touch(at)?, second.touch(at)?);
            let line = cross(a.normal, b.normal);
            let sine = norm(line);
            if sine < TOUCHING {
                return None;
            }
            let worst = a.gap.abs().max(b.gap.abs());
            if worst <= self.exact * 1e-3 || (worst <= self.exact && worst >= last * 0.5) {
                return (a.off.max(b.off) <= self.exact).then(|| Node { at, way: scaled(line, 1.0 / sine) });
            }
            last = worst;
            // The shortest move that closes both gaps.
            let cosine = dot(a.normal, b.normal);
            let square = sine * sine;
            at = along(at, a.normal, (b.gap * cosine - a.gap) / square);
            at = along(at, b.normal, (a.gap * cosine - b.gap) / square);
        }
        None
    }

    /// Follows the line from `start` to `end`, setting out with
    /// (`side` = 1) or against (-1) the direction of `start`. `None` when it
    /// does not lead there. `way` is the direction of the line at `end`, or
    /// `None` if the surfaces touch there.
    pub fn follow(&self, start: &Node, end: V3, way: Option<V3>, side: f64) -> Option<Vec<Node>> {
        let turned = |node: &Node| Node { way: scaled(node.way, side), ..*node };
        let closed = distance(start.at, end) <= self.exact;
        let mut nodes = vec![turned(start)];
        let mut step = if closed { self.reach / 50.0 } else { distance(start.at, end) / 2.0 };
        let mut travelled = 0.0;
        let least = self.exact;
        for _ in 0..MAX_STEPS {
            let from = *nodes.last()?;
            if way.is_none() {
                if let Some(last) = self.land(&from, end) {
                    nodes.push(last);
                    return Some(nodes);
                }
                step = step.min(distance(from.at, end) * 0.6);
            }
            if step < least {
                return None;
            }
            let Some(next) = self.settle(along(from.at, from.way, step)).map(|n| turned(&n)) else {
                step *= 0.4;
                continue;
            };
            let Some(miss) = self.miss(&from, &next) else {
                step *= 0.4;
                continue;
            };
            let length = distance(from.at, next.at);
            // The end lies on this step if it is between the two nodes.
            let goal = way.map(|way| Node { at: end, way: scaled(way, side) });
            let to_goal = sub(end, from.at);
            let on_step = dot(to_goal, from.way) > 0.0
                && dot(sub(end, next.at), next.way) <= self.exact
                && norm(to_goal) <= length * 1.1 + self.exact
                && (!closed || travelled > 0.0);
            if let Some(goal) = goal.filter(|goal| on_step && self.miss(&from, goal).is_some()) {
                nodes.push(goal);
                return Some(nodes);
            }
            travelled += length;
            if distance(next.at, start.at) > self.reach || travelled > 8.0 * self.reach {
                return None;
            }
            // Once around, and the end was not on the way.
            let home = sub(start.at, from.at);
            if nodes.len() > 1
                && dot(home, from.way) > 0.0
                && dot(sub(start.at, next.at), next.way) <= 0.0
                && norm(home) <= length * 1.1
            {
                return None;
            }
            nodes.push(next);
            if miss < self.fit / 16.0 {
                step = length * 1.8;
            } else if miss < self.fit / 3.0 {
                step = length;
            } else {
                step = length * 0.8;
            }
        }
        None
    }

    /// The last step to a point where the surfaces touch. The line has no
    /// direction of its own there, so it goes on bending as before.
    fn land(&self, from: &Node, end: V3) -> Option<Node> {
        let chord = unit(sub(end, from.at))?;
        let cosine = dot(chord, from.way);
        if cosine < 0.94 {
            return None;
        }
        let last = Node { at: end, way: along(scaled(from.way, -1.0), chord, 2.0 * cosine) };
        let pull = handle(from, &last);
        let (a, b) = (along(from.at, from.way, pull), along(end, last.way, -pull));
        // The end itself may lie a little beside the surfaces.
        let beside = self.supports.iter().filter_map(|side| side.off(end)).fold(0.0, f64::max);
        let on = [0.25, 0.5, 0.75].iter().all(|t: &f64| {
            let s = 1.0 - t;
            let point = along(scaled(from.at, s * s * s), a, 3.0 * s * s * t);
            let point = along(along(point, b, 3.0 * s * t * t), end, t * t * t);
            self.supports.iter().all(|side| side.off(point).is_some_and(|off| off <= self.fit + beside))
        });
        on.then_some(last)
    }

    /// How far the cubic between two nodes strays from the common line, or
    /// `None` if it is too far to be accepted.
    fn miss(&self, a: &Node, b: &Node) -> Option<f64> {
        if dot(a.way, b.way) < TURN {
            return None;
        }
        let (at, way) = middle(a, b);
        let real = self.settle(at)?;
        let miss = distance(real.at, at);
        // A jump to another branch shows in the direction.
        let agree = dot(unit(way)?, real.way).abs() > 0.995;
        (miss <= self.fit && agree).then_some(miss)
    }
}
