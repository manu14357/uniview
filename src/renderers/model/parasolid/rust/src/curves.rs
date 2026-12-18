//! The curves of the nodes, in millimetres.

use uniview_brep::math::{distance, scale, Frame, Point};
use uniview_brep::{Curve, NurbsCurve, Surface};

use crate::crossing::{is_coarse, Crossing};
use crate::layout::Name;
use crate::nodes::{kind, Node};
use crate::source::UNKNOWN;
use crate::surfaces::{self, Stock};

pub const METRE: f64 = 1000.0;
/// Curves and surfaces are made from others no deeper than this.
pub const DEEPEST: u8 = 12;

pub fn millimetres(p: Point) -> Point {
    scale(p, METRE)
}

pub fn is_known(value: f64) -> bool {
    value.is_finite() && value != UNKNOWN
}

/// A curve as a node describes it.
pub struct Found {
    pub curve: Curve,
    /// The edge or fin that uses it runs the other way.
    pub reversed: bool,
    /// The only part of the curve that is meant.
    pub part: Option<[f64; 2]>,
}

/// The curve of a node, or `None` for a kind that cannot be drawn.
pub fn curve(node: Node, stock: &mut Stock, deep: u8) -> Option<Found> {
    let deep = deep.checked_sub(1)?;
    let reversed = node.letter(Name::Sense) == b'-';
    let whole = |curve| Some(Found { curve, reversed, part: None });
    match node.kind() {
        kind::LINE => whole(Curve::Line {
            origin: millimetres(node.vector(Name::Position)),
            direction: millimetres(node.vector(Name::Direction)),
        }),
        kind::CIRCLE => whole(Curve::circle(frame(node, Name::Centre, Name::Normal), node.number(Name::Radius) * METRE)),
        kind::ELLIPSE => whole(Curve::Ellipse {
            frame: frame(node, Name::Centre, Name::Normal),
            a: node.number(Name::Major) * METRE,
            b: node.number(Name::Minor) * METRE,
        }),
        kind::B_CURVE => whole(Curve::Nurbs(spline(node, 3)?)),
        kind::INTERSECTION => whole(Curve::Nurbs(NurbsCurve::through(&crossing(node, stock, deep)?).ok()?)),
        kind::POLYLINE => {
            let points = node.follow(Name::Data)?.follow_to(Name::Position, kind::VECTORS)?.list(Name::Values);
            let points: Vec<Point> = points.as_chunks().0.iter().map(|p| millimetres(*p)).collect();
            (points.len() > 1).then(|| whole(Curve::Polyline(points)))?
        }
        kind::TRIMMED => {
            let basis = curve(node.follow(Name::Basis)?, stock, deep)?;
            let ends = [Name::From, Name::To].map(|name| node.number(name));
            let points = [Name::FromPoint, Name::ToPoint].map(|name| millimetres(node.vector(name)));
            // A closed curve starts again where it ends.
            let round = basis.curve.range().filter(|_| basis.curve.is_closed());
            let inside = |t: f64| match round {
                Some([from, to]) if t < from || t > to => from + (t - from).rem_euclid(to - from),
                _ => t,
            };
            let fits = |i: usize| distance(basis.curve.point(inside(ends[i])), points[i]) < 0.01;
            let mut part = ends;
            if !(fits(0) && fits(1)) {
                // A row of points has its own parameters.
                part = points.map(|p| basis.curve.parameter(p));
                let way = if ends[0] < ends[1] { 1.0 } else { -1.0 };
                if let Some([from, to]) = round.filter(|_| (part[1] - part[0]) * way <= 0.0) {
                    part[1] += (to - from) * way;
                }
            }
            // It runs from the first point to the second, whatever its sense.
            Some(Found { curve: basis.curve, reversed: false, part: Some(part) })
        }
        kind::SURFACE_CURVE => {
            let on = node.follow(Name::Surface)?;
            let (surface, _) = stock.surface(on, deep)?;
            let mut flat = plane_spline(node.follow_to(Name::BCurve, kind::B_CURVE)?, surfaces::units(&surface))?;
            if let Surface::Revolution { .. } = *surface {
                flat.turned = true;
            }
            whole(Curve::OnSurface { surface, curve: Box::new(Curve::Nurbs(flat.curve()?)) })
        }
        _ => None,
    }
}

pub fn frame(node: Node, origin: Name, axis: Name) -> Frame {
    Frame::new(millimetres(node.vector(origin)), node.vector(axis), node.vector(Name::XAxis))
}

