//! Finds the curves a CATIA file leaves out.
//!
//! Many edges are stored only as "where these two faces meet". The document
//! then names the two surfaces and the two end points; the curve between them
//! is followed here.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_4, TAU};

use cadmpeg_ir::eval::admission::EvaluationAdmission;
use cadmpeg_ir::eval::decode::curve_point_solved;
use cadmpeg_ir::geometry::analytic::{CircleCurve, EllipseCurve, LineCurve};
use cadmpeg_ir::geometry::nurbs::{NurbsCurve, NurbsPoles3};
use cadmpeg_ir::geometry::{CurveGeometry, SolvedCurveGeometry, SolvedSurfaceGeometry};
use cadmpeg_ir::index::{ModelIndex, StandardIndex};
use cadmpeg_ir::math::Point3;
use cadmpeg_ir::topology::{Edge, EdgeCarrier, ParameterInterval};
use cadmpeg_ir::CadIr;

use crate::borders::{drawn, points, Borders};
use crate::choose::{choose, Border, Paths};
use crate::march::{handle, Node, Pair};
use crate::revolve::rebuild_turned;
use crate::sides::set_sides;
use crate::support::{along, cross, distance, dot, norm, sub, unit, Support, V3};

/// How far the end points of an edge may lie from its surfaces, in
/// millimetres. The file stores both with few digits.
pub const LOOSE: f64 = 5e-3;
/// Points per quarter turn and per cubic when a curve is judged.
const SAMPLES: usize = 4;

/// One way an edge may run.
struct Route {
    curve: SolvedCurveGeometry,
    range: [f64; 2],
}

/// Fills in what the document leaves open: turned surfaces, the curves of
/// edges, and on which side of its loops each face lies.
pub fn complete(ir: &mut CadIr) {
    let borders = Borders::new(ir);
    rebuild_turned(ir, &borders);
    for (edge, route) in solve(ir, &borders) {
        let Ok(range) = ParameterInterval::new(route.range) else { continue };
        let Some(at) = borders.curves[edge] else { continue };
        let record = &mut ir.geometry.curves[at];
        record.geometry = CurveGeometry::Solved(route.curve);
        record.parameter_range = None;
        ir.geometry.edges[edge].carrier = EdgeCarrier::Bounded(record.id.clone(), range);
    }
    set_sides(ir, &borders);
}

fn unsolved(geometry: &CurveGeometry) -> bool {
    matches!(geometry.solved(), None | Some(SolvedCurveGeometry::Unknown { .. }))
}

fn solve(ir: &CadIr, borders: &Borders) -> Vec<(usize, Route)> {
    let model = &ir.geometry;
    let shape = |edge: usize| borders.curves[edge].map(|at| &model.curves[at].geometry);
    // A curve of several edges cannot be changed for one of them.
    let mut users = vec![0; model.curves.len()];
    borders.curves.iter().flatten().for_each(|at| users[*at] += 1);
    let own: Vec<bool> = borders.curves.iter().map(|at| at.is_some_and(|at| users[at] == 1)).collect();
    let open: Vec<bool> = (0..model.edges.len())
        .map(|edge| {
            let unranged = model.edges[edge].param_range().is_none();
            own[edge] && shape(edge).is_some_and(|g| unsolved(g) || (unranged && turning(g)))
        })
        .collect();
    if !open.contains(&true) && !model.curves.iter().any(|curve| turning(&curve.geometry)) {
        return Vec::new();
    }
    let index = ModelIndex::new_model_only(ir);
    let size = extent(borders.ends.iter().flatten().flatten());
    let loose = LOOSE.max(size * 1e-6);

    let mut supports: HashMap<usize, Option<Support<'_>>> = HashMap::new();
    let mut routes: Vec<Vec<Route>> = Vec::with_capacity(model.edges.len());
    for edge in 0..model.edges.len() {
        let (true, Some(shape), Some([start, end])) = (open[edge], shape(edge), borders.ends[edge]) else {
            routes.push(Vec::new());
            continue;
        };
        let mut sides: Vec<usize> = borders.faces[edge].iter().filter_map(|face| borders.surfaces[*face]).collect();
        sides.sort_unstable();
        sides.dedup();
        for side in &sides {
            supports.entry(*side).or_insert_with(|| Support::new(&index, &model.surfaces[*side].id));
        }
        let pair = match sides[..] {
            // Both faces may lie on one surface that was cut in two.
            [only] => supports[&only].as_ref().map(|side| [side, side]),
            [first, second] => supports[&first].as_ref().zip(supports[&second].as_ref()).map(|(a, b)| [a, b]),
            _ => None,
        };
        let given = shape.solved().map(|curve| arcs(curve, start, end)).unwrap_or_default();
        routes.push(match pair {
            // Some circles of the document lie in the wrong plane.
            Some(pair) if given.is_empty() || !given.iter().all(|arc| lies_on(pair, arc, loose)) => {
                between(pair, start, end, size)
            }
            _ => given,
        });
    }

    decide(ir, &index, borders, &own, &mut routes);
    routes
        .into_iter()
        .enumerate()
        .filter_map(|(edge, mut routes)| (routes.len() == 1).then(|| (edge, routes.remove(0))))
        .collect()
}

