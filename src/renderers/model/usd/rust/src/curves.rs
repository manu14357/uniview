//! Curves, as lines, and patches of curved surfaces.

use uniview_model::Mesh;

use crate::stage::Stage;

type Point = [f64; 3];

/// Straight pieces for each bent one of a curve.
const PIECES: usize = 8;
/// Points a surface patch has along each side at most.
const MOST_ALONG: usize = 200;

/// The curves of a prim as lines through `points`.
pub fn lines(stage: &Stage, prim: u32, kind: &str, points: &[Point], unit: f64) -> Vec<Vec<Point>> {
    let list = |name: &str| stage.value(prim, name).and_then(|v| v.integers()).unwrap_or_default();
    let word = |name: &str| stage.value(prim, name).and_then(|v| v.word());
    let cubic = word("type").is_none_or(|t| t != "linear");
    let (basis, wrap) = (word("basis"), word("wrap"));
    let (basis, wrap) = (basis.as_deref().unwrap_or("bezier"), wrap.as_deref().unwrap_or("nonperiodic"));
    let mut counts = list("curveVertexCounts");
    if counts.is_empty() {
        counts = vec![points.len() as i32];
    }
    let orders = list("order");
    let knots: Vec<f64> = stage.value(prim, "knots").and_then(|v| v.reals::<f64, 1>()).unwrap_or_default().into_iter().map(|[k]| k).collect();
    let (mut rest, mut knots) = (points, &knots[..]);
    let unstated = knots.is_empty();
    // Where each point of a Hermite curve leads, in units of the scene.
    let tangents = stage.value(prim, "tangents").and_then(|v| v.reals::<f64, 3>()).unwrap_or_default();
    let tangents: Vec<Point> = tangents.into_iter().map(|t| t.map(|c| c * unit)).collect();
    let mut lines = Vec::with_capacity(counts.len());
    for (i, count) in counts.iter().enumerate() {
        let Some((curve, others)) = rest.split_at_checked(usize::try_from(*count).unwrap_or(0)) else {
            break;
        };
        rest = others;
        let line = match kind {
            "NurbsCurves" => {
                let order = orders.get(i).or(orders.first()).map_or(4, |o| usize::try_from(*o).unwrap_or(0));
                if unstated {
                    spline(curve, order, &even(curve.len(), order))
                } else {
                    let Some((own, others)) = knots.split_at_checked(curve.len().saturating_add(order)) else {
                        break;
                    };
                    knots = others;
                    spline(curve, order, own)
                }
            }
            "HermiteCurves" => {
                let first = points.len() - rest.len() - curve.len();
                match tangents.get(first..first + curve.len()) {
                    Some(tangents) => led(curve, tangents),
                    None => curve.to_vec(),
                }
            }
            _ if !cubic => {
                let mut line = curve.to_vec();
                if wrap == "periodic" {
                    line.extend(curve.first());
                }
                line
            }
            // Too few points for a bent curve.
            _ if wrap == "nonperiodic" && curve.len() < 4 => curve.to_vec(),
            _ => bent(curve, basis, wrap),
        };
        if line.len() > 1 {
            lines.push(line);
        }
    }
    lines
}

/// A cubic curve in one of the ways USD knows.
fn bent(points: &[Point], basis: &str, wrap: &str) -> Vec<Point> {
    let step = if basis == "bezier" { 3 } else { 1 };
    let mut points = points.to_vec();
    if points.len() < 2 {
        return points;
    }
    match wrap {
        "periodic" => points.extend_from_within(..if step == 3 { 1 } else { 3.min(points.len()) }),
        "pinned" if step == 1 => {
            // Goes on past its ends so that it reaches them.
            let mirrored = |end: Point, next: Point| [0, 1, 2].map(|k| 2.0 * end[k] - next[k]);
            let last = points.len() - 1;
            let ends = [mirrored(points[0], points[1]), mirrored(points[last], points[last - 1])];
            points.insert(0, ends[0]);
            points.push(ends[1]);
        }
        _ => {}
    }
    let weights = |t: f64| {
        let s = 1.0 - t;
        match basis {
            "bspline" => [s * s * s, 3.0 * t * t * t - 6.0 * t * t + 4.0, 3.0 * s * s * s - 6.0 * s * s + 4.0, t * t * t].map(|w| w / 6.0),
            "catmullRom" => {
                [-t * s * s, 2.0 - 5.0 * t * t + 3.0 * t * t * t, 2.0 - 5.0 * s * s + 3.0 * s * s * s, -s * t * t].map(|w| w / 2.0)
            }
            _ => [s * s * s, 3.0 * s * s * t, 3.0 * s * t * t, t * t * t],
        }
    };
    let mut line = Vec::with_capacity(points.len() / step * PIECES + 1);
    for (i, p) in points.windows(4).step_by(step).enumerate() {
        for piece in usize::from(i > 0)..=PIECES {
            let w = weights(piece as f64 / PIECES as f64);
            line.push([0, 1, 2].map(|k| (0..4).map(|j| w[j] * p[j][k]).sum()));
        }
    }
    line
}

