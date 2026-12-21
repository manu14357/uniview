//! Turns the exact shapes of CAD files into triangles and edge lines.
//!
//! A reader fills a [`Shape`] with points, curves, surfaces, edges and faces
//! and has a [`Mesher`] make a [`Mesh`] of each body:
//!
//! ```
//! use uniview_brep::{limits, math::Frame, Coedge, Curve, Edge, Mesher, Shape, Surface, NONE};
//!
//! // A disc of radius 5.
//! let mut shape = Shape::default();
//! let start = shape.vertex([5.0, 0.0, 0.0]);
//! let circle = shape.curve(Curve::circle(Frame::WORLD, 5.0));
//! let rim = shape.edge(Edge { curve: circle, ends: [start, start], reversed: false, range: None });
//! let plane = shape.surface(Surface::Plane(Frame::WORLD));
//! let body = shape.body();
//! shape.face(plane, false, [0; 4]);
//! shape.add_loop([Coedge::new(rim, false)]);
//!
//! let size = shape.extent(body).size();
//! let mesh = Mesher::new(&shape).body(body, limits(size, size));
//! assert!(mesh.refused.is_empty() && mesh.edges.len() == 1);
//! # let _ = NONE;
//! ```

mod cdt;
mod curve;
mod density;
mod edge;
pub mod math;
mod mesh;
mod nurbs;
mod outline;
mod quick;
mod shape;
mod size;
mod smooth;
mod surface;
mod wire;

pub use curve::{Curve, CustomCurve, Limits};
pub use mesh::{Mesh, Mesher};
pub use nurbs::{BadSpline, NurbsCurve, NurbsSurface, MAX_DEGREE};
pub use outline::Refusal;
pub use quick::{QuickMap, QuickSet};
pub use shape::{Body, Coedge, Edge, Face, Shape, Trace, NONE};
pub use size::{largest_first, limits, Extent};
pub use wire::Wire;
pub use surface::{Chart, CustomSurface, Finder, Spot, Surface};