/// A closed curve that two points cut into two arcs.
fn turning(geometry: &CurveGeometry) -> bool {
    matches!(geometry.solved(), Some(SolvedCurveGeometry::Circle(_) | SolvedCurveGeometry::Ellipse(_)))
}

fn extent<'a>(points: impl Iterator<Item = &'a V3>) -> f64 {
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    for point in points {
        for axis in 0..3 {
            low[axis] = low[axis].min(point[axis]);
            high[axis] = high[axis].max(point[axis]);
        }
    }
    let size = distance(low, high);
    if size.is_finite() { size.max(1e-3) } else { 1.0 }
}

/// The two arcs of a circle or ellipse between two of its points.
fn arcs(curve: &SolvedCurveGeometry, start: V3, end: V3) -> Vec<Route> {
    let (center, frame, radii) = match curve {
        SolvedCurveGeometry::Circle(c) => (c.center(), c.frame(), [c.radius().get(); 2]),
        SolvedCurveGeometry::Ellipse(e) => (e.center(), e.frame(), [e.major_radius().get(), e.minor_radius().get()]),
        _ => return Vec::new(),
    };
    let x: V3 = (*frame.reference().as_raw()).into();
    let y = cross((*frame.axis().as_raw()).into(), x);
    let angle = |point: V3| {
        let from = sub(point, center.get().into());
        (dot(from, y) / radii[1]).atan2(dot(from, x) / radii[0])
    };
    let (from, to) = (angle(start), angle(end));
    let closed = distance(start, end) < LOOSE;
    let ahead = if closed { TAU } else { (to - from).rem_euclid(TAU) };
    let back = if closed { TAU } else { TAU - ahead };
    let mut against = curve.clone();
    match &mut against {
        SolvedCurveGeometry::Circle(c) => c.reverse_parameterization(),
        SolvedCurveGeometry::Ellipse(e) => e.reverse_parameterization(),
        _ => {}
    }
    vec![
        Route { curve: curve.clone(), range: [from, from + ahead] },
        Route { curve: against, range: [-from, back - from] },
    ]
}

