//! The places on a surface that are closest to one point after another.

use uniview_brep::math::{add, distance, dot, length, scale, sub, Point, Uv};
use uniview_brep::{Finder, Spot, Surface};

/// A walk along a surface: each search starts where the last one ended. The
/// points may be away from the surface, where [`Finder::locate`] would look
/// everywhere for a closer one.
pub struct Near<'a> {
    finder: Finder<'a>,
    /// A formula gives the place.
    is_direct: bool,
    last: Option<Uv>,
}

impl<'a> Near<'a> {
    /// `exact` is how close the places have to be.
    pub fn new(surface: &'a Surface, exact: f64) -> Self {
        let is_direct = matches!(
            surface,
            Surface::Plane(_) | Surface::Cylinder { .. } | Surface::Cone { .. } | Surface::Sphere { .. } | Surface::Torus { .. }
        );
        Self { finder: Finder::new(surface, exact), is_direct, last: None }
    }

    /// The point of the surface closest to `p`, and the front there. `away`
    /// is about how far it is off.
    pub fn find(&mut self, p: Point, away: f64) -> (Spot, Point) {
        let found = self.last.filter(|_| !self.is_direct).and_then(|last| self.walk(p, last, away));
        let uv = found.or_else(|| self.walk(p, self.start(p)?, away)).unwrap_or_else(|| self.finder.locate(p, None));
        self.last = Some(uv);
        let spot = self.finder.eval(uv);
        (spot, self.finder.normal(uv, &spot))
    }

    /// Where a search on a surface moved from another may start.
    fn start(&self, p: Point) -> Option<Uv> {
        let Surface::Offset { basis, distance } = self.finder.surface else { return None };
        Some(Finder::new(basis, distance.abs() * 1.1).locate(p, None))
    }

    fn walk(&self, p: Point, start: Uv, away: f64) -> Option<Uv> {
        const MOST_STEPS: usize = 24;
        let mut uv = start;
        for _ in 0..MOST_STEPS {
            let spot = self.finder.eval(uv);
            let off = sub(p, spot.point);
            let (a, b, c) = (dot(spot.du, spot.du), dot(spot.du, spot.dv), dot(spot.dv, spot.dv));
            let (u, v) = (dot(off, spot.du), dot(off, spot.dv));
            let det = a * c - b * b;
            if det <= 1e-12 * a * c {
                return None;
            }
            let step = [(u * c - v * b) / det, (v * a - u * b) / det];
            uv = self.finder.chart.wrap([uv[0] + step[0], uv[1] + step[1]]);
            if length(add(scale(spot.du, step[0]), scale(spot.dv, step[1]))) < self.finder.near {
                return (distance(self.finder.eval(uv).point, p) < away).then_some(uv);
            }
        }
        None
    }
}
