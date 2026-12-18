//! Free curves and surfaces: through given points, or with control points.

use crate::surface::Frame;
use crate::vector::{add, scale, sub, Point};

/// Number of the span of `knots` that `at` is in.
fn span(knots: &[f64], at: f64) -> usize {
    knots.partition_point(|knot| *knot <= at).clamp(1, knots.len() - 1) - 1
}

/// Weights of both points and both tangents of a span at `s` from 0 to 1.
fn hermite(s: f64, length: f64) -> [f64; 4] {
    let r = 1.0 - s;
    [(1.0 + 2.0 * s) * r * r, (3.0 - 2.0 * s) * s * s, s * r * r * length, -s * s * r * length]
}

fn is_rising(params: &[f64]) -> bool {
    params.len() > 1 && params.windows(2).all(|p| p[0] <= p[1]) && params[0] < params[params.len() - 1]
}

/// Tangents that make the pieces between `points` join without a change of
/// curvature, from the tangents at both ends.
fn tangents(params: &[f64], points: &[Point], ends: [Point; 2]) -> Vec<Point> {
    let last = points.len() - 1;
    let step = |i: usize| (params[i + 1] - params[i]).max(1e-12);
    let slope = |i: usize| scale(sub(points[i + 1], points[i]), 1.0 / step(i));
    let mut result = vec![[0.0; 3]; points.len()];
    result[0] = ends[0];
    result[last] = ends[1];
    // One equation per inner point, with three unknowns each, solved from the
    // front and then filled in from the back.
    let mut above = vec![0.0; points.len()];
    for i in 1..last {
        let (before, after) = (step(i - 1), step(i));
        let pivot = 2.0 * (before + after) - after * above[i - 1];
        above[i] = before / pivot;
        let right = add(scale(slope(i - 1), 3.0 * after), scale(slope(i), 3.0 * before));
        result[i] = scale(sub(right, scale(result[i - 1], after)), 1.0 / pivot);
    }
    for i in (1..last).rev() {
        result[i] = sub(result[i], scale(result[i + 1], above[i]));
    }
    result
}

/// The same for a row that ends where it starts, and has no ends.
fn closed_tangents(params: &[f64], points: &[Point]) -> Vec<Point> {
    // What is this far away no longer matters.
    const REACH: usize = 24;
    let pieces = points.len() - 1;
    let period = params[pieces] - params[0];
    let around = |i: usize| {
        let place = i as i64 - REACH as i64;
        let (turns, at) = (place.div_euclid(pieces as i64), place.rem_euclid(pieces as i64) as usize);
        (params[at] + turns as f64 * period, points[at])
    };
    let (params, points): (Vec<f64>, Vec<Point>) = (0..pieces + 1 + 2 * REACH).map(around).unzip();
    let all = tangents(&params, &points, [[0.0; 3]; 2]);
    all[REACH..=REACH + pieces].to_vec()
}

/// A curve through points.
pub struct Through {
    params: Vec<f64>,
    points: Vec<Point>,
    tangents: Vec<Point>,
}

impl Through {
    /// `slopes` are the tangents at both ends or at every point.
    /// `slopes` are the tangents at both ends or at every point, and none if
    /// the curve is closed.
    pub fn new(points: &[Point], slopes: &[Point], params: Vec<f64>) -> Option<Self> {
        if !is_rising(&params) || params.len() != points.len() {
            return None;
        }
        let tangents = match slopes {
            [] => closed_tangents(&params, points),
            all if all.len() == points.len() => all.to_vec(),
            [first, last] => tangents(&params, points, [*first, *last]),
            _ => return None,
        };
        Some(Self { params, points: points.to_vec(), tangents })
    }

    fn at(&self, at: f64) -> Point {
        let i = span(&self.params, at);
        let length = (self.params[i + 1] - self.params[i]).max(1e-12);
        let [a, b, c, d] = hermite((at - self.params[i]) / length, length);
        let (p, t) = (&self.points, &self.tangents);
        [0, 1, 2].map(|k| p[i][k] * a + p[i + 1][k] * b + t[i][k] * c + t[i + 1][k] * d)
    }
}

