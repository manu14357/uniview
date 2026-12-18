//! Curves where two surfaces meet. A file has points of them, which may be
//! far apart; more are found on the surfaces.

use uniview_brep::math::{add, angle, cross, distance, dot, length, scale, sub, unit, Point};
use uniview_brep::Surface;

use crate::near::Near;

/// A curve that bends by more than this share of the way between two points
/// needs another point there.
const MOST_BEND: f64 = 0.05;
const MOST_SPLITS: u8 = 5;

/// Whether the curve may bend too much between a point and the next. `error`
/// is how far it is at most from the straight line.
pub fn is_coarse(points: &[Point], from: usize, error: f64) -> bool {
    const MOST_TURN: f64 = 0.7;
    let way = |i: usize| sub(points[i + 1], points[i]);
    if error <= MOST_BEND * length(way(from)) {
        return false;
    }
    let before = from.checked_sub(1).map(|i| angle(way(i), way(from)));
    let after = (from + 2 < points.len()).then(|| angle(way(from), way(from + 1)));
    // A smooth curve through many points bends as they do.
    points.len() < 4 || before.into_iter().chain(after).any(|turn| turn > MOST_TURN)
}

pub struct Crossing<'a> {
    sides: [Near<'a>; 2],
}

impl<'a> Crossing<'a> {
    pub fn new(surfaces: [&'a Surface; 2]) -> Self {
        Self { sides: surfaces.map(|surface| Near::new(surface, 1e-5)) }
    }

    pub fn refine(&mut self, points: &[Point], error: f64) -> Vec<Point> {
        let mut all = Vec::with_capacity(points.len() * 2);
        for (i, pair) in points.windows(2).enumerate() {
            all.push(pair[0]);
            if is_coarse(points, i, error) {
                self.split(pair[0], pair[1], MOST_SPLITS, &mut all);
            }
        }
        all.extend(points.last());
        all
    }

    fn split(&mut self, from: Point, to: Point, splits: u8, out: &mut Vec<Point>) {
        let way = distance(from, to);
        let middle = scale(add(from, to), 0.5);
        // Where the surfaces touch there may be nothing to find.
        let Some(found) = self.nearest(middle, sub(to, from), way).filter(|p| distance(*p, middle) < way / 2.0) else { return };
        let is_round = distance(found, middle) > MOST_BEND * way && splits > 0;
        if is_round {
            self.split(from, found, splits - 1, out);
        }
        out.push(found);
        if is_round {
            self.split(found, to, splits - 1, out);
        }
    }

    /// The point on both surfaces near `start`, at a right angle to `way`.
    fn nearest(&mut self, start: Point, way: Point, away: f64) -> Option<Point> {
        let way = unit(way)?;
        let mut at = start;
        for _ in 0..8 {
            let [(p, a), (q, b)] = [0, 1].map(|i| {
                let (spot, front) = self.sides[i].find(at, away);
                (spot.point, front)
            });
            // The line in which the two tangent planes meet, at the height of
            // the start.
            let along = cross(a, b);
            let square = dot(along, way);
            if square.abs() < 1e-3 {
                return None;
            }
            let [da, db, dw] = [dot(sub(p, at), a), dot(sub(q, at), b), dot(sub(start, at), way)];
            let step = scale(add(add(scale(cross(b, way), da), scale(cross(way, a), db)), scale(along, dw)), 1.0 / square);
            at = add(at, step);
            if length(step) < 1e-6 {
                return Some(at);
            }
        }
        None
    }
}
