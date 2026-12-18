//! Curves and surfaces of solids, in the form the mesher takes. Rhino gives a
//! curve its own run of parameters; each curve here keeps the way back, so
//! that the ends of edges can be found by their parameters.

use std::f64::consts::TAU;
use std::rc::Rc;

use uniview_brep::math::{add, scale, sub, unit, Frame, Point};
use uniview_brep::{Curve, CustomSurface, NurbsCurve, NurbsSurface, Spot, Surface};

use crate::archive::{Object, Reader};

/// Curves made of curves made of curves: deeper ones are not read.
const DEPTH: usize = 8;
/// Points and knots of one curve or surface beyond this are refused.
const MOST_POLES: usize = 1 << 20;

/// How the parameter of a curve here follows from the one in the file.
#[derive(Clone)]
pub enum Map {
    /// `scale * t + shift`
    Linear(f64, f64),
    /// Piece `i` runs from the `i`-th to the next of these, here from `i` to
    /// `i + 1`.
    Steps(Vec<f64>),
}

impl Map {
    pub fn at(&self, t: f64) -> f64 {
        match self {
            Self::Linear(scale, shift) => scale * t + shift,
            Self::Steps(steps) => {
                let last = steps.len().saturating_sub(2);
                let i = steps.partition_point(|s| *s <= t).saturating_sub(1).min(last);
                let (from, to) = (steps[i], steps.get(i + 1).copied().unwrap_or(steps[i]));
                if to > from { i as f64 + (t - from) / (to - from) } else { i as f64 }
            }
        }
    }
}

/// A curve with the parameters of the file at its ends.
pub struct Converted {
    pub curve: Curve,
    pub map: Map,
    pub domain: [f64; 2],
}

/// Reads a curve of a solid. `None` for kinds that are not known.
pub fn curve(object: &Object) -> Option<Converted> {
    read_curve(object, DEPTH)
}

fn read_curve(object: &Object, depth: usize) -> Option<Converted> {
    let mut data = object.data;
    let same = Map::Linear(1.0, 0.0);
    match object.class {
        // Line
        0x4ED7_D4DB => {
            data.skip(1)?;
            let [a, b] = [point(&mut data)?, point(&mut data)?];
            let domain = interval(&mut data)?;
            let direction = scale(sub(b, a), 1.0 / (domain[1] - domain[0]));
            let curve = Curve::Line { origin: sub(a, scale(direction, domain[0])), direction };
            Some(Converted { curve, map: same, domain })
        }
        // Arc or circle
        0xCF33_BE2A => {
            data.skip(1)?;
            let [origin, x, _y, z] = [point(&mut data)?, point(&mut data)?, point(&mut data)?, point(&mut data)?];
            data.skip(4 * 8)?; // the equation of the plane
            let [radius] = data.numbers()?;
            data.skip(9 * 8)?; // three points on the circle
            let angle = interval(&mut data)?;
            let domain = interval(&mut data)?;
            (radius > 0.0 && angle[1] - angle[0] <= 7.0).then_some(())?;
            let circle = Curve::circle(Frame::new(origin, z, x), radius);
            let share = 1.0 / (domain[1] - domain[0]);
            if angle[1] - angle[0] >= TAU - 1e-9 {
                let share = share * (angle[1] - angle[0]);
                return Some(Converted { curve: circle, map: Map::Linear(share, angle[0] - share * domain[0]), domain });
            }
            // An arc as a part of its circle, so that it has ends: a surface
            // turned from it does not go round in both directions.
            let curve = Curve::Composite(vec![(circle, angle)]);
            Some(Converted { curve, map: Map::Linear(share, -share * domain[0]), domain })
        }
        // Polyline
        0x4ED7_D4E6 => {
            data.skip(1)?;
            let count = data.count(24)?;
            let points = (0..count).map(|_| point(&mut data)).collect::<Option<Vec<_>>>()?;
            let steps = data.list()?;
            (count >= 2 && steps.len() == count && steps.windows(2).all(|s| s[0] < s[1])).then_some(())?;
            let domain = [steps[0], steps[count - 1]];
            Some(Converted { curve: Curve::Polyline(points), map: Map::Steps(steps), domain })
        }
        // Curve of curves
        0x4ED7_D4E0 | 0xEF63_8317 => pieces(&mut data, depth),
        0x4ED7_D4DD | 0x5EAF_1119 | 0x76A7_09D5 => {
            let (curve, domain) = nurbs_curve(data)?;
            Some(Converted { curve: Curve::Nurbs(curve), map: same, domain })
        }
        _ => None,
    }
}

