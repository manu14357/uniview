//! How exact triangles have to be.

use crate::curve::{Curve, Limits};
use crate::math::{distance, Point};
use crate::shape::Shape;

/// Distance a triangle may lie off its surface, as a share of the model's
/// size. With the whole model on screen this is less than a pixel.
const OF_MODEL: f64 = 1.0 / 2000.0;
/// The same for a single body, so that a bolt of a large machine is still
/// round when it is looked at from near.
const OF_BODY: f64 = 1.0 / 300.0;
/// And never finer than this share of the model.
const FINEST: f64 = 1.0 / 20_000.0;
/// Largest turn between two neighbouring triangles, in radians: a full circle
/// has at least 32 sides.
const ANGLE: f64 = 0.2;

/// The limits for a body of a model, both sizes as their diagonals.
pub fn limits(model: f64, body: f64) -> Limits {
    let chord = (body * OF_BODY).clamp(model * FINEST, model * OF_MODEL);
    Limits { chord: if chord > 0.0 { chord } else { 0.05 }, angle: ANGLE }
}

/// A box around points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Extent {
    pub low: Point,
    pub high: Point,
}

impl Extent {
    pub const NONE: Self = Self { low: [f64::INFINITY; 3], high: [f64::NEG_INFINITY; 3] };

    /// Adds a ball of radius `reach` around a point.
    pub fn add(&mut self, p: Point, reach: f64) {
        for k in 0..3 {
            self.low[k] = self.low[k].min(p[k] - reach);
            self.high[k] = self.high[k].max(p[k] + reach);
        }
    }

    pub fn join(&mut self, other: &Self) {
        for k in 0..3 {
            self.low[k] = self.low[k].min(other.low[k]);
            self.high[k] = self.high[k].max(other.high[k]);
        }
    }

    /// The diagonal; 0 if nothing was added.
    pub fn size(&self) -> f64 {
        let size = distance(self.low, self.high);
        if size.is_finite() && self.low[0] <= self.high[0] { size } else { 0.0 }
    }
}

/// The numbers of things of these sizes, the largest first and equal ones as
/// they come. A model drawn in this order soon looks like the whole.
pub fn largest_first(sizes: &[f64]) -> Vec<usize> {
    let mut order: Vec<usize> = (0..sizes.len()).collect();
    order.sort_by(|a, b| sizes[*b].total_cmp(&sizes[*a]));
    order
}

impl Shape {
    /// About how large a body is: the box around its edges, or around its
    /// surfaces if it has no edges.
    pub fn extent(&self, body: u32) -> Extent {
        use crate::surface::Surface;
        let mut extent = Extent::NONE;
        let mut edge = |number: u32| {
            let Some(edge) = self.edges.get(number as usize) else { return };
            let [a, b] = edge.ends.map(|v| self.vertices.get(v as usize).copied().unwrap_or_default());
            extent.add(a, 0.0);
            extent.add(b, 0.0);
            // Round edges reach beyond their vertices; of a disc they are all
            // there is. A short arc of a large circle is no larger than its
            // ends are apart.
            if let Some(Curve::Ellipse { frame, a: radius, b: other }) = self.curves.get(edge.curve as usize) {
                let apart = if edge.ends[0] == edge.ends[1] { f64::INFINITY } else { distance(a, b) };
                extent.add(frame.origin, radius.max(*other).min(apart));
            }
        };
        for face in self.faces_of(body) {
            self.loops_of(face).flatten().for_each(|c| edge(c.edge));
        }
        self.wires_of(body).iter().for_each(|e| edge(*e));
        for face in self.faces_of(body) {
            if self.loops_of(face).flatten().next().is_none() {
                match self.surfaces.get(self.faces[face as usize].surface as usize).map(|s| &**s) {
                    Some(Surface::Sphere { frame, radius }) => extent.add(frame.origin, *radius),
                    Some(Surface::Torus { frame, major, minor }) => extent.add(frame.origin, major + minor),
                    _ => {}
                }
            }
        }
        extent
    }
}
