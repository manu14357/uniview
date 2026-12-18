//! The topology of a file as bodies of the mesher: faces with their loops,
//! and edges that are drawn without a face.

use std::collections::HashMap;

use uniview_brep::{Coedge, Edge, Shape, Trace, NONE};

use crate::convert::{self, Chart};
use crate::occ::{inverse, multiply, Brep, Data, Kind, Matrix, Orientation, Use, IDENTITY};

/// Shapes inside shapes no deeper than this.
const DEEPEST: usize = 64;

/// Colours of the faces, in the order OpenCASCADE numbers them.
pub struct Looks<'a> {
    pub color: [u8; 4],
    pub faces: &'a [[u8; 4]],
}

/// A body and where it is shown.
pub struct Part {
    pub body: u32,
    pub placements: Vec<Matrix>,
}

/// Triangles a file stores for a face, already placed.
#[derive(Default)]
pub struct Stored {
    pub positions: Vec<[f64; 3]>,
    pub colors: Vec<[u8; 4]>,
    pub triangles: Vec<[u32; 3]>,
}

#[derive(Default)]
pub struct Built {
    pub shape: Shape,
    pub parts: Vec<Part>,
    /// Stored triangles of each body, by body number.
    pub stored: HashMap<u32, Stored>,
    pub faces: usize,
    /// Faces whose surface cannot be read.
    pub lost: usize,
}

/// A solid, shell, face, wire or edge below the compounds of the file.
struct Piece {
    use_: Use,
    matrix: Matrix,
}

pub fn build(brep: &Brep, looks: &Looks) -> Built {
    let mut pieces = Vec::new();
    if let Some(root) = brep.root {
        collect(brep, root, IDENTITY, Orientation::Forward, &mut pieces, 0);
    }
    let mut builder = Builder { brep, looks, built: Built::default(), places: HashMap::new(), vertices: HashMap::new(), edges: HashMap::new(), surfaces: HashMap::new(), ordinals: HashMap::new() };
    // A shape used more than once is meshed once and placed each time, unless
    // its faces have colours of their own.
    let mut uses: HashMap<(u32, bool), Vec<usize>> = HashMap::new();
    if looks.faces.len() <= 1 {
        for (i, piece) in pieces.iter().enumerate() {
            uses.entry((piece.use_.shape, piece.use_.orientation == Orientation::Reversed)).or_default().push(i);
        }
        uses.retain(|_, list| list.len() > 1);
    }
    let shared: std::collections::HashSet<usize> = uses.values().flatten().copied().collect();
    let body = builder.built.shape.body();
    for (i, piece) in pieces.iter().enumerate() {
        if !shared.contains(&i) {
            builder.piece(piece.use_.shape, piece.matrix, piece.use_.orientation, body, 0);
        }
    }
    builder.finish(body, vec![IDENTITY]);
    let mut groups: Vec<_> = uses.into_values().collect();
    groups.sort_unstable();
    for group in groups {
        let first = &pieces[group[0]];
        let body = builder.built.shape.body();
        builder.piece(first.use_.shape, IDENTITY, first.use_.orientation, body, 0);
        builder.finish(body, group.iter().map(|i| pieces[*i].matrix).collect());
    }
    builder.built
}

fn collect(brep: &Brep, use_: Use, outer: Matrix, orientation: Orientation, pieces: &mut Vec<Piece>, depth: usize) {
    let Some(item) = brep.items.get(use_.shape as usize) else { return };
    let matrix = multiply(&outer, brep.location(use_.location));
    let orientation = orientation.then(use_.orientation);
    match item.kind {
        Kind::Compound | Kind::CompSolid if depth < DEEPEST => {
            for part in brep.parts(item) {
                collect(brep, *part, matrix, orientation, pieces, depth + 1);
            }
        }
        Kind::Vertex | Kind::Compound | Kind::CompSolid => {}
        _ => pieces.push(Piece { use_: Use { orientation, ..use_ }, matrix }),
    }
}

struct Builder<'a> {
    brep: &'a Brep,
    looks: &'a Looks<'a>,
    built: Built,
    /// A small number for each placement, to tell shared parts apart.
    places: HashMap<[i64; 12], u32>,
    vertices: HashMap<(u32, u32), u32>,
    edges: HashMap<(u32, u32), Option<u32>>,
    surfaces: HashMap<(u32, u32), Option<(u32, Chart)>>,
    /// The number of each face, as OpenCASCADE counts them for colours.
    ordinals: HashMap<(u32, u32), usize>,
}

