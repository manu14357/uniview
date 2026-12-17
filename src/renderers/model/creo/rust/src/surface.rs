//! The kinds of surfaces a face can lie on.

use crate::spline::{Net, Patch, Row};
use crate::vector::{add, cross, scale, sub, unit, Point};

/// Three axes and an origin.
#[derive(Clone, Copy)]
pub struct Frame {
    pub axes: [Point; 3],
    pub origin: Point,
}

impl Frame {
    /// From 12 numbers as the file has them, in which the axes are columns.
    pub fn new(m: [f64; 12]) -> Self {
        Self { axes: [0, 1, 2].map(|i| [m[i], m[i + 3], m[i + 6]]), origin: [m[9], m[10], m[11]] }
    }

    pub fn at(&self, p: Point) -> Point {
        let turned = self.turn(p);
        add(self.origin, turned)
    }

    fn turn(&self, p: Point) -> Point {
        let [x, y, z] = &self.axes;
        [0, 1, 2].map(|k| p[0] * x[k] + p[1] * y[k] + p[2] * z[k])
    }
}

pub enum Shape {
    Plane(Frame),
    Cylinder(Frame, f64),
    /// With the tangent of half its angle.
    Cone(Frame, f64),
    Torus(Frame, f64, f64),
    Extruded(Frame, Row),
    Revolved(Frame, Row),
    Ruled(Frame, Row, Row),
    /// Arcs from a side curve about a centre curve.
    Fillet { side: Row, center: Row, axis: Row },
    Patch(Patch),
    /// A patch with points in angle, height and radius.
    Wound(Frame, Patch),
    Net(Net),
}

impl Shape {
    pub fn at(&self, u: f64, v: f64) -> Point {
        let turn = |radius: f64, height: f64| [radius * u.cos(), radius * u.sin(), height];
        match self {
            Self::Plane(frame) => frame.at([u, v, 0.0]),
            Self::Cylinder(frame, radius) => frame.at(turn(*radius, v)),
            Self::Cone(frame, slope) => frame.at(turn(v * slope, v)),
            Self::Torus(frame, major, minor) => frame.at(turn(major + minor * v.cos(), minor * v.sin())),
            Self::Extruded(frame, row) => {
                let [x, y, z] = row.at(u);
                frame.at([x, y, z + v])
            }
            Self::Revolved(frame, row) => {
                let [x, y, z] = row.at(v);
                let (sin, cos) = u.sin_cos();
                frame.at([x * cos - y * sin, x * sin + y * cos, z])
            }
            Self::Ruled(frame, first, second) => frame.at(add(scale(first.at(u), 1.0 - v), scale(second.at(u), v))),
            Self::Fillet { side, center, axis } => {
                let center = center.at(v);
                let out = sub(side.at(v), center);
                let aside = cross(unit(axis.at(v)).unwrap_or_default(), out);
                add(center, add(scale(out, u.cos()), scale(aside, u.sin())))
            }
            Self::Patch(patch) => patch.at(u, v),
            Self::Wound(frame, patch) => {
                let [radius, angle, height] = patch.at(u, v);
                frame.at([radius * angle.cos(), radius * angle.sin(), height])
            }
            Self::Net(net) => net.at(u, v),
        }
    }

    /// Tangents in both directions, for the simple kinds.
    pub fn slopes(&self, u: f64, v: f64) -> Option<[Point; 2]> {
        let (sin, cos) = u.sin_cos();
        let (frame, along_u, along_v) = match self {
            Self::Plane(frame) => (frame, [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]),
            Self::Cylinder(frame, radius) => (frame, [-radius * sin, radius * cos, 0.0], [0.0, 0.0, 1.0]),
            Self::Cone(frame, slope) => (frame, [-v * slope * sin, v * slope * cos, 0.0], [slope * cos, slope * sin, 1.0]),
            Self::Torus(frame, major, minor) => {
                let (up, out) = v.sin_cos();
                let radius = major + minor * out;
                (frame, [-radius * sin, radius * cos, 0.0], [-minor * up * cos, -minor * up * sin, minor * out])
            }
            _ => return None,
        };
        Some([frame.turn(along_u), frame.turn(along_v)])
    }
}
