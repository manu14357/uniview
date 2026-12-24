//! Curves as points, and how far they turn between them. With that turn the
//! viewer draws a curve round at every zoom.

use crate::nodes::{Point, Spline};

/// A place on the sheet.
pub type P = [f64; 2];

/// Parts of an ellipse turn by this at most, in radians.
const STEP: f64 = 0.2;
/// Parts of a spline between two of its knots.
const PARTS: usize = 6;
/// A spline has at most this many points.
const MOST: usize = 20_000;

/// Points on an ellipse from an angle to another one.
pub fn ellipse(middle: Point, axes: [Point; 2], [from, to]: [f64; 2]) -> Vec<Point> {
    let turn = to - from;
    if !turn.is_finite() || turn.abs() > 100.0 {
        return Vec::new();
    }
    let steps = (turn.abs() / STEP).ceil().max(1.0) as usize;
    let at = |step: usize| {
        let (sin, cos) = (from + turn * step as f64 / steps as f64).sin_cos();
        [0, 1, 2].map(|i| middle[i] + axes[0][i] * cos + axes[1][i] * sin)
    };
    (0..=steps).map(at).collect()
}

/// Points on a spline, more where it has more knots.
pub fn spline(spline: &Spline) -> Vec<Point> {
    let Spline { degree, knots, points, .. } = spline;
    let last = points.len();
    let spans = (*degree..last).filter(|i| knots[i + 1] > knots[*i]).collect::<Vec<_>>();
    let parts = PARTS.min(MOST / spans.len().max(1)).max(1);
    let mut out = Vec::with_capacity(spans.len() * parts + 1);
    for &span in &spans {
        let (from, to) = (knots[span], knots[span + 1]);
        let first = usize::from(span != spans[0]);
        out.extend((first..=parts).filter_map(|i| on_spline(spline, span, from + (to - from) * i as f64 / parts as f64)));
    }
    out
}

/// De Boor's algorithm, with the weights as a fourth number.
fn on_spline(spline: &Spline, span: usize, at: f64) -> Option<Point> {
    let Spline { degree, knots, weights, points } = spline;
    let mut parts: Vec<[f64; 4]> = (span - degree..=span)
        .map(|i| {
            let weight = weights.get(i).copied().unwrap_or(1.0);
            let [x, y, z] = points[i].map(|v| v * weight);
            [x, y, z, weight]
        })
        .collect();
    for round in 1..=*degree {
        for j in (round..=*degree).rev() {
            let low = knots[j + span - degree];
            let length = knots[j + 1 + span - round] - low;
            let share = if length > 0.0 { (at - low) / length } else { 0.0 };
            parts[j] = [0, 1, 2, 3].map(|k| (1.0 - share) * parts[j - 1][k] + share * parts[j][k]);
        }
    }
    let [x, y, z, weight] = parts[*degree];
    Some([x, y, z].map(|v| v / weight)).filter(|point| point.iter().all(|v| v.is_finite()))
}

/// How far a curve turns over the part after point `i`, as its neighbours show.
pub fn turn_over(points: &[P], i: usize) -> f64 {
    let parts = points.len() - 1;
    let is_closed = parts > 2 && length(points[0], points[parts]) < 1e-6;
    let part = |i: usize| [points[i + 1][0] - points[i][0], points[i + 1][1] - points[i][1]];
    let here = part(i);
    // The turn at a point for a length of 1.
    let bend = |a: P, b: P| (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]) * 2.0 / (a[0].hypot(a[1]) + b[0].hypot(b[1]));
    let before = i.checked_sub(1).or(is_closed.then_some(parts - 1)).map(|i| bend(part(i), here));
    let after = Some(i + 1).filter(|i| *i < parts).or(is_closed.then_some(0)).map(|i| bend(here, part(i)));
    let turn = match (before, after) {
        (Some(a), Some(b)) => (a + b) / 2.0,
        (one, other) => one.or(other).unwrap_or(0.0),
    };
    turn * here[0].hypot(here[1])
}

pub fn length(a: P, b: P) -> f64 {
    (b[0] - a[0]).hypot(b[1] - a[1])
}