impl Builder<'_> {
    /// Placements that differ by less than a millionth are the same: the
    /// file reaches one place by chains of locations that round differently.
    fn place(&mut self, m: &Matrix) -> u32 {
        let key: [i64; 12] = std::array::from_fn(|i| (m[i / 4][i % 4] * 1e6).round() as i64);
        let next = self.places.len() as u32;
        *self.places.entry(key).or_insert(next)
    }

    fn finish(&mut self, body: u32, placements: Vec<Matrix>) {
        let shape = &self.built.shape;
        if !shape.faces_of(body).is_empty() || !shape.wires_of(body).is_empty() || self.built.stored.contains_key(&body) {
            self.built.parts.push(Part { body, placements });
        }
    }

    /// Adds a shape to the body that was started last.
    fn piece(&mut self, item: u32, matrix: Matrix, orientation: Orientation, body: u32, depth: usize) {
        let brep = self.brep;
        let Some(it) = brep.items.get(item as usize) else { return };
        match it.kind {
            Kind::Face => self.face(item, matrix, orientation, body),
            Kind::Edge => {
                if let Some(edge) = self.edge(item, matrix) {
                    self.built.shape.wire(edge);
                }
            }
            Kind::Vertex => {}
            _ if depth < DEEPEST => {
                for part in brep.parts(it) {
                    let m = multiply(&matrix, brep.location(part.location));
                    self.piece(part.shape, m, orientation.then(part.orientation), body, depth + 1);
                }
            }
            _ => {}
        }
    }

    fn face(&mut self, item: u32, m: Matrix, orientation: Orientation, body: u32) {
        let brep = self.brep;
        let it = &brep.items[item as usize];
        let Data::Face(data) = &it.data else { return };
        let place = self.place(&m);
        let next = self.ordinals.len();
        let ordinal = *self.ordinals.entry((item, place)).or_insert(next);
        self.built.faces += 1;
        let color = self.looks.faces.get(ordinal).copied().unwrap_or(self.looks.color);
        let reversed = orientation == Orientation::Reversed;
        if let Some(triangulation) = brep.triangulation(data.triangulation) {
            self.stored(triangulation, &m, reversed, color, body);
            return;
        }
        let surface_matrix = multiply(&m, brep.location(data.location));
        let Some((surface, chart)) = self.surface(data.surface, &surface_matrix) else {
            self.built.lost += 1;
            return;
        };
        let face_location = *brep.location(data.location);
        let mut loops = Vec::new();
        for wire in brep.parts(it) {
            let Some(wire_item) = brep.items.get(wire.shape as usize).filter(|w| w.kind == Kind::Wire) else { continue };
            let wire_matrix = *brep.location(wire.location);
            let mut coedges = Vec::new();
            for edge in brep.parts(wire_item) {
                let side = wire.orientation.then(edge.orientation);
                if !matches!(side, Orientation::Forward | Orientation::Reversed) {
                    continue;
                }
                let Some(Data::Edge(edge_data)) = brep.items.get(edge.shape as usize).map(|e| &e.data) else { continue };
                if edge_data.degenerated {
                    continue;
                }
                let inside = multiply(&wire_matrix, brep.location(edge.location));
                // A face with a gap in its outline cannot be filled.
                let Some(number) = self.edge(edge.shape, multiply(&m, &inside)) else {
                    self.built.lost += 1;
                    return;
                };
                // The edge's curve on this face's surface, as OpenCASCADE finds it.
                let wanted = inverse(&inside).map(|i| multiply(&i, &face_location));
                // Another use of the same edge may have its own; then this face has none.
                let on = edge_data.on_surfaces.iter().find(|on| on.surface == data.surface && near(brep.location(on.location), wanted.as_ref()));
                let mut trace = NONE;
                if let Some(on) = on {
                    let number = if side == Orientation::Reversed && on.second != 0 { on.second } else { on.curve };
                    if let Some(curve) = brep.curve2d(number).and_then(|c| convert::trace(c, chart)) {
                        trace = self.built.shape.trace(Trace { curve, range: on.range });
                    }
                }
                coedges.push(Coedge { edge: number, reversed: (side == Orientation::Reversed) != reversed, trace });
            }
            let Some(closed) = chains(&self.built.shape, coedges) else {
                self.built.lost += 1;
                return;
            };
            loops.extend(closed);
        }
        self.built.shape.face(surface, reversed != chart.flipped, color);
        for chain in loops {
            self.built.shape.add_loop(chain);
        }
    }

    fn surface(&mut self, number: u32, m: &Matrix) -> Option<(u32, Chart)> {
        let key = (number, self.place(m));
        if let Some(found) = self.surfaces.get(&key) {
            return *found;
        }
        let made = self.brep.surface(number).and_then(|s| convert::surface(s, m)).map(|(surface, chart)| (self.built.shape.surface(surface), chart));
        self.surfaces.insert(key, made);
        made
    }

    fn edge(&mut self, item: u32, m: Matrix) -> Option<u32> {
        let key = (item, self.place(&m));
        if let Some(found) = self.edges.get(&key) {
            return *found;
        }
        let made = self.make_edge(item, &m);
        self.edges.insert(key, made);
        made
    }

    fn make_edge(&mut self, item: u32, m: &Matrix) -> Option<u32> {
        let brep = self.brep;
        let it = brep.items.get(item as usize)?;
        let Data::Edge(data) = &it.data else { return None };
        let mut ends = [None; 2];
        for vertex in brep.parts(it) {
            let end = match vertex.orientation {
                Orientation::Forward => 0,
                Orientation::Reversed => 1,
                _ => continue,
            };
            ends[end] = self.vertex(vertex, m);
        }
        let ends = match ends {
            [Some(a), Some(b)] => [a, b],
            [Some(a), None] | [None, Some(a)] => [a, a],
            _ => return None,
        };
        let (curve, location, range) = data.curve;
        let shape = &mut self.built.shape;
        let (curve, range) = if let Some(c) = brep.curve(curve) {
            let made = convert::curve(c, &multiply(m, brep.location(location)))?;
            let range = (!matches!(c, crate::occ::Curve::Parabola { .. })).then_some(range);
            (shape.curve(made), range)
        } else {
            // Only curves on surfaces: the first one stands for the edge.
            let on = data.on_surfaces.first()?;
            let surface_matrix = multiply(m, brep.location(on.location));
            let (surface, chart) = self.surface(on.surface, &surface_matrix)?;
            let plane_curve = convert::trace(brep.curve2d(on.curve)?, Chart { traces: true, ..chart })?;
            let shape = &mut self.built.shape;
            let surface = shape.surfaces[surface as usize].clone();
            (shape.curve(uniview_brep::Curve::OnSurface { surface, curve: Box::new(plane_curve) }), Some(on.range))
        };
        Some(self.built.shape.edge(Edge { curve, ends, reversed: false, range }))
    }

    fn vertex(&mut self, vertex: &Use, m: &Matrix) -> Option<u32> {
        let Data::Vertex(point) = self.brep.items.get(vertex.shape as usize)?.data else { return None };
        let m = multiply(m, self.brep.location(vertex.location));
        let key = (vertex.shape, self.place(&m));
        let shape = &mut self.built.shape;
        Some(*self.vertices.entry(key).or_insert_with(|| shape.vertex(at(&m, point))))
    }

    fn stored(&mut self, t: &crate::occ::Triangulation, m: &Matrix, reversed: bool, color: [u8; 4], body: u32) {
        let stored = self.built.stored.entry(body).or_default();
        let base = stored.positions.len() as u32;
        stored.positions.extend(t.nodes.iter().map(|p| at(m, *p)));
        stored.colors.resize(stored.positions.len(), color);
        stored.triangles.extend(t.triangles.iter().map(|[a, b, c]| {
            let [a, b, c] = [a, b, c].map(|i| i + base);
            if reversed { [a, c, b] } else { [a, b, c] }
        }));
    }
}

