//! Solids whose edges have only their end points, as CATIA files have them.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use cadmpeg_ir::geometry::analytic::{
    CircleCurve, ConeSurface, CylinderSurface, PlaneSurface, SphereSurface, TorusSurface,
};
use cadmpeg_ir::geometry::nurbs::{NurbsCurve, NurbsPoles3};
use cadmpeg_ir::geometry::{
    Curve, CurveGeometry, SolvedCurveGeometry, SolvedSurfaceGeometry, Surface, SurfaceGeometry,
};
use cadmpeg_ir::ids::{CoedgeId, CurveId, EdgeId, FaceId, LoopId, PointId, ShellId, SurfaceId, VertexId};
use cadmpeg_ir::math::{Point3, Vector3};
use cadmpeg_ir::topology::{
    Coedge, Edge, EdgeCarrier, EdgeEnds, Face, FaceLoops, Loop, LoopBoundary, LoopRing, Point, Sense, Vertex,
};
use cadmpeg_ir::units::FinitePoint3;
use cadmpeg_ir::CadIr;
use cadmpeg_tessellate::{Options, Tessellator};

use crate::support::{cross, dot, norm, sub, unit, V3};
use crate::trace::complete;

const X: V3 = [1.0, 0.0, 0.0];
const Y: V3 = [0.0, 1.0, 0.0];
const Z: V3 = [0.0, 0.0, 1.0];

fn id<T>(kind: &str, number: usize, mint: impl Fn(String) -> Option<T>) -> T {
    mint(format!("test:model:{kind}#{number}")).unwrap()
}

macro_rules! id {
    ($kind:ident, $name:literal, $number:expr) => {
        id($name, $number, |text| $kind::mint(text).ok())
    };
}

/// A document, with places in it instead of ids.
struct Part(CadIr);

impl Part {
    fn new() -> Self {
        Self(CadIr::empty())
    }

    fn vertex(&mut self, at: V3) -> usize {
        let model = &mut self.0.geometry;
        let number = model.vertices.len();
        let place = FinitePoint3::new(Point3::from(at)).unwrap();
        model.points.push(Point::new(id!(PointId, "point", number), place, None));
        let point = id!(PointId, "point", number);
        model.vertices.push(Vertex { id: id!(VertexId, "vertex", number), point, tolerance: None });
        number
    }

    fn surface(&mut self, geometry: SolvedSurfaceGeometry) -> usize {
        let model = &mut self.0.geometry;
        let number = model.surfaces.len();
        let geometry = SurfaceGeometry::Solved(geometry);
        model.surfaces.push(Surface { id: id!(SurfaceId, "surface", number), geometry, source_object: None });
        number
    }

    /// An edge whose curve the document does not know.
    fn edge(&mut self, ends: [usize; 2]) -> usize {
        self.given(SolvedCurveGeometry::Unknown { record: None }, [0.0, 1.0], ends)
    }

    fn given(&mut self, curve: SolvedCurveGeometry, range: [f64; 2], ends: [usize; 2]) -> usize {
        let model = &mut self.0.geometry;
        let number = model.edges.len();
        model.curves.push(Curve {
            id: id!(CurveId, "curve", number),
            geometry: CurveGeometry::Solved(curve),
            parameter_range: None,
            source_object: None,
        });
        model.edges.push(Edge {
            id: id!(EdgeId, "edge", number),
            carrier: EdgeCarrier::new(Some(id!(CurveId, "curve", number)), Some(range)).unwrap(),
            ends: Some(EdgeEnds::new(id!(VertexId, "vertex", ends[0]), id!(VertexId, "vertex", ends[1]))),
            tolerance: None,
        });
        number
    }

    /// Each loop lists its edges, from the end where they are entered.
    fn face(&mut self, surface: usize, sense: Sense, loops: &[&[(usize, Sense)]]) {
        let model = &mut self.0.geometry;
        let face = id!(FaceId, "face", model.faces.len());
        let mut own = Vec::new();
        for ring in loops {
            let owner = id!(LoopId, "loop", model.loops.len());
            let mut uses = Vec::new();
            for (edge, sense) in *ring {
                let coedge = id!(CoedgeId, "coedge", model.coedges.len());
                uses.push(coedge.clone());
                model.coedges.push(Coedge {
                    id: coedge.clone(),
                    owner_loop: owner.clone(),
                    edge: id!(EdgeId, "edge", *edge),
                    radial_next: coedge,
                    sense: *sense,
                    pcurves: Vec::new(),
                    use_curve: None,
                });
            }
            let boundary = LoopBoundary::Ring(LoopRing::new(uses, Vec::new()).unwrap());
            model.loops.push(Loop { id: owner.clone(), face: face.clone(), boundary });
            own.push(owner);
        }
        model.faces.push(Face {
            id: face,
            shell: id!(ShellId, "shell", 0),
            surface: id!(SurfaceId, "surface", surface),
            sense,
            loops: FaceLoops::unspecified(own),
            name: None,
            color: None,
            tolerance: None,
        });
    }

