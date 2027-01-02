//! Bodies: their faces, edges and vertices as `uniview-brep` takes them.

use uniview_brep::math::{distance, Point};
use uniview_brep::{Coedge, Curve, Edge, Shape, NONE};

use crate::curves::{self, millimetres, Found, DEEPEST};
use crate::facets::Facets;
use crate::layout::Name;
use crate::looks::Looks;
use crate::nodes::{kind, Node, Nodes};
use crate::surfaces::Stock;

/// All bodies of a file in one [`Shape`].
pub struct Bodies {
    pub shape: Shape,
    /// For each body of the shape the number of its node.
    pub bodies: Vec<u32>,
    /// For each face of the shape the number of its node.
    pub faces: Vec<u32>,
    /// Faces that are left out, by the number of their body.
    pub lost: Vec<u32>,
    /// Faces that are only triangles, for each body.
    pub facets: Vec<Facets>,
}

/// Parameters no further apart are the same.
const SMALL: f64 = 1e-9;

/// Numbers in the shape by the number of the node; `NONE` is not made yet.
struct Made {
    vertices: Vec<u32>,
    edges: Vec<u32>,
    surfaces: Vec<Option<(u32, bool)>>,
    stock: Stock,
}

/// Every face with the node of its body.
pub fn faces(nodes: &Nodes) -> impl Iterator<Item = (u32, Node<'_>)> {
    nodes.of(kind::FACE).filter_map(|face| Some((body_of(face)?, face)))
}

impl Bodies {
    /// Reads all bodies, or only those of these nodes, which are in order.
    pub fn read(nodes: &Nodes, looks: &Looks, only: Option<&[u32]>) -> Self {
        let mut made =
            Made { vertices: vec![NONE; nodes.end()], edges: vec![NONE; nodes.end()], surfaces: vec![None; nodes.end()], stock: Stock::default() };
        let mut all = Self { shape: Shape::default(), bodies: Vec::new(), faces: Vec::new(), lost: Vec::new(), facets: Vec::new() };
        let mut faces: Vec<(u32, Node)> = faces(nodes).collect();
        faces.sort_by_key(|(body, _)| *body);
        let mut wires: Vec<(u32, Node)> = nodes.of(kind::EDGE).filter_map(|edge| Some((body_of_wire(edge)?, edge))).collect();
        wires.sort_by_key(|(body, _)| *body);
        let mut bodies: Vec<u32> = faces.iter().chain(&wires).map(|(body, _)| *body).collect();
        bodies.sort_unstable();
        bodies.dedup();
        bodies.retain(|body| only.is_none_or(|only| only.binary_search(body).is_ok()));
        let part = |list: &[(u32, Node)], body: u32| list.partition_point(|(of, _)| *of < body)..list.partition_point(|(of, _)| *of <= body);
        for body in bodies {
            all.shape.body();
            all.bodies.push(body);
            all.facets.push(Facets::default());
            for (_, face) in &faces[part(&faces, body)] {
                if !all.face(*face, looks, &mut made) {
                    all.lost.push(body);
                }
            }
            for (_, edge) in &wires[part(&wires, body)] {
                // Not one of a face that does not name its sides.
                if made.edges[edge.index as usize] == NONE {
                    let edge = all.edge(*edge, None, &mut made);
                    all.shape.wire(edge);
                }
            }
        }
        all
    }

    fn face(&mut self, face: Node, looks: &Looks, made: &mut Made) -> bool {
        let Some(on) = face.follow(Name::Surface) else { return false };
        if on.kind() == kind::MESH {
            return self.facets.last_mut().is_some_and(|facets| facets.add(on));
        }
        let slot = &mut made.surfaces[on.index as usize];
        if slot.is_none() {
            *slot = made.stock.simple_surface(on, DEEPEST).map(|(surface, is_turned)| (self.shape.surface(surface), is_turned));
        }
        let Some((surface, is_turned)) = *slot else { return false };
        let mut loops = Vec::new();
        let mut row = face.follow_to(Name::Loop, kind::LOOP);
        while let Some(next) = row.filter(|_| loops.len() <= made.edges.len()) {
            let mut sides = Vec::new();
            let first = next.follow_to(Name::Halfedge, kind::FIN);
            let mut fin = first;
            while let Some(side) = fin.filter(|_| sides.len() <= made.edges.len()) {
                if let Some(edge) = side.follow_to(Name::Edge, kind::EDGE) {
                    sides.push(Coedge::new(self.edge(edge, Some(side), made), side.letter(Name::Sense) == b'-'));
                }
                fin = side.follow_to(Name::Forward, kind::FIN).filter(|fin| Some(fin.index) != first.map(|first| first.index));
            }
            if !sides.is_empty() {
                loops.push(sides);
            }
            row = next.follow_to(Name::Next, kind::LOOP);
        }
        let color = looks.colors.get(&face.index).copied().unwrap_or_default();
        self.shape.face(surface, is_turned != (face.letter(Name::Sense) == b'-'), color);
        self.faces.push(face.index);
        loops.into_iter().for_each(|sides| self.shape.add_loop(sides));
        true
    }

