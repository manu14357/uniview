//! Round edges that a file stores as a row of points.
//!
//! Where two surfaces meet, SolidWorks, NX and others often keep only points
//! of the edge, as far apart as 20 degrees on a circle. Joined by straight
//! lines, a drilled hole looks like a polygon. The points themselves are
//! exact, so a smooth curve through them is close to the real edge.
//!
//! Others keep a curve of a hundred pieces for a small hole. The mesher takes
//! points from each piece, so such a curve is replaced by a simpler one.

use cadmpeg_ir::geometry::nurbs::{NurbsCurve, NurbsPoles3};
use cadmpeg_ir::geometry::{CurveGeometry, SolvedCurveGeometry};
use cadmpeg_ir::math::Point3;
use cadmpeg_ir::CadIr;

/// A sharper turn than this is a corner of the edge (40 degrees, in radians).
const CORNER: f64 = 0.7;
/// Distance a left out point may lie beside the curve, as a share of its size.
const BESIDE: f64 = 1e-4;
/// And how far before or behind its place on the curve.
const ALONG: f64 = 2e-3;
/// Curves of up to this many pieces stay as they are.
const SIMPLE: usize = 16;
/// The highest degree of a curve to make simpler.
const MAX_DEGREE: usize = 7;

type Vector = [f64; 3];

/// Replaces rows of points and curves of many pieces by simpler ones.
pub(crate) fn smooth_edges(ir: &mut CadIr) {
    for curve in &mut ir.geometry.curves {
        let (stored, computed) = match &mut curve.geometry {
            CurveGeometry::Procedural { cache: Some(SolvedCurveGeometry::Nurbs(stored)), .. } => (stored, true),
            CurveGeometry::Solved(SolvedCurveGeometry::Nurbs(stored)) => (stored, false),
            _ => continue,
        };
        // Straight lines that the file itself calls the edge stay straight.
        if stored.degree() > 1 || computed {
            if let Some(smooth) = smooth(stored) {
                *stored = smooth;
            }
        }
    }
}

/// A cubic curve close to a stored one, with the same parameters. `None` if
/// the stored one is simple already.
fn smooth(stored: &NurbsCurve) -> Option<NurbsCurve> {
    let degree = usize::try_from(stored.degree()).ok()?;
    if stored.weights().is_some() || !(1..=MAX_DEGREE).contains(&degree) {
        return None;
    }
    let poles: Vec<Vector> = stored.control_points().iter().map(|p| p.get()).map(|p| [p.x, p.y, p.z]).collect();
    let knots = stored.knots().as_slice();
    // Closed curves too start and end at a point; others run on past their ends.
    if knots[0] < knots[degree] || knots[knots.len() - 1] > knots[poles.len()] {
        return None;
    }
    let (points, parameters) = if degree == 1 {
        // The first and the last knot only fill up the row.
        (poles, knots[1..knots.len() - 1].to_vec())
    } else {
        let mut ends = knots[degree..=poles.len()].to_vec();
        ends.dedup();
        if ends.len() <= SIMPLE {
            return None;
        }
        let mut parameters = vec![ends[0]];
        for span in ends.windows(2) {
            parameters.extend([1.0, 2.0, 3.0].map(|third| span[0] + (span[1] - span[0]) * third / 3.0));
        }
        (parameters.iter().map(|t| point_at(degree, knots, &poles, *t)).collect(), parameters)
    };
    if points.len() < 3 || parameters.windows(2).any(|t| t[0] >= t[1]) {
        return None;
    }
    let (kept, poles) = fit(&points, &parameters);
    if degree > 1 && poles.len() >= stored.pole_count() {
        return None;
    }
    let mut knots = Vec::with_capacity(kept.len() * 3 + 2);
    knots.push(parameters[0]);
    for i in kept {
        knots.extend([parameters[i]; 3]);
    }
    knots.push(knots[knots.len() - 1]);
    let poles = poles.into_iter().map(|[x, y, z]| Point3::new(x, y, z)).collect();
    NurbsCurve::new(3, knots, NurbsPoles3::Polynomial { points: poles }, stored.periodic()).ok()
}