/// A curve with control points.
pub struct BSpline {
    degree: usize,
    knots: Vec<f64>,
    /// Weighted points, and their weights.
    points: Vec<[f64; 4]>,
}

/// Higher degrees than this are not from a real file.
const MAX_DEGREE: usize = 25;

impl BSpline {
    pub fn new(degree: usize, knots: Vec<f64>, points: Vec<Point>, weights: Vec<f64>) -> Option<Self> {
        let fits = (1..=MAX_DEGREE).contains(&degree) && points.len() > degree && knots.len() == points.len() + degree + 1;
        if !fits || !is_rising(&knots[degree..=points.len()]) || !is_rising(&knots) {
            return None;
        }
        let points = points.iter().enumerate().map(|(i, p)| {
            let w = weights.get(i).copied().unwrap_or(1.0);
            [p[0], p[1], p[2], w]
        });
        Some(Self { degree, points: points.collect(), knots })
    }

    fn at(&self, at: f64) -> Point {
        let (first, weights) = basis(&self.knots, self.degree, at);
        project(weights.iter().zip(&self.points[first..]).fold([0.0; 4], |sum, (w, p)| [0, 1, 2, 3].map(|k| sum[k] + w * p[k])))
    }
}

fn project(p: [f64; 4]) -> Point {
    [p[0] / p[3], p[1] / p[3], p[2] / p[3]]
}

/// The first control point that counts at `at`, and the weights of it and the
/// `degree` that follow.
fn basis(knots: &[f64], degree: usize, at: f64) -> (usize, [f64; MAX_DEGREE + 1]) {
    let points = knots.len() - degree - 1;
    let at = at.clamp(knots[degree], knots[points]);
    let i = knots[..points].partition_point(|knot| *knot <= at).max(degree + 1) - 1;
    let mut weights = [0.0; MAX_DEGREE + 1];
    weights[0] = 1.0;
    for d in 1..=degree {
        let mut carried = 0.0;
        for k in 0..d {
            let (low, high) = (knots[i + k + 1 - d], knots[i + k + 1]);
            let share = if high > low { weights[k] / (high - low) } else { 0.0 };
            weights[k] = carried + (high - at) * share;
            carried = (at - low) * share;
        }
        weights[d] = carried;
    }
    (i - degree, weights)
}

pub enum Curve {
    Through(Through),
    B(BSpline),
    /// Part of an ellipse.
    Conic { frame: Frame, radii: [f64; 2], range: [f64; 2] },
}

/// A curve that a surface is made from, with places from 0 to 1.
pub struct Row {
    pub curve: Curve,
    pub reversed: bool,
}

impl Row {
    pub fn at(&self, at: f64) -> Point {
        let [first, last] = match &self.curve {
            Curve::Through(c) => [c.params[0], c.params[c.params.len() - 1]],
            Curve::B(c) => [c.knots[c.degree], c.knots[c.points.len()]],
            Curve::Conic { range, .. } => *range,
        };
        let at = if self.reversed { 1.0 - at } else { at };
        let at = first + at * (last - first);
        match &self.curve {
            Curve::Through(curve) => curve.at(at),
            Curve::B(curve) => curve.at(at),
            Curve::Conic { frame, radii, .. } => frame.at([radii[0] * at.cos(), radii[1] * at.sin(), 0.0]),
        }
    }
}

/// A surface through a grid of points.
pub struct Patch {
    u: Vec<f64>,
    v: Vec<f64>,
    /// Point, both tangents and the twist, with `v` changing first.
    points: Vec<[Point; 4]>,
}