    fn edge(&mut self, edge: Node, side: Option<Node>, made: &mut Made) -> u32 {
        let done = made.edges[edge.index as usize];
        if done != NONE {
            return done;
        }
        let fins = fins(edge.follow_to(Name::Halfedge, kind::FIN).or(side));
        let direct = edge.follow(Name::Curve).and_then(|curve| curves::curve(curve, &mut made.stock, DEEPEST));
        // An edge that only roughly fits has a curve on each of its faces,
        // which runs the way of that side.
        let of_side = |fin: &Node, stock: &mut Stock| {
            let found = curves::curve(fin.follow(Name::Curve)?, stock, DEEPEST)?;
            let reversed = found.reversed != (fin.letter(Name::Sense) == b'-');
            Some(Found { reversed, ..found })
        };
        let found = direct.or_else(|| fins.iter().flatten().find_map(|fin| of_side(fin, &mut made.stock)));
        let vertices = ends(&fins);
        let points = vertices.map(|vertex| vertex.and_then(place));
        let edge_made = match (found, points) {
            (Some(found), points) => self.round_edge(found, vertices, points, made),
            (None, _) => {
                let ends = [0, 1].map(|i| self.vertex(vertices[i].or(vertices[1 - i]), [0.0; 3], made));
                Edge { curve: NONE, ends, reversed: false, range: None }
            }
        };
        let number = self.shape.edge(edge_made);
        made.edges[edge.index as usize] = number;
        number
    }

    fn round_edge(&mut self, found: Found, vertices: [Option<Node>; 2], points: [Option<Point>; 2], made: &mut Made) -> Edge {
        let Found { curve, mut reversed, part } = found;
        // Without a vertex it is a whole round.
        let all = curve.range();
        let around = || curve.point(part.or(all).map_or(0.0, |range| range[0]));
        let mut range = None;
        if let Some([from, to]) = part {
            // A part may go on past where a closed curve ends and starts.
            let is_past = all.is_some_and(|all| [from, to].iter().any(|t| *t < all[0] - SMALL || *t > all[1] + SMALL));
            let is_past = is_past && curve.is_closed() && !matches!(curve, Curve::Ellipse { .. });
            let places = [from, to].map(|t| curve.point(t));
            if let (false, [Some(start), Some(end)]) = (is_past, points) {
                let as_is = distance(places[0], start) + distance(places[1], end);
                let turned = distance(places[1], start) + distance(places[0], end);
                if (as_is - turned).abs() > 1e-9 * (as_is + turned) {
                    reversed = turned < as_is;
                }
            }
            if is_past {
                reversed = reversed != (to < from);
            } else {
                range = Some(if reversed { [to, from] } else { [from, to] });
            }
        }
        let start = points[0].or(points[1]).unwrap_or_else(around);
        let ends = match vertices {
            [None, None] => [self.shape.vertex(start); 2],
            _ => [0, 1].map(|i| self.vertex(vertices[i].or(vertices[1 - i]), start, made)),
        };
        let curve = if let Curve::Line { .. } = curve { NONE } else { self.shape.curve(curve) };
        Edge { curve, ends, reversed, range }
    }

    fn vertex(&mut self, vertex: Option<Node>, other: Point, made: &mut Made) -> u32 {
        let Some(vertex) = vertex else { return self.shape.vertex(other) };
        let slot = &mut made.vertices[vertex.index as usize];
        if *slot == NONE {
            *slot = self.shape.vertex(place(vertex).unwrap_or(other));
        }
        *slot
    }
}

fn place(vertex: Node) -> Option<Point> {
    vertex.follow_to(Name::Point, kind::POINT).map(|point| millimetres(point.vector(Name::Position)))
}

/// A side of an edge in each direction, from any of its sides.
fn fins(first: Option<Node<'_>>) -> [Option<Node<'_>>; 2] {
    let mut found = [None; 2];
    let mut fin = first;
    // Where more than two faces meet, the sides form a ring.
    for _ in 0..64 {
        let Some(side) = fin else { break };
        let slot = &mut found[usize::from(side.letter(Name::Sense) == b'-')];
        slot.get_or_insert(side);
        fin = side.follow_to(Name::Other, kind::FIN).filter(|fin| Some(fin.index) != first.map(|first| first.index));
    }
    found
}

/// The vertices at the start and the end of an edge. A side has the vertex at
/// its own end.
fn ends<'a>([with, against]: &[Option<Node<'a>>; 2]) -> [Option<Node<'a>>; 2] {
    let at = |fin: &Option<Node<'a>>| fin.and_then(|fin| fin.follow_to(Name::Vertex, kind::VERTEX));
    let before = |fin: &Option<Node<'a>>| at(&fin.and_then(|fin| fin.follow_to(Name::Backward, kind::FIN)));
    [at(against).or_else(|| before(with)), at(with).or_else(|| before(against))]
}

fn body_of(face: Node) -> Option<u32> {
    let shell = face.follow_to(Name::Shell, kind::SHELL)?;
    body_of_shell(shell)
}

fn body_of_shell(shell: Node) -> Option<u32> {
    let body = shell.follow_to(Name::Body, kind::BODY);
    body.or_else(|| shell.follow_to(Name::Region, kind::REGION)?.follow_to(Name::Body, kind::BODY)).map(|body| body.index)
}

/// The body of an edge that no face has.
fn body_of_wire(edge: Node) -> Option<u32> {
    if fins(edge.follow_to(Name::Halfedge, kind::FIN)).iter().flatten().any(|fin| fin.follow(Name::Loop).is_some()) {
        return None;
    }
    let owner = edge.follow(Name::Owner)?;
    if owner.kind() == kind::BODY { Some(owner.index) } else { body_of_shell(owner) }
}