/// A curve through points, in each of which it has a given direction.
fn led(points: &[Point], tangents: &[Point]) -> Vec<Point> {
    let mut line = vec![points[0]];
    for (p, m) in points.windows(2).zip(tangents.windows(2)) {
        for piece in 1..=PIECES {
            let t = piece as f64 / PIECES as f64;
            let (t2, t3) = (t * t, t * t * t);
            let w = [2.0 * t3 - 3.0 * t2 + 1.0, t3 - 2.0 * t2 + t, 3.0 * t2 - 2.0 * t3, t3 - t2];
            line.push([0, 1, 2].map(|k| w[0] * p[0][k] + w[1] * m[0][k] + w[2] * p[1][k] + w[3] * m[1][k]));
        }
    }
    line
}

/// Knots for a spline that states none: it reaches its ends and is even in between.
fn even(count: usize, order: usize) -> Vec<f64> {
    let last = (count + 1).saturating_sub(order);
    (0..count.saturating_add(order)).map(|i| (i + 1).saturating_sub(order).min(last) as f64).collect()
}

/// Where a spline is looked at: its span of control points and the parameter.
fn places(count: usize, order: usize, knots: &[f64], pieces: usize) -> Vec<(usize, f64)> {
    let mut places = Vec::new();
    if order < 2 || count < order || knots.len() < count + order || knots.windows(2).any(|k| k[0] > k[1] || k[1].is_nan()) {
        return places;
    }
    for span in order - 1..count {
        let (from, to) = (knots[span], knots[span + 1]);
        if to > from {
            let first = usize::from(!places.is_empty());
            places.extend((first..=pieces).map(|i| (span, from + (to - from) * i as f64 / pieces as f64)));
        }
    }
    places
}

/// The shares of the control points `span + 1 - order ..= span`.
fn shares(order: usize, knots: &[f64], span: usize, t: f64) -> Vec<f64> {
    let mut shares = vec![1.0];
    for degree in 1..order {
        let mut next = vec![0.0; degree + 1];
        for (i, share) in shares.iter().enumerate() {
            let (from, to) = (knots[span + 1 + i - degree], knots[span + 1 + i]);
            let part = if to > from { (t - from) / (to - from) } else { 0.0 };
            next[i] += share * (1.0 - part);
            next[i + 1] += share * part;
        }
        shares = next;
    }
    shares
}

fn spline(points: &[Point], order: usize, knots: &[f64]) -> Vec<Point> {
    let pieces = if order == 2 { 1 } else { PIECES };
    let one = |(span, t): (usize, f64)| {
        let shares = shares(order, knots, span, t);
        [0, 1, 2].map(|k| shares.iter().zip(&points[span + 1 - order..]).map(|(s, p)| s * p[k]).sum())
    };
    places(points.len(), order, knots, pieces).into_iter().map(one).collect()
}

