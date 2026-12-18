//! Solids of Rhino 1 and 2, which do not list their vertices: the ends of
//! edges are joined where loops and shared edges say they meet.

use std::rc::Rc;

use uniview_brep::{Coedge, Curve, Edge, Shape, Surface};

/// An edge: its curve and the part of it, in the curve's parameters.
pub struct LooseEdge {
    pub curve: Curve,
    pub range: [f64; 2],
}

pub struct LooseFace {
    pub surface: Rc<Surface>,
    /// The solid is at the front of the surface.
    pub reversed: bool,
    /// Rows of trims: the edge, `None` at a pole, and whether the trim runs
    /// against it.
    pub loops: Vec<Vec<(Option<usize>, bool)>>,
}

/// A solid with its edges; an edge that could not be read is `None`, and the
/// faces at it are left out.
#[derive(Default)]
pub struct Loose {
    pub edges: Vec<Option<LooseEdge>>,
    pub faces: Vec<LooseFace>,
}

impl Loose {
    /// Adds the solid as a body of `shape`; gives the body, the number of
    /// faces left out, and whether it is closed: every edge between two faces.
    pub fn add_to(self, shape: &mut Shape) -> (u32, usize, bool) {
        let edge_count = self.edges.len();
        // Ends to join: two per edge, then two per trim.
        let trims: usize = self.faces.iter().flat_map(|f| &f.loops).map(Vec::len).sum();
        let mut joins = Joins::new(2 * (edge_count + trims));
        let mut uses = vec![0usize; edge_count];
        let mut next = 2 * edge_count;
        for row in self.faces.iter().flat_map(|f| &f.loops) {
            let first = next;
            for (i, (edge, reversed)) in row.iter().enumerate() {
                let (start, end) = (next, next + 1);
                match edge {
                    Some(edge) if *edge < edge_count => {
                        uses[*edge] += 1;
                        let ends = if *reversed { [2 * edge + 1, 2 * edge] } else { [2 * edge, 2 * edge + 1] };
                        joins.join(start, ends[0]);
                        joins.join(end, ends[1]);
                    }
                    _ => joins.join(start, end),
                }
                let following = if i + 1 == row.len() { first } else { end + 1 };
                joins.join(end, following);
                next += 2;
            }
        }
        let mut vertices = vec![u32::MAX; joins.parents.len()];
        let mut ends = Vec::with_capacity(edge_count);
        for (i, edge) in self.edges.iter().enumerate() {
            ends.push(edge.as_ref().map(|edge| {
                [0, 1].map(|k| {
                    let root = joins.root(2 * i + k);
                    if vertices[root] == u32::MAX {
                        vertices[root] = shape.vertex(edge.curve.eval(edge.range[k]).0);
                    }
                    vertices[root]
                })
            }));
        }
        let edges: Vec<Option<u32>> = self
            .edges
            .into_iter()
            .zip(ends)
            .map(|(edge, ends)| {
                let (edge, ends) = (edge?, ends?);
                let curve = shape.curve(edge.curve);
                Some(shape.edge(Edge { curve, ends, reversed: false, range: Some(edge.range) }))
            })
            .collect();
        let body = shape.body();
        let mut left_out = 0;
        for face in self.faces {
            let rows: Option<Vec<Vec<Coedge>>> = face
                .loops
                .iter()
                .map(|row| {
                    row.iter()
                        .filter_map(|(edge, reversed)| edge.map(|e| edges.get(e).copied().flatten().map(|e| Coedge::new(e, *reversed))))
                        .collect()
                })
                .collect();
            let Some(rows) = rows else {
                left_out += 1;
                continue;
            };
            let surface = shape.surface(face.surface);
            shape.face(surface, face.reversed, [0; 4]);
            for mut row in rows.into_iter().filter(|r| !r.is_empty()) {
                // Seen from outside a reversed face, Rhino's loops run the
                // other way round.
                if face.reversed {
                    row.reverse();
                    row.iter_mut().for_each(|c| c.reversed = !c.reversed);
                }
                shape.add_loop(row);
            }
        }
        let closed = left_out == 0 && uses.iter().all(|n| *n == 2);
        (body, left_out, closed)
    }
}

/// Sets of things that are one.
pub struct Joins {
    parents: Vec<usize>,
}

impl Joins {
    pub fn new(count: usize) -> Self {
        Self { parents: (0..count).collect() }
    }

    pub fn root(&mut self, mut i: usize) -> usize {
        while self.parents[i] != i {
            self.parents[i] = self.parents[self.parents[i]];
            i = self.parents[i];
        }
        i
    }

    pub fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.parents[a] = b;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uniview_brep::math::Frame;
    use uniview_brep::{limits, Mesher};

    #[test]
    fn joins_the_ends_of_edges_through_the_loops() {
        // A square of four lines, each running its own way.
        let corners = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0], [2.0, 2.0, 0.0], [0.0, 2.0, 0.0]];
        let line = |a: [f64; 3], b: [f64; 3]| LooseEdge {
            curve: Curve::Line { origin: a, direction: [b[0] - a[0], b[1] - a[1], 0.0] },
            range: [0.0, 1.0],
        };
        let edges = vec![
            Some(line(corners[0], corners[1])),
            Some(line(corners[2], corners[1])),
            Some(line(corners[2], corners[3])),
            Some(line(corners[0], corners[3])),
        ];
        let surface = Rc::new(Surface::Plane(Frame::WORLD));
        let row = vec![(Some(0), false), (Some(1), true), (Some(2), false), (None, false), (Some(3), true)];
        let loose = Loose { edges, faces: vec![LooseFace { surface, reversed: false, loops: vec![row] }] };
        let mut shape = Shape::default();
        let (body, left_out, closed) = loose.add_to(&mut shape);
        assert_eq!((left_out, closed), (0, false));
        let mesh = Mesher::new(&shape).body(body, limits(2.0, 2.0));
        assert!(mesh.refused.is_empty());
        let area: f64 = mesh
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
                ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])) / 2.0
            })
            .sum();
        assert!((area - 4.0).abs() < 1e-9, "{area}");
    }
}
