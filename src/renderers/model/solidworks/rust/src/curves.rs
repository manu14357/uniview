//! Arcs and ellipses as points, and how far curves turn between their points.
//! With that turn the viewer draws the curve round at every zoom.

use std::f64::consts::TAU;

use crate::commands::{Arc, Ellipse, Point};

/// A place on the sheet.
pub type P = [f64; 2];

/// Parts of a curve turn by this at most, in radians.
const STEP: f64 = 0.35;

/// How a line bends between its points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Curve {
    Straight,
    /// By the same angle between all points, to the left if above zero.
    Even(f64),
    /// As its points do.
    Smooth,
}

/// Points on an arc, which goes counter-clockwise around its normal. It goes
/// all around when it ends where it starts.
pub fn arc(arc: &Arc) -> (Vec<Point>, Curve) {
    let (points, angle) = arc_by(arc, STEP);
    // Seen from the side an arc is no arc.
    let curve = match arc.normal[2].abs() > 0.999 {
        true => Curve::Even(arc.normal[2].signum() * angle / (points.len() - 1) as f64),
        false => Curve::Smooth,
    };
    (points, curve)
}

/// The points, parts between which turn by `step` at most, and the whole turn.
pub fn arc_by(arc: &Arc, step: f64) -> (Vec<Point>, f64) {
    let from = sub(arc.start, arc.centre);
    let across = cross(arc.normal, from);
    let to = sub(arc.end, arc.centre);
    let angle = forward(dot(to, across).atan2(dot(to, from)), arc.start, arc.end);
    (around(arc.centre, from, across, 0.0, angle, step), angle)
}

/// Points on a part of an ellipse.
pub fn ellipse(ellipse: &Ellipse) -> Vec<Point> {
    ellipse_by(ellipse, STEP)
}

pub fn ellipse_by(ellipse: &Ellipse, step: f64) -> Vec<Point> {
    let [x, y] = [0, 1].map(|i| {
        let axis = ellipse.axes[i];
        let size = ellipse.radii[i] / dot(axis, axis).sqrt().max(1e-300);
        axis.map(|v| v * size)
    });
    let angle = |p: Point| {
        let from = sub(p, ellipse.centre);
        (dot(from, y) * dot(x, x)).atan2(dot(from, x) * dot(y, y))
    };
    let start = angle(ellipse.start);
    let turn = forward(angle(ellipse.end) - start, ellipse.start, ellipse.end);
    around(ellipse.centre, x, y, start, turn, step)
}

/// Points around `centre` from an angle on; `x` and `y` lead to the points at
/// 0 and 90 degrees.
fn around(centre: Point, x: Point, y: Point, from: f64, turn: f64, step: f64) -> Vec<Point> {
    let steps = (turn / step).ceil().max(1.0) as usize;
    let at = |step: usize| {
        let (sin, cos) = (from + turn * step as f64 / steps as f64).sin_cos();
        [0, 1, 2].map(|i| centre[i] + x[i] * cos + y[i] * sin)
    };
    (0..=steps).map(at).collect()
}

/// The angle from the start of an arc to its end as one above zero.
fn forward(angle: f64, start: Point, end: Point) -> f64 {
    let is_closed = sub(start, end).iter().all(|v| v.abs() < 1e-9);
    let angle = angle.rem_euclid(TAU);
    if is_closed || !(angle > 0.0) { TAU } else { angle }
}

/// How far a curve turns over the part after point `i`, as its neighbours
/// show. Corners turn more than the parts of a curve, and do not count.
pub fn turn_over(points: &[P], i: usize) -> f64 {
    const CORNER: f64 = 1.2;
    let parts = points.len() - 1;
    let is_closed = parts > 2 && points[0] == points[parts];
    let part = |i: usize| [points[i + 1][0] - points[i][0], points[i + 1][1] - points[i][1]];
    let here = part(i);
    // The turn at a point for a length of 1.
    let bend = |a: P, b: P| {
        let turn = (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]);
        (turn.abs() < CORNER).then(|| 2.0 * turn / (a[0].hypot(a[1]) + b[0].hypot(b[1])))
    };
    let before = i.checked_sub(1).or(is_closed.then_some(parts - 1)).and_then(|i| bend(part(i), here));
    let after = Some(i + 1).filter(|i| *i < parts).or(is_closed.then_some(0)).and_then(|i| bend(here, part(i)));
    let turn = match (before, after) {
        (Some(a), Some(b)) => (a + b) / 2.0,
        (one, other) => one.or(other).unwrap_or(0.0),
    };
    turn * here[0].hypot(here[1])
}

pub fn length(a: P, b: P) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn cross(a: Point, b: Point) -> Point {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUARTER: Arc = Arc { start: [2.0, 0.0, 0.0], end: [0.0, 2.0, 0.0], centre: [0.0; 3], normal: [0.0, 0.0, 1.0] };

    fn near(a: Point, b: Point) -> bool {
        sub(a, b).iter().all(|v| v.abs() < 1e-9)
    }

    #[test]
    fn arcs_go_around_their_normal() {
        let (points, curve) = arc(&QUARTER);
        assert!(near(points[0], QUARTER.start) && near(points[points.len() - 1], QUARTER.end));
        assert_eq!(curve, Curve::Even(TAU / 4.0 / (points.len() - 1) as f64));
        // The other way round it is the long way, to the right.
        let (points, curve) = arc(&Arc { normal: [0.0, 0.0, -1.0], ..QUARTER });
        assert!(points.iter().any(|p| p[0] < -1.0 && p[1] < -1.0));
        assert!(matches!(curve, Curve::Even(turn) if (turn * (points.len() - 1) as f64 + 0.75 * TAU).abs() < 1e-9));
        let (points, _) = arc(&Arc { end: QUARTER.start, ..QUARTER });
        assert!(near(points[0], points[points.len() - 1]) && points.len() > 16);
    }

    #[test]
    fn ellipses_keep_their_ends() {
        let (start, end) = ([3.0, 0.0, 0.0], [0.0, 1.0, 0.0]);
        let axes = [[5.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
        let points = ellipse(&Ellipse { start, end, centre: [0.0; 3], axes, radii: [3.0, 1.0] });
        assert!(near(points[0], start) && near(points[points.len() - 1], end) && points.len() < 10);
        assert!(points.iter().all(|p| ((p[0] / 3.0).powi(2) + p[1].powi(2) - 1.0).abs() < 1e-9));
    }

    #[test]
    fn curves_turn_and_corners_do_not() {
        let circle: Vec<P> = (0..=20).map(|i| f64::from(i % 20) * TAU / 20.0).map(|a| [a.cos(), a.sin()]).collect();
        assert!((0..20).all(|i| (turn_over(&circle, i) - TAU / 20.0).abs() < 1e-9));
        assert_eq!(turn_over(&[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]], 0), 0.0);
        assert_eq!(turn_over(&[[0.0, 0.0], [1.0, 0.0]], 0), 0.0);
    }
}
