//! Rounded edges: the tube a ball leaves that rolls along two surfaces.

use uniview_brep::math::{add, along, angle, distance, dot, length, scale, sub, unit, Point, Uv};
use uniview_brep::{Curve, CustomSurface, Limits, Spot, Surface};

use crate::curves::{self, METRE};
use crate::layout::Name;
use crate::near::Near;
use crate::nodes::Node;
use crate::surfaces::Stock;

/// U runs along the line of the ball's centre, V from 0 at the first surface
/// to 1 at the second.
pub struct Blend {
    spine: Curve,
    range: [f64; 2],
    radius: f64,
    stations: Vec<Station>,
}

/// A place of the ball.
#[derive(Clone, Copy)]
struct Station {
    u: f64,
    centre: Point,
    /// From the centre to where the ball touches the surfaces.
    arms: [Point; 2],
}

impl Blend {
    pub fn new(node: Node, stock: &mut Stock, deep: u8) -> Option<Self> {
        let spine = curves::curve(node.follow(Name::Spine)?, stock, deep)?;
        let range = spine.part.or(spine.curve.range()).unwrap_or([0.0, 1.0]);
        let range = [range[0].min(range[1]), range[0].max(range[1])];
        let spine = spine.curve;
        let radius = node.number(Name::Range).abs() * METRE;
        let supports = node.list(Name::Surface).first_chunk::<2>()?;
        let mut support = |i: usize| stock.simple_surface(node.other(supports[i] as u32)?, deep).map(|found| found.0);
        let supports = [support(0)?, support(1)?];
        let mut points = Vec::new();
        spine.sample(range[0], range[1], Limits { chord: (radius * 0.02).max(1e-6), angle: 0.12 }, &mut points);
        thin(&mut points);
        let arms = [0, 1].map(|i| arms(&supports[i], &spine, &points, radius));
        let stations: Vec<_> =
            points.iter().enumerate().map(|(i, (centre, u))| Station { u: *u, centre: *centre, arms: [arms[0][i], arms[1][i]] }).collect();
        (stations.len() > 1).then_some(Self { spine, range, radius, stations })
    }

    /// The two arms at a place of the spine and how they change.
    fn arms(&self, u: f64) -> [(Point, Point); 2] {
        let after = self.stations.partition_point(|station| station.u <= u).clamp(1, self.stations.len() - 1);
        let (a, b) = (&self.stations[after - 1], &self.stations[after]);
        let step = b.u - a.u;
        let share = if step > 0.0 { ((u - a.u) / step).clamp(0.0, 1.0) } else { 0.0 };
        [0, 1].map(|i| {
            let way = sub(b.arms[i], a.arms[i]);
            let arm = along(a.arms[i], way, share);
            (unit(arm).unwrap_or(a.arms[i]), if step > 0.0 { scale(way, 1.0 / step) } else { [0.0; 3] })
        })
    }
}

/// Leaves out points where the line hardly turns.
fn thin(points: &mut Vec<(Point, f64)>) {
    const LEAST_TURN: f64 = 0.1;
    let mut kept = 0;
    for i in 1..points.len() {
        let is_last = i + 1 == points.len();
        let turns = !is_last && {
            let way = sub(points[i + 1].0, points[i].0);
            angle(sub(points[i].0, points[kept].0), way) > LEAST_TURN
        };
        if turns || is_last || i % 64 == 0 {
            kept += 1;
            points[kept] = points[i];
        }
    }
    points.truncate(kept + 1);
}

/// The directions from the points of a spine to a surface.
fn arms(surface: &Surface, spine: &Curve, points: &[(Point, f64)], radius: f64) -> Vec<Point> {
    let mut near = Near::new(surface, (radius * 1e-4).max(1e-6));
    let mut last = None;
    points.iter().map(|(centre, u)| {
        let (spot, front) = near.find(*centre, radius * 1.1);
        let slope = spine.eval(*u).1;
        let square = dot(slope, slope);
        // Only the part at a right angle to the spine is an arm.
        let across = |v: Point| if square > 0.0 { along(v, slope, -dot(v, slope) / square) } else { v };
        let arm = unit(across(sub(spot.point, *centre))).or(last).unwrap_or(front);
        last = Some(arm);
        arm
    }).collect()
}

impl CustomSurface for Blend {
    fn eval(&self, u: f64, v: f64) -> Spot {
        let (centre, slope) = self.spine.eval(u);
        let [(a, da), (b, db)] = self.arms(u);
        let whole = angle(a, b);
        let Some(side) = unit(along(b, a, -dot(a, b))).filter(|_| whole > 1e-9) else {
            return Spot { point: along(centre, a, self.radius), du: slope, dv: scale(b, 1e-9) };
        };
        let (s, c) = (whole * v).sin_cos();
        let arm = add(scale(a, c), scale(side, s));
        Spot {
            point: along(centre, arm, self.radius),
            du: add(slope, scale(add(scale(da, 1.0 - v), scale(db, v)), self.radius)),
            dv: scale(add(scale(a, -s), scale(side, c)), self.radius * whole),
        }
    }

    fn range(&self) -> [[f64; 2]; 2] {
        [if matches!(self.spine, Curve::Line { .. }) { [f64::NEG_INFINITY, f64::INFINITY] } else { self.range }, [0.0, 1.0]]
    }

    fn closed(&self) -> [bool; 2] {
        [self.spine.is_closed(), false]
    }

    fn locate(&self, p: Point) -> Option<Uv> {
        let nearest = self.stations.iter().min_by(|a, b| distance(a.centre, p).total_cmp(&distance(b.centre, p)))?;
        let mut u = nearest.u;
        let (mut centre, mut slope) = self.spine.eval(u);
        for _ in 0..12 {
            let square = dot(slope, slope);
            if square <= 0.0 {
                break;
            }
            let step = dot(sub(p, centre), slope) / square;
            let next = if matches!(self.spine, Curve::Line { .. }) { u + step } else { (u + step).clamp(self.range[0], self.range[1]) };
            let moved = (next - u).abs() * square.sqrt();
            u = next;
            (centre, slope) = self.spine.eval(u);
            if moved < self.radius * 1e-6 {
                break;
            }
        }
        let [(a, _), (b, _)] = self.arms(u);
        let whole = angle(a, b);
        let arm = sub(p, centre);
        let side = unit(along(b, a, -dot(a, b)));
        let v = side.filter(|_| whole > 1e-9 && length(arm) > 0.0).map_or(0.0, |side| dot(arm, side).atan2(dot(arm, a)) / whole);
        Some([u, v.clamp(0.0, 1.0)])
    }
}
