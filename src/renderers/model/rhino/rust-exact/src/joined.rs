//! Edges made of several curves, joined into one.
//!
//! Rhino often keeps an edge as a row of lines, arcs and free curves. The
//! shared reader has the pieces but cannot walk along such a row, and leaves
//! out every face with one. All pieces have an exact form as a NURBS curve, and
//! so has the whole row.

use std::collections::HashMap;

use cadmpeg_ir::geometry::nurbs::NurbsCurve;
use cadmpeg_ir::geometry::{CurveGeometry, SolvedCurveGeometry};
use cadmpeg_ir::math::Point3;
use cadmpeg_ir::CadIr;

const MAX_DEGREE: usize = 11;
/// Rows may hold rows.
const DEPTH: usize = 8;
const MOST_SPANS: usize = 100_000;

/// A point times its weight, and the weight.
type Pole = [f64; 4];

/// One polynomial span, as a Bézier curve.
struct Span {
    range: [f64; 2],
    poles: Vec<Pole>,
}

pub fn join_rows(ir: &mut CadIr) {
    let curves = &ir.geometry.curves;
    let ids: HashMap<&str, usize> = curves.iter().enumerate().map(|(i, c)| (c.id.as_str(), i)).collect();
    let whole = |i: usize| {
        let mut spans = Vec::new();
        collect(ir, &ids, i, DEPTH, &mut spans)?;
        join(spans)
    };
    let is_row = |g: &CurveGeometry| matches!(g, CurveGeometry::Solved(SolvedCurveGeometry::Composite { .. }));
    let rows = (0..curves.len()).filter(|i| is_row(&curves[*i].geometry));
    let joined: Vec<_> = rows.filter_map(|i| Some((i, whole(i)?))).collect();
    for (i, curve) in joined {
        ir.geometry.curves[i].geometry = CurveGeometry::Solved(SolvedCurveGeometry::Nurbs(curve));
    }
}

fn collect(ir: &CadIr, ids: &HashMap<&str, usize>, curve: usize, depth: usize, spans: &mut Vec<Span>) -> Option<()> {
    match &ir.geometry.curves[curve].geometry {
        CurveGeometry::Solved(SolvedCurveGeometry::Nurbs(curve)) => split(curve, spans),
        CurveGeometry::Solved(SolvedCurveGeometry::Composite { segments, .. }) if depth > 0 => {
            segments.iter().try_for_each(|piece| {
                let curve = *ids.get(piece.curve.as_str())?;
                if piece.same_sense { collect(ir, ids, curve, depth - 1, spans) } else { None }
            })
        }
        _ => None,
    }
}

/// Cuts a curve at its knots.
fn split(curve: &NurbsCurve, spans: &mut Vec<Span>) -> Option<()> {
    let degree = usize::try_from(curve.degree()).ok().filter(|d| (1..=MAX_DEGREE).contains(d))?;
    let weights = curve.weights();
    let weight = |i: usize| weights.as_ref().map_or(1.0, |w| w[i].get());
    let poles: Vec<Pole> = curve.control_points().iter().enumerate().map(|(i, p)| {
        let (p, w) = (p.get(), weight(i));
        [p.x * w, p.y * w, p.z * w, w]
    }).collect();
    let knots = curve.knots().as_slice();
    for k in degree..poles.len() {
        let range = [knots[k], knots[k + 1]];
        if range[0] >= range[1] {
            continue;
        }
        if spans.len() == MOST_SPANS {
            return None;
        }
        // The blossom of the span: the last `j` steps look at its end.
        let pole = |j: usize| {
            let mut row = poles[k - degree..=k].to_vec();
            for level in 1..=degree {
                let t = range[usize::from(level <= j)];
                for i in (level..=degree).rev() {
                    let (from, to) = (knots[k - degree + i], knots[k + 1 + i - level]);
                    let share = (t - from) / (to - from);
                    row[i] = mix(row[i - 1], row[i], share);
                }
            }
            row[degree]
        };
        spans.push(Span { range, poles: (0..=degree).map(pole).collect() });
    }
    Some(())
}

