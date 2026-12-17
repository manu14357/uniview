//! Round edges that a file stores as a row of points.
//!
//! Where two surfaces meet, SolidWorks, NX and others often keep only points
//! of the edge, as far apart as 20 degrees on a circle. Joined by straight
//! lines, a drilled hole looks like a polygon. The points themselves are
//! exact, so a smooth curve through them is close to the real edge.

use cadmpeg_ir::geometry::nurbs::{NurbsCurve, NurbsPoles3};
use cadmpeg_ir::geometry::{CurveGeometry, SolvedCurveGeometry};
use cadmpeg_ir::math::Point3;
use cadmpeg_ir::CadIr;

/// A sharper turn than this is a corner of the edge (40 degrees, in radians).
const CORNER: f64 = 0.7;
/// Distance a left out point may lie off the curve, as a share of its size.
const OFF: f64 = 1e-4;

type Vector = [f64; 3];

/// Replaces the rows of points among the computed curves by smooth curves.
pub(crate) fn smooth_edges(ir: &mut CadIr) {
    for curve in &mut ir.geometry.curves {
        let CurveGeometry::Procedural { cache: Some(SolvedCurveGeometry::Nurbs(stored)), .. } = &mut curve.geometry else {
            continue;
        };
        if let Some(smooth) = smooth(stored) {
            *stored = smooth;
        }
    }
}

/// A cubic curve through the points of a curve of degree 1. It passes each of
/// them at the same parameter as before.
fn smooth(stored: &NurbsCurve) -> Option<NurbsCurve> {
    if stored.degree() != 1 || stored.periodic() || stored.weights().is_some() {
        return None;
    }
    let points: Vec<Vector> = stored.control_points().iter().map(|p| p.get()).map(|p| [p.x, p.y, p.z]).collect();
    // The first and the last knot only fill up the row.
    let parameters = &stored.knots().as_slice()[1..=points.len()];
    if points.len() < 3 || parameters.windows(2).any(|t| t[0] >= t[1]) {
        return None;
    }
    let (kept, poles) = fit(&points, parameters);
    let mut knots = Vec::with_capacity(kept.len() * 3 + 2);
    knots.push(parameters[0]);
    for i in kept {
        knots.extend([parameters[i]; 3]);
    }
    knots.push(knots[knots.len() - 1]);
    let poles = poles.into_iter().map(|[x, y, z]| Point3::new(x, y, z)).collect();
    NurbsCurve::new(3, knots, NurbsPoles3::Polynomial { points: poles }, false).ok()
}

/// Chooses as few of the points as still give the curve through all of them,
/// and returns them with the curve's control points. Some files store hundreds
/// of points around a small hole.
fn fit(points: &[Vector], parameters: &[f64]) -> (Vec<usize>, Vec<Vector>) {
    let last = points.len() - 1;
    let range = |k: usize| points.iter().fold([f64::MAX, f64::MIN], |r, p| [r[0].min(p[k]), r[1].max(p[k])]);
    let size = [0, 1, 2].map(range).map(|r| r[1] - r[0]);
    let allowed = dot(size, size) * OFF * OFF;
    let mut kept: Vec<usize> = (0..=4).map(|quarter| last * quarter / 4).collect();
    kept.dedup();
    loop {
        let chosen: Vec<Vector> = kept.iter().map(|i| points[*i]).collect();
        let poles = cubic_through(&chosen);
        let mut more = Vec::new();
        for (span, ends) in kept.windows(2).enumerate() {
            let (from, to) = (parameters[ends[0]], parameters[ends[1]]);
            let off = (ends[0] + 1..ends[1]).any(|i| {
                let off = sub(at(&poles[span * 3..], (parameters[i] - from) / (to - from)), points[i]);
                dot(off, off) > allowed
            });
            if off {
                more.push((ends[0] + ends[1]) / 2);
            }
        }
        if more.is_empty() {
            return (kept, poles);
        }
        kept.extend(more);
        kept.sort_unstable();
    }
}

/// The point of a cubic with these four control points.
fn at(poles: &[Vector], t: f64) -> Vector {
    let s = 1.0 - t;
    let weights = [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t];
    [0, 1, 2].map(|k| (0..4).map(|i| poles[i][k] * weights[i]).sum())
}

/// The points, with two control points between each pair. On a circle the
/// result follows the circle, also when the points are unevenly spaced.
fn cubic_through(points: &[Vector]) -> Vec<Vector> {
    let steps: Vec<Vector> = points.windows(2).map(|p| sub(p[1], p[0])).collect();
    let inner: Vec<Option<Vector>> = steps.windows(2).map(|s| direction(s[0], s[1])).collect();
    let mut poles = Vec::with_capacity(points.len() * 3);
    poles.push(points[0]);
    for (i, &step) in steps.iter().enumerate() {
        let before = i.checked_sub(1).and_then(|i| inner[i]);
        let after = inner.get(i).copied().flatten();
        let chord = unit(step).unwrap_or([0.0; 3]);
        // At an end and at a corner, as if the step were an arc.
        let first = before.or(after.map(|d| mirrored(d, chord))).unwrap_or(chord);
        let last = after.or(before.map(|d| mirrored(d, chord))).unwrap_or(chord);
        let turn = dot(first, last).clamp(-1.0, 1.0).acos();
        // The length at which the curve keeps to the arc of this turn.
        let share = if turn > 1e-6 { (turn / 4.0).tan() * 2.0 / 3.0 / (turn / 2.0).sin() } else { 1.0 / 3.0 };
        let reach = dot(step, step).sqrt() * share;
        poles.push(along(points[i], first, reach));
        poles.push(along(points[i + 1], last, -reach));
        poles.push(points[i + 1]);
    }
    poles
}

