//! Bodies as rows of plain records that name each other by number.

use std::ops::Range;
use std::rc::Rc;

use crate::curve::Curve;
use crate::math::Point;
use crate::surface::Surface;

/// Stands for no curve.
pub const NONE: u32 = u32::MAX;

/// Part of a curve between two vertices. The faces on both sides use the same
/// edge and so the same points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Edge {
    /// Number of a curve, or [`NONE`] for a straight line.
    pub curve: u32,
    /// Numbers of the first and the last vertex.
    pub ends: [u32; 2],
    /// The edge runs against the direction of its curve.
    pub reversed: bool,
    /// Parameters of the curve at the first and the last vertex, if the file
    /// tells. Without them the vertices are looked up on the curve.
    pub range: Option<[f64; 2]>,
}

/// An edge as a curve in the parameter space of a surface: X is U, Y is V.
pub struct Trace {
    pub curve: Curve,
    /// Parameters at the first and the last vertex of the edge.
    pub range: [f64; 2],
}

/// An edge as one side of a loop.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Coedge {
    pub edge: u32,
    /// The loop runs from the edge's last to its first vertex.
    pub reversed: bool,
    /// Number of the edge's [`Trace`] on the surface of the face, or [`NONE`].
    /// Faces do without it; it saves the search for the place of each point,
    /// and is checked before it is used.
    pub trace: u32,
}

impl Coedge {
    pub fn new(edge: u32, reversed: bool) -> Self {
        Self { edge, reversed, trace: NONE }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Face {
    pub surface: u32,
    /// The outside of the body is at the back of the surface.
    pub reversed: bool,
    /// Red, green, blue, opacity; all 0 for a face without a colour.
    pub color: [u8; 4],
    loops: Range<u32>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Body {
    faces: Range<u32>,
    wires: Range<u32>,
}

/// All shapes of a file. A reader adds what it finds, in any unit; a face and
/// a wire belong to the body added last, a loop to the face added last.
#[derive(Default)]
pub struct Shape {
    pub vertices: Vec<Point>,
    pub curves: Vec<Curve>,
    pub surfaces: Vec<Rc<Surface>>,
    pub edges: Vec<Edge>,
    pub traces: Vec<Trace>,
    pub faces: Vec<Face>,
    bodies: Vec<Body>,
    coedges: Vec<Coedge>,
    loops: Vec<Range<u32>>,
    wires: Vec<u32>,
}

fn push<T>(list: &mut Vec<T>, value: T) -> u32 {
    list.push(value);
    (list.len() - 1) as u32
}

fn part<'a, T>(list: &'a [T], range: &Range<u32>) -> &'a [T] {
    &list[range.start as usize..range.end as usize]
}

impl Shape {
    pub fn vertex(&mut self, point: Point) -> u32 {
        push(&mut self.vertices, point)
    }

    pub fn curve(&mut self, curve: Curve) -> u32 {
        push(&mut self.curves, curve)
    }

    pub fn surface(&mut self, surface: impl Into<Rc<Surface>>) -> u32 {
        push(&mut self.surfaces, surface.into())
    }

    pub fn edge(&mut self, edge: Edge) -> u32 {
        push(&mut self.edges, edge)
    }

    pub fn trace(&mut self, trace: Trace) -> u32 {
        push(&mut self.traces, trace)
    }

    /// Starts a body.
    pub fn body(&mut self) -> u32 {
        let (faces, wires) = (self.faces.len() as u32, self.wires.len() as u32);
        push(&mut self.bodies, Body { faces: faces..faces, wires: wires..wires })
    }

    /// Adds a face to the last body. Without loops it is the whole surface.
    pub fn face(&mut self, surface: u32, reversed: bool, color: [u8; 4]) -> u32 {
        if self.bodies.is_empty() {
            self.body();
        }
        let loops = self.loops.len() as u32;
        let face = push(&mut self.faces, Face { surface, reversed, color, loops: loops..loops });
        self.bodies.last_mut().expect("there is a body").faces.end = face + 1;
        face
    }

    /// Adds a loop to the last face. Seen from outside the body, the face is
    /// on its left. A loop that is only a vertex can be left out.
    pub fn add_loop(&mut self, coedges: impl IntoIterator<Item = Coedge>) {
        let start = self.coedges.len() as u32;
        self.coedges.extend(coedges);
        self.loops.push(start..self.coedges.len() as u32);
        if let Some(face) = self.faces.last_mut() {
            face.loops.end = self.loops.len() as u32;
        }
    }

    /// Adds an edge that is drawn without a face to the last body.
    pub fn wire(&mut self, edge: u32) {
        if self.bodies.is_empty() {
            self.body();
        }
        self.wires.push(edge);
        self.bodies.last_mut().expect("there is a body").wires.end = self.wires.len() as u32;
    }

    pub fn body_count(&self) -> usize {
        self.bodies.len()
    }

    /// Numbers of the faces of a body.
    pub fn faces_of(&self, body: u32) -> Range<u32> {
        self.bodies[body as usize].faces.clone()
    }

    pub fn wires_of(&self, body: u32) -> &[u32] {
        part(&self.wires, &self.bodies[body as usize].wires)
    }

    pub fn loops_of(&self, face: u32) -> impl Iterator<Item = &[Coedge]> {
        part(&self.loops, &self.faces[face as usize].loops).iter().map(|l| part(&self.coedges, l))
    }
}
