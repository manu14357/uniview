//! The edges of a part as rows of points, close enough to look round.

use crate::surface::Shape;
use crate::table::Edge;
use crate::vector::{add, distance, dot, scale, sub, unit, Point};

/// How near to the real shape lines and triangles have to be.
#[derive(Clone, Copy)]
pub struct Fineness {
    /// Distance from the shape.
    pub chord: f64,
    /// Turn from one piece to the next, in radians.
    pub angle: f64,
}

impl Fineness {
    /// Angle between points on a circle.
    pub fn step(&self, radius: f64) -> f64 {
        let share = (1.0 - self.chord / radius.abs().max(self.chord)).max(0.0);
        (2.0 * share.acos()).clamp(self.angle / 8.0, self.angle)
    }
}

/// A sharper turn than 60 degrees is a corner, and not a round edge whose
/// points are far apart.
const CORNER: f64 = 0.5;
const MOST_PIECES: usize = 32;

/// An edge in space and on the surfaces of both its faces.
pub struct Line {
    pub points: Vec<Point>,
    pub places: Vec<[f64; 4]>,
}

impl Line {
    pub fn new(edge: &Edge, shapes: [Option<&Shape>; 2], fineness: Fineness) -> Option<Self> {
        // Edges are sharpest on round surfaces of a simple kind. A flat one
        // does not tell how a circle goes on between its points.
        let rank = |shape: &Shape| match shape {
            Shape::Cylinder(..) | Shape::Cone(..) | Shape::Torus(..) => 3,
            Shape::Plane(..) => 1,
            _ => 2,
        };
        let ranks = shapes.map(|shape| shape.map_or(0, rank));
        let side = usize::from(ranks[1] > ranks[0]);
        let shape = shapes[side]?;
        let at = |place: &[f64; 4]| shape.at(place[2 * side], place[2 * side + 1]);
        let given: Vec<Point> = edge.points.iter().map(at).collect();
        if given.len() < 2 {
            return None;
        }
        let last = given.len() - 1;
        let is_simple = |shape: &&Shape| matches!(shape, Shape::Plane(..) | Shape::Cylinder(..) | Shape::Cone(..));
        if last == 1 || shapes.iter().flatten().all(is_simple) && is_straight(&given, 0, last, fineness) {
            return Some(Self { points: vec![given[0], given[last]], places: vec![edge.points[0], edge.points[last]] });
        }
        let mut line = Self { points: Vec::with_capacity(given.len() * 2), places: Vec::with_capacity(given.len() * 2) };
        let slopes = slopes(&given, &edge.points);
        for i in 0..given.len() {
            line.points.push(given[i]);
            line.places.push(edge.points[i]);
            if i + 1 == given.len() {
                break;
            }
            let chord = distance(given[i], given[i + 1]);
            let between = |s: f64| {
                let r = 1.0 - s;
                let (a, b) = ((1.0 + 2.0 * s) * r * r, (3.0 - 2.0 * s) * s * s);
                let (c, d) = (s * r * r * chord, -s * s * r * chord);
                let (p, q) = (&edge.points[i], &edge.points[i + 1]);
                let (from, to) = (&slopes[i][1], &slopes[i + 1][0]);
                [0, 1, 2, 3].map(|k| a * p[k] + b * q[k] + c * from[k] + d * to[k])
            };
            let middle = scale(add(given[i], given[i + 1]), 0.5);
            let beside = distance(at(&between(0.5)), middle);
            if beside > chord * 0.5 || chord == 0.0 {
                continue;
            }
            let pieces = (beside / fineness.chord).sqrt().max(8.0 * beside / chord / fineness.angle).ceil();
            let pieces = (pieces as usize).clamp(1, MOST_PIECES);
            for k in 1..pieces {
                let place = between(k as f64 / pieces as f64);
                line.points.push(at(&place));
                line.places.push(place);
            }
        }
        line.thin_out(fineness);
        Some(line)
    }

    /// Leaves out points that do not make a difference.
    fn thin_out(&mut self, fineness: Fineness) {
        const FAR: usize = 32;
        let count = self.points.len();
        let mut kept = Vec::with_capacity(count);
        let mut at = 0;
        while at + 1 < count {
            kept.push(at);
            let mut next = at + 1;
            while next + 1 < count && next - at < FAR && is_straight(&self.points, at, next + 1, fineness) {
                next += 1;
            }
            at = next;
        }
        kept.push(count - 1);
        if kept.len() < count {
            self.points = kept.iter().map(|i| self.points[*i]).collect();
            self.places = kept.iter().map(|i| self.places[*i]).collect();
        }
    }
}

/// Whether the points in between lie on the line from one to the other.
fn is_straight(points: &[Point], from: usize, to: usize, fineness: Fineness) -> bool {
    let Some(along) = unit(sub(points[to], points[from])) else { return false };
    let turn = |a: usize| unit(sub(points[a + 1], points[a])).map_or(1.0, |step| dot(step, along));
    let limit = (fineness.angle * 0.5).cos();
    let most = (fineness.chord * 0.25).powi(2);
    turn(from) >= limit
        && turn(to - 1) >= limit
        && points[from + 1..to].iter().all(|point| {
            let out = sub(*point, points[from]);
            dot(out, out) - dot(out, along).powi(2) <= most
        })
}

/// How places change per length of the edge, before and after every point.
fn slopes(points: &[Point], places: &[[f64; 4]]) -> Vec<[[f64; 4]; 2]> {
    let pieces = points.len() - 1;
    let step = |i: usize| distance(points[i], points[i + 1]).max(1e-12);
    let straight = |i: usize| [0, 1, 2, 3].map(|k| (places[i + 1][k] - places[i][k]) / step(i));
    let is_corner = |i: usize| {
        let sides = [sub(points[i], points[i - 1]), sub(points[i + 1], points[i])].map(unit);
        matches!(sides, [Some(a), Some(b)] if dot(a, b) < CORNER)
    };
    // That of the parabola through three points.
    let round = |i: usize| {
        let (a, b, before, after) = (straight(i - 1), straight(i), step(i - 1), step(i));
        [0, 1, 2, 3].map(|k| (a[k] * after + b[k] * before) / (before + after))
    };
    let mut result = vec![[[0.0; 4]; 2]; points.len()];
    let smooth: Vec<bool> = (0..=pieces).map(|i| i > 0 && i < pieces && !is_corner(i)).collect();
    for i in (0..=pieces).filter(|i| smooth[*i]) {
        result[i] = [round(i); 2];
    }
    for i in (0..=pieces).filter(|i| !smooth[*i]) {
        let end = |piece: usize, other: usize| {
            let line = straight(piece);
            if smooth[other] { [0, 1, 2, 3].map(|k| 2.0 * line[k] - result[other][0][k]) } else { line }
        };
        let before = if i > 0 { end(i - 1, i - 1) } else { [0.0; 4] };
        let after = if i < pieces { end(i, i + 1) } else { [0.0; 4] };
        result[i] = [before, after];
    }
    result
}
