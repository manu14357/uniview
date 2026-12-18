//! The points of each edge, made once and used by every face that has it.

use std::ops::Range;

use crate::curve::{Curve, Limits};
use crate::math::{distance, Point};
use crate::shape::{Edge, Shape, NONE};

/// A point of an edge and how far along it lies, from 0 to 1. The share
/// follows the parameter of the curve.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Sample {
    pub point: Point,
    pub share: f64,
}

#[derive(Default)]
pub(crate) struct Samples {
    points: Vec<Sample>,
    /// Where each edge's points are; empty if not made yet.
    of: Vec<Range<u32>>,
    /// How often an edge was asked to come closer to its curve.
    level: Vec<u8>,
    buffer: Vec<(Point, f64)>,
}

impl Samples {
    pub fn new(edges: usize) -> Self {
        Self { of: vec![0..0; edges], level: vec![0; edges], ..Self::default() }
    }

    pub fn get(&mut self, shape: &Shape, edge: u32, limits: Limits) -> &[Sample] {
        let at = edge as usize;
        if self.of[at].is_empty() {
            let finer = f64::from(1u32 << self.level[at]);
            let limits = Limits { chord: limits.chord / (finer * finer), angle: limits.angle / finer };
            let start = self.points.len() as u32;
            self.make(shape, &shape.edges[at], limits);
            self.of[at] = start..self.points.len() as u32;
        }
        self.ready(edge)
    }

    /// The points of an edge for which [`Self::get`] was called.
    pub fn ready(&self, edge: u32) -> &[Sample] {
        let range = &self.of[edge as usize];
        &self.points[range.start as usize..range.end as usize]
    }

    /// Makes the points of an edge anew, twice as close together.
    /// False if that would change nothing.
    pub fn refine(&mut self, shape: &Shape, edge: u32) -> bool {
        let Some(curve) = shape.edges.get(edge as usize).map(|e| e.curve) else { return false };
        let round = shape.curves.get(curve as usize).is_some_and(|c| !matches!(c, Curve::Line { .. } | Curve::Polyline(_)));
        let level = &mut self.level[edge as usize];
        if !round || *level >= 4 {
            return false;
        }
        *level += 1;
        self.of[edge as usize] = 0..0;
        true
    }

    fn make(&mut self, shape: &Shape, edge: &Edge, limits: Limits) {
        let ends = edge.ends.map(|v| shape.vertices.get(v as usize).copied().unwrap_or_default());
        let [start, end] = ends;
        let straight = [Sample { point: start, share: 0.0 }, Sample { point: end, share: 1.0 }];
        let curve = match shape.curves.get(edge.curve as usize) {
            Some(curve) if edge.curve != NONE && !matches!(curve, Curve::Line { .. }) => curve,
            _ => return self.points.extend(straight),
        };
        let buffer = &mut self.buffer;
        buffer.clear();
        let (from, to) = match edge.range {
            Some([from, to]) => {
                curve.sample(from, to, limits, buffer);
                (from, to)
            }
            None => between(curve, edge, ends, limits, buffer),
        };
        if buffer.len() < 2 || from == to || buffer.iter().any(|p| !p.0.iter().all(|c| c.is_finite())) {
            return self.points.extend(straight);
        }
        // Edges meet at their vertices, also where a curve misses one a little.
        let last = buffer.len() - 1;
        (buffer[0].0, buffer[last].0) = (start, end);
        self.points.extend(buffer.iter().map(|(point, t)| Sample { point: *point, share: ((t - from) / (to - from)).clamp(0.0, 1.0) }));
        let count = self.points.len();
        self.points[count - 1].share = 1.0;
    }
}

/// Finds the vertices on the curve and samples what is between them.
fn between(curve: &Curve, edge: &Edge, [start, end]: [Point; 2], limits: Limits, out: &mut Vec<(Point, f64)>) -> (f64, f64) {
    let range = curve.range();
    // Most curves are no longer than their edge.
    if let (Some([from, to]), false) = (range, matches!(curve, Curve::Ellipse { .. })) {
        let (a, b) = (curve.point(from), curve.point(to));
        let near = (1e-3 * distance(a, b)).clamp(1e-9, limits.chord * 0.1);
        let closed = edge.ends[0] == edge.ends[1] || distance(start, end) <= near;
        for (p, q, from, to) in [(a, b, from, to), (b, a, to, from)] {
            // On a closed curve both ways fit: the direction decides.
            let wanted = !closed || (from > to) == edge.reversed;
            if wanted && distance(p, start) <= near && distance(q, end) <= near {
                curve.sample(from, to, limits, out);
                return (from, to);
            }
        }
    }
    let period = match (curve, range) {
        (Curve::Ellipse { .. }, _) => std::f64::consts::TAU,
        (_, Some([from, to])) if curve.is_closed() => to - from,
        _ => 0.0,
    };
    let from = curve.parameter(start);
    let mut to = curve.parameter(end);
    if period > 0.0 {
        let way = if edge.reversed { -1.0 } else { 1.0 };
        let mut length = ((to - from) * way).rem_euclid(period);
        // A short piece and a full round look alike but for their vertices.
        let same = edge.ends[0] == edge.ends[1] || distance(start, end) <= 1e-9;
        let tiny = period * 1e-6;
        if same && (length < tiny || length > period - tiny) || edge.ends[0] == edge.ends[1] {
            length = period;
        } else if length > period - tiny && distance(start, end) < limits.chord {
            length = 0.0;
        }
        to = from + length * way;
    }
    if let (Some([low, high]), true) = (range, period > 0.0 && !matches!(curve, Curve::Ellipse { .. })) {
        // Past the point where the curve closes it starts again.
        let seam = if to > from { high } else { low };
        if (to - seam) * (to - from).signum() > period * 1e-9 {
            curve.sample(from, seam, limits, out);
            let shift = if to > from { period } else { -period };
            let joint = out.len();
            curve.sample(seam - shift, to - shift, limits, out);
            out[joint..].iter_mut().for_each(|p| p.1 += shift);
            out.remove(joint);
            return (from, to);
        }
    }
    curve.sample(from, to, limits, out);
    (from, to)
}
