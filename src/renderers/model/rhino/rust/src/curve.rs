//! Flat curves as points: the profiles that Rhino extrudes.

use crate::archive::{Object, Reader};

/// Largest turn from one piece to the next, in radians (11 degrees).
const TURN: f64 = 0.2;
/// A profile of more points than this is not drawn.
const MOST_POINTS: usize = 20_000;
/// Curves made of curves made of curves: deeper ones are not drawn.
const DEPTH: usize = 8;
/// How often a piece between two knots is halved.
const HALVINGS: usize = 6;
const MOST_DEGREE: usize = 32;

pub type Point = [f64; 2];

/// The curves of a profile: the outline, then the holes.
pub fn profile(curve: &Object, count: usize) -> Option<Vec<Vec<Point>>> {
    if count <= 1 {
        let mut points = Vec::new();
        sample(curve, DEPTH, &mut points)?;
        return Some(vec![points]);
    }
    pieces(curve)?.iter().take(count).map(|piece| {
        let mut points = Vec::new();
        sample(piece, DEPTH, &mut points)?;
        Some(points)
    }).collect()
}

/// Adds the points of a curve that continues the last one.
fn sample(curve: &Object, depth: usize, to: &mut Vec<Point>) -> Option<()> {
    let mut data = curve.data;
    match curve.class {
        // Line
        0x4ED7_D4DB => {
            data.skip(1)?;
            let [ax, ay, _, bx, by, _] = data.numbers()?;
            add(to, [ax, ay]);
            add(to, [bx, by]);
        }
        // Arc or circle
        0xCF33_BE2A => {
            data.skip(1)?;
            let [ox, oy, _, xx, xy, _, yx, yy, _] = data.numbers()?;
            data.skip(3 * 8 + 4 * 8)?; // rest of its plane
            let [radius] = data.numbers()?;
            data.skip(9 * 8)?; // three points on it
            let [from, until] = data.numbers()?;
            let turn = until - from;
            if turn.abs() > 7.0 {
                return None;
            }
            let steps = (turn.abs() / TURN).ceil().max(1.0);
            for step in 0..=steps as usize {
                let (sin, cos) = (from + turn * step as f64 / steps).sin_cos();
                add(to, [ox + radius * (cos * xx + sin * yx), oy + radius * (cos * xy + sin * yy)]);
            }
        }
        // Polyline
        0x4ED7_D4E6 => {
            data.skip(1)?;
            for _ in 0..data.count(24)?.min(MOST_POINTS + 1) {
                let [x, y, _] = data.numbers()?;
                add(to, [x, y]);
            }
        }
        0x4ED7_D4E0 | 0xEF63_8317 => {
            for piece in pieces(curve)? {
                sample(&piece, depth.checked_sub(1)?, to)?;
            }
        }
        0x4ED7_D4DD | 0x5EAF_1119 | 0x76A7_09D5 => Spline::read(data)?.sample(to),
        _ => return None,
    }
    (to.len() <= MOST_POINTS).then_some(())
}

/// The curves a curve is joined from.
fn pieces<'a>(curve: &Object<'a>) -> Option<Vec<Object<'a>>> {
    if !matches!(curve.class, 0x4ED7_D4E0 | 0xEF63_8317) {
        return None;
    }
    let mut data = curve.data;
    data.skip(1)?;
    let count = data.count(8)?;
    data.skip(8 + 48)?;
    data.list()?; // where each starts
    (0..count).map(|_| data.object()?).collect()
}

/// Adds a point unless the curve is there already.
fn add(to: &mut Vec<Point>, point: Point) {
    if to.last() != Some(&point) {
        to.push(point);
    }
}

struct Spline {
    degree: usize,
    /// Without the first and the last one of the usual notation.
    knots: Vec<f64>,
    /// x and y times the weight, and the weight.
    poles: Vec<[f64; 3]>,
}

impl Spline {
    fn read(mut data: Reader) -> Option<Self> {
        data.skip(1)?;
        let dimension = data.i32().filter(|d| matches!(d, 2 | 3))?;
        let rational = data.i32()? != 0;
        let degree = usize::try_from(data.i32()?).ok()?.checked_sub(1)?;
        let count = usize::try_from(data.i32()?).ok()?;
        data.skip(8 + 48)?;
        let knots = data.list()?;
        let width = dimension as usize + usize::from(rational);
        let poles = data.count(width * 8)?;
        let sound = (1..=MOST_DEGREE).contains(&degree)
            && count > degree
            && poles == count
            && knots.len() == degree + count - 1
            && knots.windows(2).all(|k| k[0] <= k[1]);
        if !sound {
            return None;
        }
        let poles = (0..poles)
            .map(|_| {
                let [x, y] = data.numbers()?;
                data.skip(8 * (dimension as usize - 2))?;
                let weight = if rational { data.f64()? } else { 1.0 };
                Some([x, y, weight])
            })
            .collect::<Option<_>>()?;
        Some(Self { degree, knots, poles })
    }