    fn solved(&self, edge: usize) -> bool {
        !matches!(self.0.geometry.curves[edge].geometry.solved(), None | Some(SolvedCurveGeometry::Unknown { .. }))
    }

    /// Triangles of every face.
    fn triangles(&self) -> Vec<[V3; 3]> {
        let options = Options { chord: 0.002, angle: 0.1, ..Options::default() };
        let mut tessellator = Tessellator::new(&self.0, options);
        let ids: Vec<_> = self.0.geometry.faces.iter().map(|face| &face.id).collect();
        let meshes = tessellator.faces(&ids);
        let mut triangles = Vec::new();
        for mesh in meshes {
            let mesh = mesh.unwrap();
            triangles.extend(mesh.triangles.iter().map(|corners| corners.map(|at| V3::from(mesh.positions[at]))));
        }
        triangles
    }

    fn area(&self) -> f64 {
        self.triangles().iter().map(|[a, b, c]| norm(cross(sub(*b, *a), sub(*c, *a))) / 2.0).sum()
    }

    /// Volume of a part that must be closed.
    fn volume(&self) -> f64 {
        let triangles = self.triangles();
        let key = |point: V3| point.map(|v| (v * 1e6).round() as i64);
        let mut edges: HashMap<[[i64; 3]; 2], i32> = HashMap::new();
        for corners in &triangles {
            for at in 0..3 {
                let (a, b) = (key(corners[at]), key(corners[(at + 1) % 3]));
                *edges.entry([a.min(b), a.max(b)]).or_default() += if a < b { 1 } else { -1 };
            }
        }
        assert!(edges.values().all(|count| *count == 0), "the part has gaps");
        triangles.iter().map(|[a, b, c]| dot(*a, cross(*b, *c)) / 6.0).sum::<f64>().abs()
    }
}

const ON: Sense = Sense::Forward;
const BACK: Sense = Sense::Reversed;

fn plane(origin: V3, normal: V3) -> SolvedSurfaceGeometry {
    let normal = unit(normal).unwrap();
    let side = if normal[0].abs() < 0.9 { X } else { Y };
    let along = unit(cross(normal, side)).unwrap();
    SolvedSurfaceGeometry::Plane(PlaneSurface::try_new(origin.into(), normal.into(), along.into()).unwrap())
}

fn cylinder(origin: V3, axis: V3, reference: V3, radius: f64) -> SolvedSurfaceGeometry {
    let surface = CylinderSurface::try_new(origin.into(), axis.into(), reference.into(), radius).unwrap();
    SolvedSurfaceGeometry::Cylinder(surface)
}

fn close(found: f64, expected: f64) {
    assert!((found - expected).abs() < 2e-3 * expected, "{found} instead of {expected}");
}

/// A round bar along z, cut in two halves, between two surfaces that meet it
/// at `low` and `high`: the heights over its points at `radius` and -`radius`
/// on x. Returns the edges at its two ends.
fn bar(part: &mut Part, radius: f64, low: [f64; 2], high: [f64; 2]) -> [[usize; 2]; 2] {
    let side = part.surface(cylinder([0.0; 3], Z, X, radius));
    let [a, b, c, d] = [[radius, low[0]], [-radius, low[1]], [radius, high[0]], [-radius, high[1]]]
        .map(|[x, z]| part.vertex([x, 0.0, z]));
    let (first, second) = (part.edge([a, c]), part.edge([b, d]));
    let ends = [[a, b], [c, d]].map(|ends| [part.edge(ends), part.edge(ends)]);
    let [[low_a, low_b], [high_a, high_b]] = ends;
    part.face(side, ON, &[&[(low_a, ON), (second, ON), (high_a, BACK), (first, BACK)]]);
    part.face(side, ON, &[&[(low_b, BACK), (first, ON), (high_b, ON), (second, BACK)]]);
    ends
}