/// The data of a curve made of curves, as in an object or in solids of
/// Rhino 2.
pub fn curve_of_curves(data: &mut Reader) -> Option<Converted> {
    pieces(data, DEPTH)
}

fn pieces(data: &mut Reader, depth: usize) -> Option<Converted> {
    data.skip(1)?;
    let count = data.count(8)?;
    data.skip(8 + 48)?;
    let steps = data.list()?;
    (count > 0 && steps.len() == count + 1 && steps.windows(2).all(|s| s[0] < s[1])).then_some(())?;
    let mut pieces = Vec::with_capacity(count);
    for _ in 0..count {
        let piece = read_curve(&data.object()??, depth.checked_sub(1)?)?;
        let ends = piece.domain.map(|t| piece.map.at(t));
        pieces.push((piece.curve, ends));
    }
    let domain = [steps[0], steps[count]];
    Some(Converted { curve: Curve::Composite(pieces), map: Map::Steps(steps), domain })
}

/// Passes over a curve made of curves without reading its pieces.
pub fn skip_curve_of_curves(data: &mut Reader) -> Option<()> {
    data.skip(1)?;
    let count = data.count(8)?;
    data.skip(8 + 48)?;
    data.list()?;
    (0..count).try_for_each(|_| data.object().map(drop))
}

fn point(data: &mut Reader) -> Option<Point> {
    data.numbers()
}

/// Two parameters, the first below the second.
fn interval(data: &mut Reader) -> Option<[f64; 2]> {
    let [from, to] = data.numbers()?;
    (from < to).then_some([from, to])
}

/// Knots without the first and the last one, as Rhino writes them, made whole.
pub fn whole_knots(mut knots: Vec<f64>, order: usize, count: usize) -> Option<Vec<f64>> {
    (knots.len() == order + count - 2 && knots.windows(2).all(|k| k[0] <= k[1])).then_some(())?;
    knots.insert(0, knots[0]);
    knots.push(knots[knots.len() - 1]);
    Some(knots)
}

/// Points with their weights, as Rhino writes them: multiplied by the weight.
fn poles(data: &mut Reader, count: usize, dimension: usize, rational: bool) -> Option<(Vec<Point>, Option<Vec<f64>>)> {
    (data.count((dimension + usize::from(rational)) * 8)? == count && count <= MOST_POLES).then_some(())?;
    let mut points = Vec::with_capacity(count);
    let mut weights = Vec::with_capacity(if rational { count } else { 0 });
    for _ in 0..count {
        let mut p = [0.0; 3];
        for value in p.iter_mut().take(dimension) {
            *value = data.f64()?;
        }
        if rational {
            let weight = data.f64().filter(|w| *w > 0.0)?;
            p = scale(p, 1.0 / weight);
            weights.push(weight);
        }
        points.push(p);
    }
    Some((points, rational.then_some(weights)))
}

/// The header of a spline: dimension, whether it has weights, and the orders
/// and counts of points of each direction.
fn spline_head<const N: usize>(data: &mut Reader) -> Option<(usize, bool, [usize; N], [usize; N])> {
    data.skip(1)?;
    let dimension = data.i32().filter(|d| matches!(d, 2 | 3))? as usize;
    let rational = match data.i32()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    let mut orders = [0; N];
    for order in &mut orders {
        *order = usize::try_from(data.i32()?).ok().filter(|o| (2..=uniview_brep::MAX_DEGREE + 1).contains(o))?;
    }
    let mut counts = [0; N];
    for (count, order) in counts.iter_mut().zip(orders) {
        *count = usize::try_from(data.i32()?).ok().filter(|c| *c >= order && *c <= MOST_POLES)?;
    }
    data.skip(8 + 48)?; // two numbers kept for later, and a box
    Some((dimension, rational, orders, counts))
}