fn join(spans: Vec<Span>) -> Option<NurbsCurve> {
    let degree = spans.iter().map(|s| s.poles.len() - 1).max()?;
    let mut poles: Vec<Pole> = Vec::with_capacity(spans.len() * degree + 1);
    let mut knots = vec![spans[0].range[0]; degree + 1];
    for mut span in spans {
        let start = *knots.last()?;
        if (span.range[0] - start).abs() > 1e-6 * (span.range[1] - start).abs() || span.range[1] <= start {
            return None;
        }
        while span.poles.len() <= degree {
            span.poles = raised(&span.poles);
        }
        if let Some(last) = poles.pop() {
            // The same curve with all weights scaled, so that they meet.
            let scale = last[3] / span.poles[0][3];
            span.poles.iter_mut().flatten().for_each(|v| *v *= scale);
            span.poles[0] = mix(last, span.poles[0], 0.5);
        }
        poles.append(&mut span.poles);
        knots.extend(vec![span.range[1]; degree]);
    }
    knots.push(*knots.last()?);
    let weights: Vec<f64> = poles.iter().map(|p| p[3]).collect();
    if weights.iter().any(|w| !w.is_finite() || *w <= 0.0) {
        return None;
    }
    let plain = weights.iter().all(|w| (w / weights[0] - 1.0).abs() < 1e-12);
    let points = poles.iter().map(|[x, y, z, w]| Point3::new(x / w, y / w, z / w)).collect();
    NurbsCurve::from_lanes(u32::try_from(degree).ok()?, knots, points, (!plain).then_some(weights), false).ok()
}

/// The same Bézier curve, written with one control point more.
fn raised(poles: &[Pole]) -> Vec<Pole> {
    let count = poles.len();
    (0..=count).map(|i| match i {
        0 => poles[0],
        i if i == count => poles[count - 1],
        i => mix(poles[i], poles[i - 1], i as f64 / count as f64),
    }).collect()
}

fn mix(a: Pole, b: Pole, share: f64) -> Pole {
    [0, 1, 2, 3].map(|k| a[k] * (1.0 - share) + b[k] * share)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn curve(degree: u32, knots: &[f64], points: &[[f64; 3]], weights: Option<Vec<f64>>) -> NurbsCurve {
        let points = points.iter().map(|[x, y, z]| Point3::new(*x, *y, *z)).collect();
        NurbsCurve::from_lanes(degree, knots.to_vec(), points, weights, false).unwrap()
    }

    fn at(spans: &[Span], t: f64) -> [f64; 3] {
        let span = spans.iter().find(|s| t <= s.range[1]).unwrap();
        let share = (t - span.range[0]) / (span.range[1] - span.range[0]);
        let mut row = span.poles.clone();
        while row.len() > 1 {
            row = row.windows(2).map(|p| mix(p[0], p[1], share)).collect();
        }
        [0, 1, 2].map(|k| row[0][k] / row[0][3])
    }

    #[test]
    fn joins_a_line_an_arc_and_a_free_curve() {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let line = curve(1, &[0.0, 0.0, 2.0, 2.0], &[[1.0, -2.0, 0.0], [1.0, 0.0, 0.0]], None);
        let arc = curve(2, &[2.0, 2.0, 2.0, 5.0, 5.0, 5.0], &[[1.0, 0.0, 0.0], [1.0, 1.0, 0.0], [0.0, 1.0, 0.0]], Some(vec![3.0, 3.0 * half, 3.0]));
        let free = curve(3, &[5.0, 5.0, 5.0, 5.0, 6.0, 8.0, 8.0, 8.0, 8.0],
            &[[0.0, 1.0, 0.0], [-1.0, 1.0, 0.0], [-2.0, 2.0, 0.0], [-3.0, 0.0, 1.0], [-4.0, 1.0, 0.0]], None);
        let mut spans = Vec::new();
        for piece in [&line, &arc, &free] {
            split(piece, &mut spans).unwrap();
        }
        assert_eq!(spans.len(), 4);
        let whole = join(spans).unwrap();
        assert_eq!((whole.degree(), whole.pole_count()), (3, 13));
        let mut spans = Vec::new();
        split(&whole, &mut spans).unwrap();
        for (t, wanted) in [(1.0, [1.0, -1.0, 0.0]), (3.5, [half, half, 0.0]), (8.0, [-4.0, 1.0, 0.0])] {
            let point = at(&spans, t);
            assert!((0..3).all(|k| (point[k] - wanted[k]).abs() < 1e-9), "{point:?} at {t}");
        }
        let mut alone = Vec::new();
        split(&free, &mut alone).unwrap();
        for t in [5.3, 6.0, 7.1] {
            let (a, b) = (at(&spans, t), at(&alone, t));
            assert!((0..3).all(|k| (a[k] - b[k]).abs() < 1e-9));
        }
    }

    #[test]
    fn refuses_pieces_that_do_not_follow_each_other() {
        let first = curve(1, &[0.0, 0.0, 2.0, 2.0], &[[0.0; 3], [1.0, 0.0, 0.0]], None);
        let second = curve(1, &[3.0, 3.0, 4.0, 4.0], &[[1.0, 0.0, 0.0], [2.0, 0.0, 0.0]], None);
        let mut spans = Vec::new();
        split(&first, &mut spans).unwrap();
        split(&second, &mut spans).unwrap();
        assert!(join(spans).is_none());
        assert!(join(Vec::new()).is_none());
    }
}