/// The direction of the circle through three points at the middle one, given
/// the two steps between them. `None` at a corner.
fn direction(a: Vector, b: Vector) -> Option<Vector> {
    let (la, lb) = (dot(a, a), dot(b, b));
    if la == 0.0 || lb == 0.0 || dot(a, b) < (la * lb).sqrt() * CORNER.cos() {
        return None;
    }
    unit([0, 1, 2].map(|k| a[k] / la + b[k] / lb))
}

/// The other end's direction of an arc that has this direction at one end.
fn mirrored(direction: Vector, chord: Vector) -> Vector {
    let twice = 2.0 * dot(direction, chord);
    [0, 1, 2].map(|k| chord[k] * twice - direction[k])
}

fn sub(a: Vector, b: Vector) -> Vector {
    [0, 1, 2].map(|k| a[k] - b[k])
}

fn dot(a: Vector, b: Vector) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn unit(a: Vector) -> Option<Vector> {
    let length = dot(a, a).sqrt();
    (length > 0.0).then(|| a.map(|v| v / length))
}

fn along(from: Vector, direction: Vector, distance: f64) -> Vector {
    [0, 1, 2].map(|k| from[k] + direction[k] * distance)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unevenly_spaced_points_of_a_circle_give_the_circle() {
        let angles = [0.0_f64, 0.33, 0.67, 0.8, 1.1, 1.2];
        let points: Vec<Vector> = angles.iter().map(|a| [65.0 * a.cos(), 65.0 * a.sin(), 3.0]).collect();
        let poles = cubic_through(&points);
        assert_eq!(poles.len(), 16);
        for span in 0..5 {
            assert_eq!(poles[span * 3], points[span]);
            for step in 0..=10 {
                let p = at(&poles[span * 3..], f64::from(step) / 10.0);
                assert!((p[0].hypot(p[1]) - 65.0).abs() < 1e-3, "{p:?}");
                assert!((p[2] - 3.0).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn corners_and_straight_lines_stay() {
        let points = [[0.0; 3], [1.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 5.0, 0.0], [2.0, 5.0, 0.0]];
        let poles = cubic_through(&points);
        for (span, ends) in points.windows(2).enumerate() {
            for step in 0..=10 {
                let t = f64::from(step) / 10.0;
                let p = at(&poles[span * 3..], t);
                for k in 0..3 {
                    assert!((p[k] - (ends[0][k] + (ends[1][k] - ends[0][k]) * t)).abs() < 1e-12, "{span} {p:?}");
                }
            }
        }
    }

    #[test]
    fn the_curve_keeps_its_parameters() {
        let points = [[0.0, 0.0, 0.0], [1.0, 0.1, 0.0], [2.0, 0.0, 0.0]].map(|[x, y, z]| Point3::new(x, y, z));
        let stored = NurbsCurve::new(1, vec![2.0, 2.0, 5.0, 6.0, 6.0], NurbsPoles3::Polynomial { points: points.to_vec() }, false).unwrap();
        let smooth = smooth(&stored).unwrap();
        assert_eq!(smooth.degree(), 3);
        assert_eq!(smooth.knots().as_slice(), [2.0, 2.0, 2.0, 2.0, 5.0, 5.0, 5.0, 6.0, 6.0, 6.0, 6.0]);
        assert_eq!(smooth.pole_count(), 7);
        assert!(super::smooth(&smooth).is_none());
    }

    #[test]
    fn a_small_hole_with_many_points_keeps_a_few() {
        let parameters: Vec<f64> = (0..=256).map(|i| f64::from(i) / 256.0 * std::f64::consts::TAU).collect();
        let points: Vec<Vector> = parameters.iter().map(|a| [0.4 * a.cos(), 0.4 * a.sin(), 1.0]).collect();
        let (kept, poles) = fit(&points, &parameters);
        assert!(kept.len() <= 17, "{}", kept.len());
        assert_eq!((kept[0], kept[kept.len() - 1]), (0, 256));
        for p in (0..kept.len() - 1).map(|span| at(&poles[span * 3..], 0.3)) {
            assert!((p[0].hypot(p[1]) - 0.4).abs() < 1e-4);
        }
    }

    #[test]
    fn a_corner_between_many_points_stays() {
        let points: Vec<Vector> =
            (0..40).map(|i| if i < 17 { [f64::from(i), 0.0, 0.0] } else { [16.0, f64::from(i - 16), 0.0] }).collect();
        let parameters: Vec<f64> = (0..40).map(f64::from).collect();
        let (kept, _) = fit(&points, &parameters);
        assert!(kept.contains(&16) && kept.len() < 16, "{kept:?}");
    }
}