fn nurbs_curve(mut data: Reader) -> Option<(NurbsCurve, [f64; 2])> {
    let (dimension, rational, [order], [count]) = spline_head::<1>(&mut data)?;
    let knots = whole_knots(data.list()?, order, count)?;
    let domain = [knots[order - 1], knots[count]];
    let (points, weights) = poles(&mut data, count, dimension, rational)?;
    let curve = NurbsCurve::new(order - 1, knots, points, weights.as_deref()).ok()?;
    (domain[0] < domain[1]).then_some((curve, domain))
}

/// Reads a surface of a solid; the flag is set when its front is the other
/// side than Rhino's.
pub fn surface(object: &Object) -> Option<(Rc<Surface>, bool)> {
    let mut data = object.data;
    let surface = match object.class {
        0x4ED7_D4DE | 0x4760_C817 | 0xFA4F_D4B5 => nurbs_surface(&mut data)?,
        // Plane
        0x4ED7_D4DF => {
            data.skip(1)?;
            let [origin, x, _y, z] = [point(&mut data)?, point(&mut data)?, point(&mut data)?, point(&mut data)?];
            Surface::Plane(Frame::new(origin, z, x))
        }
        // Surface of revolution
        0xA162_20D3 | 0x0A84_01B6 => {
            let major = data.u8()? >> 4;
            let [from, to] = [point(&mut data)?, point(&mut data)?];
            interval(&mut data)?;
            if major >= 2 {
                interval(&mut data)?;
            }
            data.skip(48)?;
            let transposed = match data.i32()? {
                0 => false,
                1 => true,
                _ => return None,
            };
            (data.u8()? == 1).then_some(())?;
            let profile = curve(&data.object()??)?;
            let axis = unit(sub(to, from))?;
            // Turned the other way round, U and V change places.
            return Some((Rc::new(Surface::Revolution { curve: Box::new(profile.curve), origin: from, axis }), transposed));
        }
        // Sum of two curves
        0xC4CD_5359 => {
            data.skip(1)?;
            let base = point(&mut data)?;
            data.skip(48)?;
            let first = curve(&data.object()??)?;
            let second = curve(&data.object()??)?;
            Surface::Custom(Box::new(Sum { first, second, base }))
        }
        _ => return None,
    };
    Some((Rc::new(surface), false))
}

/// The data of a NURBS surface, as in an object or in solids of Rhino 2.
pub fn nurbs_surface(data: &mut Reader) -> Option<Surface> {
    let (dimension, rational, orders, counts) = spline_head::<2>(data)?;
    let knots = [whole_knots(data.list()?, orders[0], counts[0])?, whole_knots(data.list()?, orders[1], counts[1])?];
    let (points, weights) = poles(data, counts[0].checked_mul(counts[1])?, dimension, rational)?;
    Some(Surface::Nurbs(NurbsSurface::new(orders.map(|o| o - 1), knots, points, weights.as_deref()).ok()?))
}

/// `first(u) + second(v) + base`, with the parameters of the file.
struct Sum {
    first: Converted,
    second: Converted,
    base: Point,
}

impl CustomSurface for Sum {
    fn eval(&self, u: f64, v: f64) -> Spot {
        let along = |c: &Converted, t: f64| {
            let (point, slope) = c.curve.eval(c.map.at(t));
            // The slope per parameter of the file.
            let step = 1e-6 * (c.domain[1] - c.domain[0]);
            let share = (c.map.at(t + step) - c.map.at(t)) / step;
            (point, scale(slope, share))
        };
        let ((p, du), (q, dv)) = (along(&self.first, u), along(&self.second, v));
        Spot { point: add(add(p, q), self.base), du, dv }
    }

    fn range(&self) -> [[f64; 2]; 2] {
        [self.first.domain, self.second.domain]
    }

    fn closed(&self) -> [bool; 2] {
        [self.first.curve.is_closed(), self.second.curve.is_closed()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_follow_the_pieces() {
        let map = Map::Steps(vec![0.0, 2.0, 3.0]);
        assert_eq!([0.0, 1.0, 2.0, 2.5, 3.0].map(|t| map.at(t)), [0.0, 0.5, 1.0, 1.5, 2.0]);
    }
}