#[test]
fn a_bar_cut_at_an_angle_gets_its_ellipse() {
    let mut part = Part::new();
    let [low, high] = bar(&mut part, 2.0, [0.0, 0.0], [6.0, 4.0]);
    let floor = part.surface(plane([0.0; 3], Z));
    let roof = part.surface(plane([0.0, 0.0, 5.0], [-0.5, 0.0, 1.0]));
    part.face(floor, ON, &[&[(low[0], BACK), (low[1], ON)]]);
    part.face(roof, ON, &[&[(high[0], ON), (high[1], BACK)]]);
    complete(&mut part.0);
    close(part.volume(), PI * 4.0 * 5.0);
}

/// A bar of radius 1 up to a height of 6, on a lying cylinder of radius 3
/// whose axis passes it at the distance `beside`.
fn bar_on_cylinder(beside: f64) {
    let mut part = Part::new();
    let height = |x: f64| (9.0 - (x + beside).powi(2)).sqrt();
    let [low, high] = bar(&mut part, 1.0, [height(1.0), height(-1.0)], [6.0, 6.0]);
    let base = part.surface(cylinder([-beside, 0.0, 0.0], Y, X, 3.0));
    let roof = part.surface(plane([0.0, 0.0, 6.0], Z));
    part.face(base, ON, &[&[(low[0], BACK), (low[1], ON)]]);
    part.face(roof, ON, &[&[(high[0], ON), (high[1], BACK)]]);
    complete(&mut part.0);
    let steps = 20_000;
    let expected: f64 = (0..steps)
        .map(|k| -1.0 + (f64::from(k) + 0.5) * 2.0 / f64::from(steps))
        .map(|x| 2.0 * (1.0 - x * x).sqrt() * (6.0 - height(x)) * 2.0 / f64::from(steps))
        .sum();
    close(part.volume(), expected);
}

#[test]
fn a_bar_on_a_larger_cylinder_gets_the_line_where_they_meet() {
    bar_on_cylinder(0.0);
    bar_on_cylinder(1.5);
}

#[test]
fn the_line_may_end_where_the_cylinders_touch() {
    bar_on_cylinder(2.0);
}

#[test]
fn two_bars_of_one_radius_meet_in_a_mitre() {
    let mut part = Part::new();
    let upright = part.surface(cylinder([0.0; 3], Z, X, 2.0));
    let lying = part.surface(cylinder([0.0; 3], Y, X, 2.0));
    // The bars are cut in two where the cylinders touch, so the line between
    // them starts and ends at a point where it has no direction.
    let [a, b] = [2.0, -2.0].map(|x| part.vertex([x, 0.0, 0.0]));
    let [c, d] = [2.0, -2.0].map(|x| part.vertex([x, 0.0, 7.0]));
    let [e, f] = [2.0, -2.0].map(|x| part.vertex([x, 5.0, 0.0]));
    let [joint_a, joint_b] = [(); 2].map(|()| part.edge([a, b]));
    // One given half at each end says on which side the first joint lies.
    let half = |center: V3, axis: V3| {
        let circle = CircleCurve::try_new(center.into(), axis.into(), X.into(), 2.0).unwrap();
        SolvedCurveGeometry::Circle(circle)
    };
    let roof_a = part.given(half([0.0, 0.0, 7.0], Z), [0.0, PI], [c, d]);
    let wall_a = part.given(half([0.0, 5.0, 0.0], [0.0, -1.0, 0.0]), [0.0, PI], [e, f]);
    let (roof_b, wall_b) = (part.edge([c, d]), part.edge([e, f]));
    let [up, up_too, out, out_too] = [[a, c], [b, d], [a, e], [b, f]].map(|ends| part.edge(ends));
    part.face(upright, ON, &[&[(joint_a, ON), (up_too, ON), (roof_a, BACK), (up, BACK)]]);
    part.face(upright, ON, &[&[(joint_b, BACK), (up, ON), (roof_b, ON), (up_too, BACK)]]);
    part.face(lying, ON, &[&[(joint_a, BACK), (out, ON), (wall_a, ON), (out_too, BACK)]]);
    part.face(lying, ON, &[&[(joint_b, ON), (out_too, ON), (wall_b, BACK), (out, BACK)]]);
    let roof = part.surface(plane([0.0, 0.0, 7.0], Z));
    let wall = part.surface(plane([0.0, 5.0, 0.0], Y));
    part.face(roof, ON, &[&[(roof_a, ON), (roof_b, BACK)]]);
    part.face(wall, ON, &[&[(wall_a, BACK), (wall_b, ON)]]);
    complete(&mut part.0);
    close(part.volume(), PI * 4.0 * 12.0);
}