/// The point of a B-spline at a parameter, after de Boor.
fn point_at(degree: usize, knots: &[f64], poles: &[Vector], t: f64) -> Vector {
    let span = knots[degree + 1..poles.len()].partition_point(|knot| *knot <= t) + degree;
    let mut row = [[0.0; 3]; MAX_DEGREE + 1];
    row[..=degree].copy_from_slice(&poles[span - degree..=span]);
    for level in 1..=degree {
        for i in (level..=degree).rev() {
            let (from, to) = (knots[span - degree + i], knots[span + 1 + i - level]);
            let share = if to > from { (t - from) / (to - from) } else { 0.0 };
            row[i] = [0, 1, 2].map(|k| row[i - 1][k] * (1.0 - share) + row[i][k] * share);
        }
    }
    row[degree]
}

/// Chooses as few of the points as still give the curve through all of them,
/// and returns them with the curve's control points. Some files store hundreds
/// of points around a small hole.
fn fit(points: &[Vector], parameters: &[f64]) -> (Vec<usize>, Vec<Vector>) {
    let last = points.len() - 1;
    let range = |k: usize| points.iter().fold([f64::MAX, f64::MIN], |r, p| [r[0].min(p[k]), r[1].max(p[k])]);
    let size = [0, 1, 2].map(range).map(|r| r[1] - r[0]);
    let size = dot(size, size).sqrt();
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
                let along = unit(sub(points[i + 1], points[i - 1])).map_or(0.0, |way| dot(off, way));
                along.abs() > size * ALONG || dot(off, off) - along * along > (size * BESIDE).powi(2)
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
            assert!((p[0].hypot(p[1]) - 0.4).abs() < 1e-5);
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

    #[test]
    fn evaluates_a_spline() {
        // Two quadratic pieces: x is the parameter, y its square up to 1 and
        // then 2t - 1.
        let knots = [0.0, 0.0, 0.0, 1.0, 2.0, 2.0, 2.0];
        let poles = [[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [1.5, 2.0, 0.0], [2.0, 3.0, 0.0]];
        for (t, y) in [(0.0, 0.0), (0.5, 0.25), (1.0, 1.0), (1.5, 2.0), (2.0, 3.0)] {
            let p = point_at(2, &knots, &poles, t);
            assert!((p[0] - t).abs() < 1e-12 && (p[1] - y).abs() < 1e-12, "{t} {p:?}");
        }
    }

    #[test]
    fn a_curve_of_many_pieces_becomes_simple() {
        // A cubic spline whose control points follow a circle.
        let angle = |i: i32| f64::from(i) / 128.0 * std::f64::consts::TAU;
        let poles: Vec<_> = (0..=128).map(|i| Point3::new(angle(i).cos(), angle(i).sin(), 0.0)).collect();
        let mut knots = vec![0.0; 3];
        knots.extend((0..=126).map(f64::from));
        knots.extend([126.0; 3]);
        let stored = NurbsCurve::new(3, knots.clone(), NurbsPoles3::Polynomial { points: poles.clone() }, false).unwrap();
        let simple = smooth(&stored).unwrap();
        assert!(simple.pole_count() < 80, "{}", simple.pole_count());
        let raw = |c: &NurbsCurve| c.control_points().iter().map(|p| p.get()).map(|p| [p.x, p.y, p.z]).collect::<Vec<_>>();
        for i in 0..=500 {
            let t = f64::from(i) / 500.0 * 126.0;
            let (a, b) = (point_at(3, &knots, &raw(&stored), t), point_at(3, simple.knots().as_slice(), &raw(&simple), t));
            assert!((a[0].hypot(a[1]) - b[0].hypot(b[1])).abs() < 3e-4, "{t} {a:?} {b:?}");
            assert!((0..3).all(|k| (a[k] - b[k]).abs() < 6e-3), "{t} {a:?} {b:?}");
        }
    }
}