/// The edges of a wire need not follow each other: puts them in the order in
/// which they meet, one loop per closed chain. At a vertex where several
/// continue, one that is not the same edge back is taken, so that a seam is
/// crossed only after going round. `None` if a chain does not close.
fn chains(shape: &Shape, mut left: Vec<Coedge>) -> Option<Vec<Vec<Coedge>>> {
    let ends = |c: &Coedge| {
        let [a, b] = shape.edges[c.edge as usize].ends;
        if c.reversed { [b, a] } else { [a, b] }
    };
    let mut found = Vec::new();
    while !left.is_empty() {
        let mut chain = vec![left.remove(0)];
        loop {
            let last = chain[chain.len() - 1];
            let [first, end] = [ends(&chain[0])[0], ends(&last)[1]];
            if end == first && chain.len() > 1 && !left.iter().any(|c| ends(c)[0] == end && c.edge != last.edge && !chain.iter().any(|d| d.edge == c.edge)) {
                break;
            }
            let follows = |c: &Coedge| ends(c)[0] == end;
            let next = left
                .iter()
                .position(|c| follows(c) && c.edge != last.edge)
                .or_else(|| left.iter().position(follows));
            match next {
                Some(i) => chain.push(left.remove(i)),
                None => break,
            }
        }
        if ends(&chain[0])[0] != ends(&chain[chain.len() - 1])[1] {
            return None;
        }
        found.push(chain);
    }
    Some(found)
}