    fn sample(&self, to: &mut Vec<Point>) {
        let d = self.degree;
        for span in 0..self.poles.len() - d {
            let (from, until) = (self.knots[span + d - 1], self.knots[span + d]);
            if from >= until || to.len() > MOST_POINTS {
                continue;
            }
            add(to, self.at(span, from));
            // One step per degree, so that no bend hides between two points.
            for step in 0..d {
                let t = |s: usize| from + (until - from) * s as f64 / d as f64;
                let ends = [t(step), t(step + 1)];
                let points = ends.map(|t| self.at(span, t));
                if d > 1 {
                    self.halve(span, ends, points, HALVINGS, to);
                }
                add(to, points[1]);
            }
        }
    }

    /// Adds the points between two where the curve bends.
    fn halve(&self, span: usize, t: [f64; 2], p: [Point; 2], left: usize, to: &mut Vec<Point>) {
        let middle = (t[0] + t[1]) / 2.0;
        let point = self.at(span, middle);
        let (a, b) = (sub(point, p[0]), sub(p[1], point));
        let bend = (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]).abs();
        // The bend at the middle is half of that between the ends.
        if left == 0 || bend < TURN / 2.0 {
            return;
        }
        self.halve(span, [t[0], middle], [p[0], point], left - 1, to);
        add(to, point);
        self.halve(span, [middle, t[1]], [point, p[1]], left - 1, to);
    }

    /// De Boor's scheme.
    fn at(&self, span: usize, t: f64) -> Point {
        let d = self.degree;
        let mut p = [[0.0; 3]; MOST_DEGREE + 1];
        p[..=d].copy_from_slice(&self.poles[span..=span + d]);
        let knots = &self.knots[span..span + 2 * d];
        for round in 1..=d {
            for j in (round..=d).rev() {
                let (low, high) = (knots[j - 1], knots[j + d - round]);
                let share = if high > low { (t - low) / (high - low) } else { 0.0 };
                p[j] = [0, 1, 2].map(|k| p[j - 1][k] + share * (p[j][k] - p[j - 1][k]));
            }
        }
        let [x, y, weight] = p[d];
        if weight == 0.0 { [x, y] } else { [x / weight, y / weight] }
    }
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn points(class: u32, data: &[u8]) -> Option<Vec<Point>> {
        let mut to = Vec::new();
        sample(&Object { class, data: Reader::new(data, true) }, DEPTH, &mut to)?;
        Some(to)
    }

    #[test]
    fn a_rational_spline_runs_along_its_circle() {
        let half = std::f64::consts::FRAC_1_SQRT_2;
        let data = spline(3, &[0.0, 0.0, 1.0, 1.0], &[[2.0, 0.0, 1.0], [2.0 * half, 2.0 * half, half], [0.0, 2.0, 1.0]]);
        let found = points(0x4ED7_D4DD, &data).expect("a curve");
        assert!(found.len() > 8);
        assert!(found.iter().all(|p| (p[0].hypot(p[1]) - 2.0).abs() < 1e-12));
        assert_eq!((found[0], found[found.len() - 1]), ([2.0, 0.0], [0.0, 2.0]));
    }

    #[test]
    fn a_spline_of_degree_one_keeps_its_corners() {
        let data = spline(2, &[0.0, 1.0, 2.0], &[[0.0, 0.0, 1.0], [1.0, 0.0, 1.0], [1.0, 1.0, 1.0]]);
        assert_eq!(points(0x4ED7_D4DD, &data), Some(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]));
    }

    #[test]
    fn refuses_a_spline_with_the_wrong_knots() {
        let data = spline(3, &[0.0, 1.0], &[[0.0; 3]; 3]);
        assert_eq!(points(0x4ED7_D4DD, &data), None);
    }

    #[test]
    fn joins_the_pieces_of_a_curve() {
        let sides = [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]].windows(2).map(|s| line(s[0], s[1])).collect::<Vec<_>>();
        let data = joined(&sides);
        assert_eq!(points(0x4ED7_D4E0, &data), Some(vec![[0.0, 0.0], [1.0, 0.0], [1.0, 1.0]]));
    }
}
