//! A smooth curve through a row of points.

use crate::math::{along, dot, length, scale, sub, unit, Point};

/// A sharper turn than this is a corner of the edge (40 degrees, in radians).
const CORNER: f64 = 0.7;

/// The points, with two control points between each pair. On a circle the
/// result follows the circle, also when the points are unevenly spaced.
pub(crate) fn cubic_through(points: &[Point]) -> Vec<Point> {
    let steps: Vec<Point> = points.windows(2).map(|p| sub(p[1], p[0])).collect();
    let closed = points.first() == points.last() && points.len() > 3;
    let mut inner: Vec<Option<Point>> = steps.windows(2).map(|s| direction(s[0], s[1])).collect();
    // A closed curve goes on past its ends.
    let ends = if closed { direction(steps[steps.len() - 1], steps[0]) } else { None };
    inner.insert(0, ends);
    inner.push(ends);
    let mut poles = Vec::with_capacity(points.len() * 3);
    poles.push(points[0]);
    for (i, &step) in steps.iter().enumerate() {
        let (before, after) = (inner[i], inner[i + 1]);
        let chord = unit(step).unwrap_or([0.0; 3]);
        // At an end and at a corner, as if the step were an arc.
        let first = before.or(after.map(|d| mirrored(d, chord))).unwrap_or(chord);
        let last = after.or(before.map(|d| mirrored(d, chord))).unwrap_or(chord);
        let turn = dot(first, last).clamp(-1.0, 1.0).acos();
        // The length at which the curve keeps to the arc of this turn.
        let share = if turn > 1e-6 { (turn / 4.0).tan() * 2.0 / 3.0 / (turn / 2.0).sin() } else { 1.0 / 3.0 };
        let reach = length(step) * share;
        poles.push(along(points[i], first, reach));
        poles.push(along(points[i + 1], last, -reach));
        poles.push(points[i + 1]);
    }
    poles
}

/// The direction of the circle through three points at the middle one, given
/// the two steps between them. `None` at a corner.
fn direction(a: Point, b: Point) -> Option<Point> {
    let (la, lb) = (dot(a, a), dot(b, b));
    if la == 0.0 || lb == 0.0 || dot(a, b) < (la * lb).sqrt() * CORNER.cos() {
        return None;
    }
    unit([0, 1, 2].map(|k| a[k] / la + b[k] / lb))
}

/// The other end's direction of an arc that has this direction at one end.
fn mirrored(direction: Point, chord: Point) -> Point {
    sub(scale(chord, 2.0 * dot(direction, chord)), direction)
}