fn at(m: &Matrix, p: [f64; 3]) -> [f64; 3] {
    m.map(|row| row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3])
}

/// Whether a location is the one wanted, as far as the numbers of the file tell.
fn near(m: &Matrix, wanted: Option<&Matrix>) -> bool {
    wanted.is_some_and(|w| m.iter().flatten().zip(w.iter().flatten()).all(|(a, b)| (a - b).abs() <= 1e-9 * (1.0 + a.abs())))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A square face of side 4 in the XY plane, shown twice by a compound.
    const SQUARE: &str = "CASCADE Topology V1, (c) Matra-Datavision\nLocations 1\n1\n1 0 0 0\n0 1 0 0\n0 0 1 10\n\
        Curve2ds 0\nCurves 4\n1 0 0 0 1 0 0\n1 4 0 0 0 1 0\n1 4 4 0 -1 0 0\n1 0 4 0 0 -1 0\n\
        Polygon3D 0\nPolygonOnTriangulations 0\nSurfaces 1\n1 0 0 0 0 0 1 1 0 0 0 1 0\nTriangulations 0\n\
        TShapes 11\n\
        Ve\n1e-07\n0 0 0\n0 0\n\n0101101\n*\n\
        Ve\n1e-07\n4 0 0\n0 0\n\n0101101\n*\n\
        Ve\n1e-07\n4 4 0\n0 0\n\n0101101\n*\n\
        Ve\n1e-07\n0 4 0\n0 0\n\n0101101\n*\n\
        Ed\n 1e-07 1 1 0\n1  1 0 0 4\n0\n\n0101000\n+11 0 -10 0 *\n\
        Ed\n 1e-07 1 1 0\n1  2 0 0 4\n0\n\n0101000\n+10 0 -9 0 *\n\
        Ed\n 1e-07 1 1 0\n1  3 0 0 4\n0\n\n0101000\n+9 0 -8 0 *\n\
        Ed\n 1e-07 1 1 0\n1  4 0 0 4\n0\n\n0101000\n+8 0 -11 0 *\n\
        Wi\n\n0101100\n+7 0 +6 0 +5 0 +4 0 *\n\
        Fa\n0  1e-07 1 0\n\n0101000\n+3 0 *\n\
        Co\n\n1100000\n+2 0 +2 1 *\n\n+1 0";

    #[test]
    fn places_a_shape_used_twice_once() {
        let brep = Brep::read(SQUARE.as_bytes()).unwrap();
        let built = build(&brep, &Looks { color: [1, 2, 3, 255], faces: &[] });
        assert_eq!(built.parts.len(), 1);
        assert_eq!(built.parts[0].placements.len(), 2);
        assert_eq!(built.parts[0].placements[1][2][3], 10.0);
        let mesh = uniview_brep::Mesher::new(&built.shape).body(built.parts[0].body, uniview_brep::limits(6.0, 6.0));
        assert!(mesh.refused.is_empty());
        let area: f64 = mesh
            .triangles
            .iter()
            .map(|t| {
                let [a, b, c] = t.map(|i| mesh.positions[i as usize]);
                let (u, v) = ([b[0] - a[0], b[1] - a[1]], [c[0] - a[0], c[1] - a[1]]);
                (u[0] * v[1] - u[1] * v[0]) / 2.0
            })
            .sum();
        assert!((area - 16.0).abs() < 1e-9, "{area}");
        assert_eq!(mesh.colors[0], [1, 2, 3, 255]);
    }

    #[test]
    fn colours_faces_one_by_one() {
        let brep = Brep::read(SQUARE.as_bytes()).unwrap();
        let built = build(&brep, &Looks { color: [0; 4], faces: &[[9, 9, 9, 255], [7, 7, 7, 255]] });
        assert_eq!(built.parts.len(), 1);
        assert_eq!(built.shape.faces.iter().map(|f| f.color[0]).collect::<Vec<_>>(), [9, 7]);
    }
}