/// The ways from `start` to `end` along the line where two surfaces meet.
fn between(supports: [&Support<'_>; 2], start: V3, end: V3, size: f64) -> Vec<Route> {
    let loose = LOOSE.max(size * 1e-6);
    if !near(supports, start, loose) || !near(supports, end, loose) {
        return Vec::new();
    }
    let fit = (size * 2e-6).clamp(1e-6, 1e-2);
    if let Some(line) = straight(supports, start, end, loose) {
        return vec![line];
    }
    if let Some(arcs) = ring(supports, start, end, loose).or_else(|| mitre(supports, start, end, loose)) {
        return arcs;
    }
    let pair = Pair { supports, exact: fit * 0.1, fit, reach: size * 1.5 };
    let settle = |point: V3| {
        supports.iter().for_each(|s| s.restart());
        pair.settle(point).filter(|n| distance(n.at, point) <= loose * 3.0)
    };
    let (from, to) = (settle(start), settle(end));
    // The surfaces may touch at one end. Then the line comes from the other.
    let against = from.is_none();
    let (Some(first), last, goal) = (if against { (to, from, start) } else { (from, to, end) }) else {
        return Vec::new();
    };
    let mut sides = [1.0, -1.0];
    if dot(sub(goal, first.at), first.way) < 0.0 {
        sides.reverse();
    }
    sides
        .into_iter()
        .filter_map(|side| {
            supports.iter().for_each(|s| s.restart());
            let mut nodes = pair.follow(&first, last.map_or(goal, |n| n.at), last.map(|n| n.way), side)?;
            if against {
                nodes.reverse();
                nodes.iter_mut().for_each(|node| node.way = node.way.map(|v| -v));
            }
            cubics(&nodes)
        })
        .collect()
}

fn lies_on(supports: [&Support<'_>; 2], route: &Route, loose: f64) -> bool {
    sampled(route).is_some_and(|points| points.into_iter().all(|point| near(supports, point, loose)))
}

fn near(supports: [&Support<'_>; 2], point: V3, limit: f64) -> bool {
    supports.iter().all(|s| {
        s.restart();
        s.off(point).is_some_and(|off| off <= limit)
    })
}

/// The straight line between two points, if it lies on both surfaces. Also
/// right where the surfaces only touch, as a flat face and its rounding do.
fn straight(supports: [&Support<'_>; 2], start: V3, end: V3, loose: f64) -> Option<Route> {
    let length = distance(start, end);
    let way = unit(sub(end, start)).filter(|_| length > loose)?;
    let on = (1..8).all(|k| {
        let point = along(start, way, length * f64::from(k) / 8.0);
        supports.iter().all(|s| s.off(point).is_some_and(|off| off <= loose))
    });
    let line = LineCurve::try_new(start.into(), way.into()).ok()?;
    on.then(|| Route { curve: SolvedCurveGeometry::Line(line), range: [0.0, length] })
}

/// The two arcs around an axis of the surfaces, if that circle lies on both.
/// Also right where both are the same surface, cut in two.
fn ring(supports: [&Support<'_>; 2], start: V3, end: V3, loose: f64) -> Option<Vec<Route>> {
    let (origin, axis) = supports[0].axis().or_else(|| supports[1].axis())?;
    let height = |point: V3| dot(sub(point, origin), axis);
    let level = (height(start) + height(end)) / 2.0;
    let center = along(origin, axis, level);
    let (from, to) = (sub(start, center), sub(end, center));
    let radius = (norm(from) + norm(to)) / 2.0;
    if (height(start) - level).abs() > loose || (norm(from) - radius).abs() > loose || radius <= loose {
        return None;
    }
    let x = unit(along(from, axis, -dot(from, axis)))?;
    let y = cross(axis, x);
    let on = (0..8).all(|k| {
        let (sin, cos) = (TAU * f64::from(k) / 8.0).sin_cos();
        let point = along(along(center, x, radius * cos), y, radius * sin);
        supports.iter().all(|s| s.off(point).is_some_and(|off| off <= loose))
    });
    let circle = CircleCurve::try_new(center.into(), axis.into(), x.into(), radius).ok()?;
    on.then(|| arcs(&SolvedCurveGeometry::Circle(circle), start, end))
}

/// The arcs where two cylinders of one radius meet whose axes cross. The
/// cylinders meet in two ellipses, and touch where these cross each other,
/// so the line cannot be followed there.
fn mitre(supports: [&Support<'_>; 2], start: V3, end: V3, loose: f64) -> Option<Vec<Route>> {
    let ((from, first, radius), (other, second, same)) = (supports[0].cylinder()?, supports[1].cylinder()?);
    let across = unit(cross(first, second))?;
    let away = sub(other, from);
    if (radius - same).abs() > loose || dot(away, across).abs() > loose {
        return None;
    }
    // Where the axes cross.
    let cosine = dot(first, second);
    let square = 1.0 - cosine * cosine;
    if square < 1e-4 {
        return None;
    }
    let center = along(from, first, (dot(away, first) - cosine * dot(away, second)) / square);
    let mut routes = Vec::new();
    for side in [1.0, -1.0] {
        let Some(long) = unit(along(first, second, side)) else { continue };
        let normal = cross(long, across);
        if [start, end].iter().any(|point| dot(sub(*point, center), normal).abs() > loose) {
            continue;
        }
        let reach = radius / (1.0 - dot(long, first).powi(2)).sqrt();
        if let Ok(ellipse) = EllipseCurve::try_new(center.into(), normal.into(), long.into(), reach, radius) {
            routes.extend(arcs(&SolvedCurveGeometry::Ellipse(ellipse), start, end));
        }
    }
    (!routes.is_empty()).then_some(routes)
}

/// The cubics through `nodes` as one curve, in proportion to its length.
fn cubics(nodes: &[Node]) -> Option<Route> {
    let mut poles = vec![nodes.first()?.at];
    let mut knots = vec![0.0; 4];
    let mut length = 0.0;
    for pair in nodes.windows(2) {
        let pull = handle(&pair[0], &pair[1]);
        poles.push(along(pair[0].at, pair[0].way, pull));
        poles.push(along(pair[1].at, pair[1].way, -pull));
        poles.push(pair[1].at);
        length += 3.0 * pull;
        knots.extend([length; 3]);
    }
    knots.push(length);
    let poles = poles.into_iter().map(Point3::from).collect();
    let curve = NurbsCurve::new(3, knots, NurbsPoles3::from_lanes(poles, None).ok()?, false).ok()?;
    Some(Route { curve: SolvedCurveGeometry::Nurbs(curve), range: [0.0, length] })
}

/// Leaves one route for an edge with two, where its faces allow only one.
///
/// Some arcs have the wrong one of their two halves in the document. They are
/// opened again when a face they bound has no good boundary.
fn decide(ir: &CadIr, index: &ModelIndex<'_>, borders: &Borders, own: &[bool], routes: &mut [Vec<Route>]) {
    let model = &ir.geometry;
    // The arcs the document gives, as the first of two routes.
    let given: Vec<Option<[Route; 2]>> = model
        .edges
        .iter()
        .zip(&borders.ends)
        .zip(own)
        .map(|((edge, ends), own)| halves(index, edge, ends.filter(|_| *own)?))
        .collect();
    let mut paths: Vec<Paths> = vec![Vec::new(); model.edges.len()];
    let mut sheets = Vec::new();
    for (loops, surface) in borders.loops.iter().zip(&borders.surfaces) {
        let Some(surface) = surface.and_then(|at| model.surfaces[at].geometry.solved()) else { continue };
        let open = loops.iter().flatten().any(|(edge, _)| routes[*edge].len() > 1);
        // Free-form faces take long to look at, and the face on the other side
        // of an arc tells as much about it.
        let simple = !matches!(surface, SolvedSurfaceGeometry::Nurbs(_));
        if !open && !(simple && loops.iter().flatten().any(|(edge, _)| given[*edge].is_some())) {
            continue;
        }
        for (edge, _) in loops.iter().flatten() {
            if paths[*edge].is_empty() {
                if let Some([route, _]) = &given[*edge] {
                    paths[*edge].extend(sampled(route));
                } else if routes[*edge].is_empty() {
                    paths[*edge].extend(drawn(index, &model.edges[*edge], borders.ends[*edge], 4 * SAMPLES));
                } else {
                    routes[*edge].retain(|route| sampled(route).is_some());
                    paths[*edge].extend(routes[*edge].iter().filter_map(sampled));
                }
            }
        }
        sheets.push(Border { surface, loops });
    }
    let mut firm = vec![false; paths.len()];
    let (mut kept, mut poor) = choose(&sheets, &paths, &firm);
    let doubtful = |poor: &[bool]| -> Vec<usize> {
        let sheets = sheets.iter().zip(poor).filter(|(_, poor)| **poor);
        sheets.flat_map(|(sheet, _)| sheet.loops.iter().flatten()).map(|(edge, _)| *edge).collect()
    };
    for edge in doubtful(&poor) {
        if let (Some([_, other]), [_]) = (&given[edge], &paths[edge][..]) {
            paths[edge].extend(sampled(other));
            firm[edge] = true;
        }
    }
    if firm.contains(&true) {
        (kept, poor) = choose(&sheets, &paths, &firm);
    }
    // A line that was followed to a face it does not suit is the wrong one.
    for edge in doubtful(&poor) {
        routes[edge].retain(|route| !matches!(route.curve, SolvedCurveGeometry::Nurbs(_)));
    }
    for (edge, given) in given.into_iter().enumerate() {
        let keep = &kept[edge];
        match given {
            // Only a clear case against what the document says changes it.
            Some([_, other]) => {
                if keep[..] == [false, true] {
                    routes[edge] = vec![other];
                }
            }
            None if routes[edge].len() == keep.len() => {
                let mut keep = keep.iter();
                routes[edge].retain(|_| keep.next() == Some(&true));
            }
            None => {}
        }
    }
}

/// An arc as the document gives it, and the rest of its circle or ellipse.
fn halves(index: &ModelIndex<'_>, edge: &Edge, [start, end]: [V3; 2]) -> Option<[Route; 2]> {
    let range = edge.param_range()?.get();
    let geometry = &index.curves(edge.curve()?.as_str(), StandardIndex)?.geometry;
    if !turning(geometry) || distance(start, end) < LOOSE {
        return None;
    }
    let given = Route { curve: geometry.solved()?.clone(), range };
    let middle = |route: &Route| points(2, route.range, |t| at(&route.curve, t)).map(|p| p[1]);
    let here = middle(&given)?;
    let other = arcs(&given.curve, start, end)
        .into_iter()
        .filter_map(|route| Some((distance(middle(&route)?, here), route)))
        .max_by(|a, b| a.0.total_cmp(&b.0))?
        .1;
    Some([given, other])
}

/// Points along a route.
fn sampled(route: &Route) -> Option<Vec<V3>> {
    let count = match &route.curve {
        SolvedCurveGeometry::Nurbs(curve) => curve.pole_count() / 3 * SAMPLES,
        SolvedCurveGeometry::Line(_) => 1,
        _ => around(route.range),
    };
    points(count, route.range, |t| at(&route.curve, t))
}

/// Number of samples along an arc.
fn around(range: [f64; 2]) -> usize {
    ((range[1] - range[0]) / FRAC_PI_4 * SAMPLES as f64 / 2.0).ceil().clamp(2.0, 64.0) as usize
}

fn at(curve: &SolvedCurveGeometry, t: f64) -> Option<V3> {
    curve_point_solved(EvaluationAdmission::Standard, curve, t).ok().map(|p| p.get().into())
}