#[test]
fn surfaces_that_almost_touch_are_left_alone() {
    let mut part = Part::new();
    let balls = [0.0, 1e-3].map(|x| {
        let ball = SphereSurface::try_new(Point3::new(x, 0.0, 0.0), Vector3::from(Z), Vector3::from(X), 3.0).unwrap();
        part.surface(SolvedSurfaceGeometry::Sphere(ball))
    });
    let [a, b] = [[0.0, 3.0, 0.0], [0.0, 0.0, 3.0]].map(|at| part.vertex(at));
    let [first, second] = [(); 2].map(|()| part.edge([a, b]));
    for ball in balls {
        part.face(ball, ON, &[&[(first, ON), (second, BACK)]]);
    }
    complete(&mut part.0);
    assert!(!part.solved(first) && !part.solved(second));
}

/// A round bar with a flat at y = 3 and, if wanted, a hole along it. Its arcs
/// turn by more than 180 degrees.
fn flattened(hole: bool, arcs: impl Fn(&mut Part, f64, [usize; 2]) -> usize) -> Part {
    let mut part = Part::new();
    let side = part.surface(cylinder([0.0; 3], Z, X, 5.0));
    let flat = part.surface(plane([0.0, 3.0, 0.0], Y));
    let inner = part.surface(cylinder([0.0; 3], Z, X, 1.0));
    let mut floors = Vec::new();
    for z in [0.0, 2.0] {
        let corners = [4.0, -4.0].map(|x| part.vertex([x, 3.0, z]));
        let holes = [1.0, -1.0].map(|x| part.vertex([x, 0.0, z]));
        let arc = arcs(&mut part, z, corners);
        let chord = part.edge(corners);
        let rings = [part.edge(holes), part.edge(holes)];
        floors.push((corners, holes, arc, chord, rings));
    }
    let [(low, low_hole, low_arc, low_chord, low_rings), (high, high_hole, high_arc, high_chord, high_rings)] =
        floors[..]
    else {
        unreachable!()
    };
    let ups = [0, 1].map(|at| part.edge([low[at], high[at]]));
    part.face(side, ON, &[&[(low_arc, ON), (ups[1], ON), (high_arc, BACK), (ups[0], BACK)]]);
    part.face(flat, ON, &[&[(low_chord, BACK), (ups[0], ON), (high_chord, ON), (ups[1], BACK)]]);
    let inner_ups = [0, 1].map(|at| part.edge([low_hole[at], high_hole[at]]));
    if hole {
        let [(a, b), (c, d)] = [(low_rings[0], low_rings[1]), (high_rings[0], high_rings[1])];
        part.face(inner, ON, &[&[(a, ON), (inner_ups[1], ON), (c, BACK), (inner_ups[0], BACK)]]);
        part.face(inner, ON, &[&[(b, BACK), (inner_ups[0], ON), (d, ON), (inner_ups[1], BACK)]]);
    }
    for (z, arc, chord, rings, way) in
        [(0.0, low_arc, low_chord, low_rings, [BACK, ON]), (2.0, high_arc, high_chord, high_rings, [ON, BACK])]
    {
        let floor = part.surface(plane([0.0, 0.0, z], Z));
        let outer = [(arc, way[0]), (chord, way[1])];
        let ring = [(rings[0], way[0]), (rings[1], way[1])];
        if hole {
            part.face(floor, ON, &[&outer, &ring]);
        } else {
            part.face(floor, ON, &[&outer]);
        }
    }
    part
}

/// Area of a circle of radius 5 without the part beyond 3 from its centre.
fn flattened_area() -> f64 {
    25.0 * PI - (25.0 * 0.6_f64.acos() - 12.0)
}

#[test]
fn an_arc_over_half_a_turn_is_found_by_the_hole_it_lies_around() {
    let mut part = flattened(true, |part, _, ends| part.edge(ends));
    complete(&mut part.0);
    close(part.volume(), 2.0 * (flattened_area() - PI));
}

#[test]
fn the_wrong_arc_of_a_circle_is_exchanged() {
    let mut part = flattened(true, |part, z, ends| {
        let circle = CircleCurve::try_new(Point3::new(0.0, 0.0, z), Vector3::from(Z), Vector3::from(X), 5.0).unwrap();
        let angle = 0.6_f64.asin();
        part.given(SolvedCurveGeometry::Circle(circle), [angle, PI - angle], ends)
    });
    complete(&mut part.0);
    close(part.volume(), 2.0 * (flattened_area() - PI));
}