fn crossing(node: Node, stock: &mut Stock, deep: u8) -> Option<Vec<Point>> {
    let points = chart(node)?;
    let error = node.follow(Name::Chart)?.number(Name::ChordError) * METRE;
    if !is_known(error) || !(0..points.len() - 1).any(|i| is_coarse(&points, i, error)) {
        return Some(points);
    }
    let sides = node.list(Name::Surface).first_chunk::<2>()?.map(|side| node.other(side as u32).and_then(|side| stock.simple_surface(side, deep)));
    let [Some((first, _)), Some((second, _))] = sides else { return Some(points) };
    Some(Crossing::new([&first, &second]).refine(&points, error))
}

/// The points an intersection of two surfaces was found to go through.
fn chart(node: Node) -> Option<Vec<Point>> {
    let points = |name| node.follow(name).map_or(&[][..], |part| part.list(Name::Points));
    let place = |p: &[f64; 3]| p.iter().all(|c| is_known(*c)).then(|| millimetres(*p));
    let mut row: Vec<Point> = points(Name::Chart).as_chunks().0.iter().filter_map(place).collect();
    // Where the surfaces touch, the curve ends at a point of its own.
    let is_touch = |name| node.follow(name).is_some_and(|limit| limit.letter(Name::Type) == b'T');
    let end = |name| points(name).first_chunk().and_then(place).filter(|_| is_touch(name));
    if let Some(start) = end(Name::Start).filter(|p| Some(p) != row.first()) {
        row.insert(0, start);
    }
    if let Some(end) = end(Name::End).filter(|p| Some(p) != row.last()) {
        row.push(end);
    }
    row.dedup_by(|a, b| distance(*a, *b) < 1e-9);
    (row.len() > 1).then_some(row)
}

/// A list of knots, each as often as it counts.
pub fn knots(values: Option<Node>, counts: Option<Node>, count: usize, total: usize) -> Option<Vec<f64>> {
    let (values, counts) = (values?.list(Name::Knots), counts?.list(Name::Mults));
    let (values, counts) = (values.get(..count)?, counts.get(..count)?);
    let mut all = Vec::with_capacity(total.min(1 << 20));
    for (value, times) in values.iter().zip(counts) {
        let times = *times as usize;
        if times + all.len() > total {
            return None;
        }
        all.resize(all.len() + times, *value);
    }
    (all.len() == total).then_some(all)
}

struct Poles {
    degree: usize,
    knots: Vec<f64>,
    points: Vec<Point>,
    weights: Option<Vec<f64>>,
}

/// Poles of `size` numbers and, if they have one, their weight, by which the
/// others are multiplied.
pub fn poles(list: &[f64], count: usize, dimension: usize, size: usize, by: [f64; 3]) -> Option<(Vec<Point>, Option<Vec<f64>>)> {
    let list = list.get(..count.checked_mul(dimension)?)?;
    let is_weighted = dimension == size + 1;
    if dimension != size && !is_weighted {
        return None;
    }
    let mut points = Vec::with_capacity(count);
    let mut weights = Vec::with_capacity(if is_weighted { count } else { 0 });
    for pole in list.chunks_exact(dimension) {
        let weight = if is_weighted { pole[size] } else { 1.0 };
        if weight <= 0.0 {
            return None;
        }
        let mut point = [0.0; 3];
        for k in 0..size {
            point[k] = pole[k] / weight * by[k];
        }
        points.push(point);
        if is_weighted {
            weights.push(weight);
        }
    }
    Some((points, is_weighted.then_some(weights)))
}

fn read_poles(node: Node, size: usize, by: [f64; 3]) -> Option<Poles> {
    let data = node.follow_to(Name::Nurbs, kind::NURBS_CURVE)?;
    let (degree, count) = (data.whole(Name::Degree), data.whole(Name::Vertices));
    let list = data.follow(Name::Poles)?.list(Name::PoleValues);
    let (points, weights) = poles(list, count, data.whole(Name::Dimension), size, by)?;
    let knots = knots(data.follow(Name::Knots), data.follow(Name::Mult), data.whole(Name::KnotCount), count.checked_add(degree)? + 1)?;
    Some(Poles { degree, knots, points, weights })
}

fn spline(node: Node, size: usize) -> Option<NurbsCurve> {
    let poles = read_poles(node, size, [METRE; 3])?;
    NurbsCurve::new(poles.degree, poles.knots, poles.points, poles.weights.as_deref()).ok()
}

/// A curve in the parameters of a surface.
struct Flat {
    poles: Poles,
    /// The surface has its U and V the other way round here.
    turned: bool,
}

impl Flat {
    fn curve(mut self) -> Option<NurbsCurve> {
        if self.turned {
            self.poles.points.iter_mut().for_each(|p| p.swap(0, 1));
        }
        NurbsCurve::new(self.poles.degree, self.poles.knots, self.poles.points, self.poles.weights.as_deref()).ok()
    }
}

fn plane_spline(node: Node, [u, v]: [f64; 2]) -> Option<Flat> {
    Some(Flat { poles: read_poles(node, 2, [u, v, 1.0])?, turned: false })
}