impl Patch {
    /// Tangents and twists are those at the rim of the grid. There are none in
    /// a direction in which the surface is closed.
    pub fn new(points: &[Point], u_ends: &[Point], v_ends: &[Point], twists: &[Point], u: Vec<f64>, v: Vec<f64>) -> Option<Self> {
        let (nu, nv) = (u.len(), v.len());
        let ends = |list: &[Point], count: usize| list.is_empty() || list.len() == count;
        let fits = points.len() == nu.checked_mul(nv)? && ends(u_ends, 2 * nv) && ends(v_ends, 2 * nu) && ends(twists, 4);
        if !fits || !is_rising(&u) || !is_rising(&v) {
            return None;
        }
        // Twists as tangents in `u` of the tangents in `v` on both sides.
        let sides = [0, 1].map(|side| {
            let line = if v_ends.is_empty() { Vec::new() } else { v_ends[side * nu..(side + 1) * nu].to_vec() };
            match twists {
                _ if line.is_empty() => Vec::new(),
                [] => closed_tangents(&u, &line),
                all => tangents(&u, &line, [all[side], all[2 + side]]),
            }
        });
        let mut grid: Vec<[Point; 4]> = points.iter().map(|p| [*p, [0.0; 3], [0.0; 3], [0.0; 3]]).collect();
        for j in 0..nv {
            let line: Vec<_> = (0..nu).map(|i| points[i * nv + j]).collect();
            let along = if u_ends.is_empty() { closed_tangents(&u, &line) } else { tangents(&u, &line, [u_ends[j], u_ends[nv + j]]) };
            for (i, t) in along.into_iter().enumerate() {
                grid[i * nv + j][1] = t;
            }
        }
        for i in 0..nu {
            for k in [0, 1] {
                let line: Vec<_> = grid[i * nv..(i + 1) * nv].iter().map(|p| p[k]).collect();
                let along = if v_ends.is_empty() {
                    closed_tangents(&v, &line)
                } else {
                    let ends = if k == 0 { [v_ends[i], v_ends[nu + i]] } else { [sides[0][i], sides[1][i]] };
                    tangents(&v, &line, ends)
                };
                for (j, t) in along.into_iter().enumerate() {
                    grid[i * nv + j][2 + k] = t;
                }
            }
        }
        Some(Self { u, v, points: grid })
    }

    pub fn at(&self, u: f64, v: f64) -> Point {
        let (i, j) = (span(&self.u, u), span(&self.v, v));
        let (du, dv) = ((self.u[i + 1] - self.u[i]).max(1e-12), (self.v[j + 1] - self.v[j]).max(1e-12));
        let (a, b) = (hermite((u - self.u[i]) / du, du), hermite((v - self.v[j]) / dv, dv));
        let mut sum = [0.0; 3];
        for (side_u, side_v) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            let [p, pu, pv, puv] = &self.points[(i + side_u) * self.v.len() + j + side_v];
            let (a, at) = ([a[side_u], a[2 + side_u]], [b[side_v], b[2 + side_v]]);
            for k in 0..3 {
                sum[k] += a[0] * at[0] * p[k] + a[1] * at[0] * pu[k] + a[0] * at[1] * pv[k] + a[1] * at[1] * puv[k];
            }
        }
        sum
    }
}

/// A surface with control points.
pub struct Net {
    degrees: [usize; 2],
    u: Vec<f64>,
    v: Vec<f64>,
    /// With `v` changing first.
    points: Vec<[f64; 4]>,
}

impl Net {
    pub fn new(degrees: [usize; 2], u: Vec<f64>, v: Vec<f64>, points: Vec<Point>, weights: &[f64]) -> Option<Self> {
        let count = |knots: &[f64], degree: usize| {
            let count = knots.len().checked_sub(degree + 1)?;
            let fits = (1..=MAX_DEGREE).contains(&degree) && count > degree && is_rising(&knots[degree..=count]) && is_rising(knots);
            fits.then_some(count)
        };
        if count(&u, degrees[0])?.checked_mul(count(&v, degrees[1])?)? != points.len() {
            return None;
        }
        let points = points.iter().enumerate().map(|(i, p)| {
            let w = weights.get(i).copied().unwrap_or(1.0);
            [p[0], p[1], p[2], w]
        });
        Some(Self { degrees, points: points.collect(), u, v })
    }

    pub fn at(&self, u: f64, v: f64) -> Point {
        let (i, a) = basis(&self.u, self.degrees[0], u);
        let (j, b) = basis(&self.v, self.degrees[1], v);
        let width = self.v.len() - self.degrees[1] - 1;
        let mut sum = [0.0; 4];
        for (row, a) in a[..=self.degrees[0]].iter().enumerate() {
            for (p, b) in self.points[(i + row) * width + j..].iter().zip(&b[..=self.degrees[1]]) {
                for k in 0..4 {
                    sum[k] += a * b * p[k];
                }
            }
        }
        project(sum)
    }
}