#[test]
fn a_window_does_not_reach_around_its_cylinder() {
    let mut part = Part::new();
    let side = part.surface(cylinder([0.0; 3], Z, X, 5.0));
    let circle = |z: f64, turn: f64| {
        let axis = Vector3::new(0.0, 0.0, turn);
        let circle = CircleCurve::try_new(Point3::new(0.0, 0.0, z), axis, Vector3::from(X), 5.0).unwrap();
        SolvedCurveGeometry::Circle(circle)
    };
    let mut ring = |heights: [f64; 2], angles: [f64; 2], turn: f64| {
        let [a, b, c, d] = [(0, 0), (1, 0), (0, 1), (1, 1)]
            .map(|(at, height)| part.vertex([5.0 * angles[at].cos(), 5.0 * angles[at].sin(), heights[height]]));
        let range = if turn > 0.0 { angles } else { [-angles[0], TAU - angles[1]] };
        let low = part.given(circle(heights[0], turn), range, [a, b]);
        let high = part.given(circle(heights[1], turn), range, [c, d]);
        let (first, second) = (part.edge([a, c]), part.edge([b, d]));
        [(low, ON), (second, ON), (high, BACK), (first, BACK)]
    };
    let outer = ring([0.0, 10.0], [0.0, PI], 1.0);
    // Both arcs of the window run the long way round in the document.
    let mut window = ring([4.0, 6.0], [1.2, 1.9], -1.0);
    window.reverse();
    let window = window.map(|(edge, sense)| (edge, if sense == ON { BACK } else { ON }));
    part.face(side, ON, &[&outer, &window]);
    complete(&mut part.0);
    close(part.area(), 5.0 * (PI * 10.0 - 0.7 * 2.0));
}

#[test]
fn an_arc_that_could_be_either_is_left_alone() {
    let mut part = flattened(false, |part, _, ends| part.edge(ends));
    complete(&mut part.0);
    assert!(!part.solved(0));
}

#[test]
fn a_turned_surface_is_rebuilt_from_its_profiles() {
    let mut part = Part::new();
    let [low, shoulder] = bar(&mut part, 2.0, [0.0, 0.0], [3.0, 3.0]);
    let [c, d] = [2, 3];
    let [e, f] = [1.0, -1.0].map(|x| part.vertex([x, 0.0, 5.0]));
    let mut profile = |x: f64, ends: [usize; 2]| {
        let poles = [[2.0, 3.0], [2.0, 4.0], [1.0, 5.0]].map(|[r, z]| Point3::new(r * x, 0.0, z)).to_vec();
        let knots = vec![0.0, 0.0, 0.0, 1.0, 1.0, 1.0];
        let curve = NurbsCurve::new(2, knots, NurbsPoles3::from_lanes(poles, None).unwrap(), false).unwrap();
        part.given(SolvedCurveGeometry::Nurbs(curve), [0.0, 1.0], ends)
    };
    let (first, second) = (profile(1.0, [c, e]), profile(-1.0, [d, f]));
    let half = |part: &mut Part, radius: f64, z: f64, turn: f64, ends: [usize; 2]| {
        let axis = Vector3::new(0.0, 0.0, turn);
        let circle = CircleCurve::try_new(Point3::new(0.0, 0.0, z), axis, Vector3::from(X), radius).unwrap();
        part.given(SolvedCurveGeometry::Circle(circle), [0.0, PI], ends)
    };
    for (at, turn) in [1.0, -1.0].into_iter().enumerate() {
        let axis = Vector3::new(0.0, 0.0, turn);
        let circle = CircleCurve::try_new(Point3::new(0.0, 0.0, 3.0), axis, Vector3::from(X), 2.0);
        let circle = CurveGeometry::Solved(SolvedCurveGeometry::Circle(circle.unwrap()));
        part.0.geometry.curves[shoulder[at]].geometry = circle;
        part.0.geometry.edges[shoulder[at]].carrier =
            EdgeCarrier::new(Some(id!(CurveId, "curve", shoulder[at])), Some([0.0, PI])).unwrap();
    }
    let tips = [half(&mut part, 1.0, 5.0, 1.0, [e, f]), half(&mut part, 1.0, 5.0, -1.0, [e, f])];
    let noses = [(); 2].map(|()| part.surface(SolvedSurfaceGeometry::Unknown { record: None }));
    part.face(noses[0], BACK, &[&[(shoulder[0], ON), (second, ON), (tips[0], BACK), (first, BACK)]]);
    part.face(noses[1], ON, &[&[(shoulder[1], BACK), (first, ON), (tips[1], ON), (second, BACK)]]);
    let floor = part.surface(plane([0.0; 3], Z));
    let roof = part.surface(plane([0.0, 0.0, 5.0], Z));
    part.face(floor, ON, &[&[(low[0], BACK), (low[1], ON)]]);
    part.face(roof, ON, &[&[(tips[0], ON), (tips[1], BACK)]]);
    complete(&mut part.0);
    let steps = 20_000;
    let nose: f64 = (0..steps)
        .map(|k| (f64::from(k) + 0.5) / f64::from(steps))
        .map(|t| (2.0 - t * t, 2.0 / f64::from(steps)))
        .map(|(radius, height)| PI * radius * radius * height)
        .sum();
    close(part.volume(), PI * 4.0 * 3.0 + nose);
}