/// A surface patch as a grid of triangles.
pub fn patch(stage: &Stage, prim: u32, points: &[Point]) -> Option<Mesh> {
    let side = |count: &str, order: &str, knots: &str| {
        let number = |name: &str| stage.value(prim, name)?.number().filter(|n| *n >= 0.0).map(|n| n as usize);
        let knots: Vec<f64> = stage.value(prim, knots)?.reals::<f64, 1>()?.into_iter().map(|[k]| k).collect();
        let (count, order) = (number(count)?, number(order)?);
        let spans = count.checked_add(1)?.checked_sub(order)?.max(1);
        let pieces = if order == 2 { 1 } else { (MOST_ALONG / spans).clamp(1, PIECES) };
        let places = places(count, order, &knots, pieces);
        let shares: Vec<_> = places.iter().map(|(span, t)| (span + 1 - order, shares(order, &knots, *span, *t))).collect();
        (shares.len() > 1).then_some((count, shares))
    };
    let (wide, across) = side("uVertexCount", "uOrder", "uKnots")?;
    let (high, up) = side("vVertexCount", "vOrder", "vKnots")?;
    if points.len() < wide.checked_mul(high)? || across.len().checked_mul(up.len())? > 1 << 22 {
        return None;
    }
    let weights = stage.value(prim, "pointWeights").and_then(|v| v.reals::<f64, 1>()).filter(|w| w.len() == points.len());
    let mut mesh = Mesh::default();
    for (row, v) in &up {
        for (column, u) in &across {
            let mut sum = [0.0; 4];
            for (j, v) in v.iter().enumerate() {
                for (i, u) in u.iter().enumerate() {
                    let at = (row + j) * wide + column + i;
                    let share = u * v * weights.as_ref().map_or(1.0, |w| w[at][0]);
                    (0..3).for_each(|k| sum[k] += share * points[at][k]);
                    sum[3] += share;
                }
            }
            mesh.positions.push([0, 1, 2].map(|k| if sum[3] == 0.0 { 0.0 } else { sum[k] / sum[3] }));
        }
    }
    let width = across.len() as u32;
    for row in 0..up.len() as u32 - 1 {
        for column in 0..width - 1 {
            let a = row * width + column;
            mesh.triangles.extend([[a, a + 1, a + width + 1], [a, a + width + 1, a + width]]);
        }
    }
    if stage.value(prim, "orientation").and_then(|v| v.word()).is_some_and(|w| w == "leftHanded") {
        mesh.triangles.iter_mut().for_each(|t| t.swap(1, 2));
    }
    Some(mesh)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bent_curves_reach_their_ends() {
        let points = [[0.0, 0.0, 0.0], [1.0, 2.0, 0.0], [3.0, 2.0, 0.0], [4.0, 0.0, 0.0]];
        for (basis, wrap, count) in [("bezier", "nonperiodic", 9), ("catmullRom", "pinned", 25), ("bspline", "pinned", 25)] {
            let line = bent(&points, basis, wrap);
            assert_eq!(line.len(), count, "{basis}");
            let near = |a: Point, b: Point| (0..3).all(|k| (a[k] - b[k]).abs() < 1e-12);
            assert!(near(line[0], points[0]) && near(line[count - 1], points[3]), "{basis} {line:?}");
        }
        let ring = bent(&points, "bspline", "periodic");
        assert_eq!(ring.len(), 33);
        assert!((0..3).all(|k| (ring[0][k] - ring[32][k]).abs() < 1e-12));
    }

    #[test]
    fn follows_a_spline() {
        // y is the square of x.
        let points = [[0.0, 0.0, 0.0], [0.5, 0.0, 0.0], [1.5, 2.0, 0.0], [2.0, 4.0, 0.0]];
        let line = spline(&points, 3, &[0.0, 0.0, 0.0, 1.0, 2.0, 2.0, 2.0]);
        assert_eq!(line.len(), 17);
        assert!(line.iter().all(|p| (p[1] - p[0] * p[0]).abs() < 1e-12), "{line:?}");
        assert!(spline(&points, 9, &[0.0; 7]).is_empty());
        let line = spline(&points, 3, &even(4, 3));
        assert!(line[0] == points[0] && line.last() == points.last() && line.len() == 17, "{line:?}");
        assert!(spline(&points, 9, &even(4, 9)).is_empty() && spline(&points, 0, &even(4, 0)).is_empty());
    }

    #[test]
    fn follows_directions() {
        let line = led(&[[0.0; 3], [1.0, 0.0, 0.0]], &[[0.0, 1.0, 0.0]; 2]);
        assert_eq!((line.len(), line[0], line[8]), (9, [0.0; 3], [1.0, 0.0, 0.0]));
        assert!(line[2][1] > 0.09 && line[6][1] < -0.09);
    }
}