#[test]
fn a_rounding_is_not_the_rest_of_its_ring() {
    for sense in [ON, BACK] {
        let mut part = Part::new();
        let ring = TorusSurface::try_new(Point3::new(0.0, 0.0, 0.0), Vector3::from(Z), Vector3::from(X), 5.0, 1.0);
        let ring = part.surface(SolvedSurfaceGeometry::Torus(ring.unwrap()));
        let corner = |u: f64, v: f64| [(5.0 + v.cos()) * u.cos(), (5.0 + v.cos()) * u.sin(), v.sin()];
        let [a, b, c, d] = [[0.0, 0.0], [PI, 0.0], [PI, FRAC_PI_2], [0.0, FRAC_PI_2]]
            .map(|[u, v]| part.vertex(corner(u, v)));
        let circle = |center: V3, axis: V3, x: V3, radius: f64| {
            let circle = CircleCurve::try_new(center.into(), axis.into(), x.into(), radius).unwrap();
            SolvedCurveGeometry::Circle(circle)
        };
        let outer = part.given(circle([0.0; 3], Z, X, 6.0), [0.0, PI], [a, b]);
        let upper = part.given(circle(Z, Z, X, 5.0), [0.0, PI], [d, c]);
        let start = part.given(circle([5.0, 0.0, 0.0], [0.0, -1.0, 0.0], X, 1.0), [0.0, FRAC_PI_2], [a, d]);
        let end = part.given(circle([-5.0, 0.0, 0.0], Y, [-1.0, 0.0, 0.0], 1.0), [0.0, FRAC_PI_2], [b, c]);
        part.face(ring, sense, &[&[(outer, ON), (end, ON), (upper, BACK), (start, BACK)]]);
        complete(&mut part.0);
        // Half a turn of a quarter of the tube.
        close(part.area(), PI * (5.0 * FRAC_PI_2 + 1.0));
    }
}

#[test]
fn a_cone_and_its_cylinder_meet_in_a_circle() {
    let mut part = Part::new();
    let [low, high] = bar(&mut part, 2.0, [0.0, 0.0], [3.0, 3.0]);
    let shoulder = Point3::new(0.0, 0.0, 3.0);
    let cone = ConeSurface::try_new(shoulder, Vector3::from(Z), Vector3::from(X), 2.0, 1.0, -PI / 4.0);
    let cone = part.surface(SolvedSurfaceGeometry::Cone(cone.unwrap()));
    let tip = part.vertex([0.0, 0.0, 5.0]);
    let (first, second) = (part.edge([2, tip]), part.edge([3, tip]));
    part.face(cone, ON, &[&[(high[0], ON), (second, ON), (first, BACK)]]);
    part.face(cone, ON, &[&[(high[1], BACK), (first, ON), (second, BACK)]]);
    let floor = part.surface(plane([0.0; 3], Z));
    part.face(floor, ON, &[&[(low[0], BACK), (low[1], ON)]]);
    complete(&mut part.0);
    close(part.volume(), PI * 4.0 * (3.0 + 2.0 / 3.0));
}

#[test]
fn a_document_without_shapes_is_no_problem() {
    let mut part = Part::new();
    complete(&mut part.0);
    let [a, b] = [[0.0; 3], X].map(|at| part.vertex(at));
    part.edge([a, b]);
    let lost = part.surface(SolvedSurfaceGeometry::Unknown { record: None });
    part.face(lost, ON, &[&[(0, ON)]]);
    complete(&mut part.0);
    assert!(!part.solved(0));
}
