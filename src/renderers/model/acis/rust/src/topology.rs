//! From the bodies of a file down to their edges.

use uniview_brep::math::Point;
use uniview_brep::{Coedge, Curve, Edge, Surface, Trace, Shape, NONE};
use uniview_model::Placement;

use crate::attributes;
use crate::geometry::{Chart, Reader};
use crate::stream::{Cursor, Stream, Token};

/// Not looked at yet.
const NEW: u32 = u32::MAX - 1;

/// A body of a file. Its number in the shape is its place in the list.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Body {
    pub name: Option<String>,
    /// Number by which other files name the body.
    pub key: Option<i64>,
    /// Where the body is, for the shape holds it before it was moved. Lengths
    /// are in the unit of the file.
    pub placement: Option<Placement>,
    /// Faces in the file, and those of them whose surface cannot be read.
    pub faces: u32,
    pub unread: u32,
}

/// What a file holds.
#[derive(Default)]
pub struct Model {
    pub shape: Shape,
    pub bodies: Vec<Body>,
    /// For each face of the shape the number by which other files name it.
    pub face_keys: Vec<i64>,
    /// For each face the record it was read from.
    pub face_records: Vec<u32>,
    /// Links that lead in circles made the reader give up before the end.
    pub unfinished: bool,
}

impl Model {
    /// For each face the text that an attribute of this name gives it.
    pub fn face_texts<'a>(&self, stream: &'a Stream, name: &[u8]) -> Vec<Option<&'a [u8]>> {
        let text = |record: &u32| attributes::text(stream, stream.fields(*record as usize)?.reference()?, name);
        self.face_records.iter().map(text).collect()
    }
}

struct Builder<'a> {
    stream: &'a Stream<'a>,
    reader: Reader<'a>,
    model: Model,
    /// What became of each record: the number of its point, curve, surface or
    /// edge in the shape.
    built: Vec<u32>,
    /// For each surface how its parameters run, and whether its front is on
    /// the other side.
    charts: Vec<(Chart, bool)>,
    /// Links that may still be followed, for a file can link in circles.
    links: usize,
}

/// The fields that every record begins with.
struct Head {
    attributes: Option<usize>,
    key: i64,
}

fn skip_ints(c: &mut Cursor) -> Option<i64> {
    let mut first = None;
    while let Some(value) = c.take(|token| if let Token::Int(value) = token { Some(value) } else { None }) {
        first = first.or(Some(value));
    }
    first
}

fn head(c: &mut Cursor) -> Option<Head> {
    let attributes = c.reference()?;
    let mut key = -1;
    if c.stream.version >= 700 {
        key = skip_ints(c).unwrap_or(-1);
        c.reference()?;
    }
    Some(Head { attributes, key })
}

/// Reads all bodies, or the faces of a file without bodies.
pub fn read(stream: &Stream) -> Model {
    let count = stream.len();
    let mut builder = Builder {
        stream,
        reader: Reader::new(stream),
        model: Model::default(),
        built: vec![NEW; count],
        charts: Vec::new(),
        links: 64 + count * 8,
    };
    for record in 0..count {
        if stream.class(record) == b"body" {
            builder.body(record);
        }
    }
    if builder.model.bodies.is_empty() {
        builder.loose(count);
    }
    builder.model.unfinished = builder.links == 0;
    builder.model
}

impl<'a> Builder<'a> {
    /// Opens a record if it is of one of these classes, at its first own field.
    fn open(&mut self, record: Option<usize>, classes: &[&[u8]]) -> Option<(Cursor<'a>, Head)> {
        self.links = self.links.checked_sub(1)?;
        let record = record?;
        if !classes.contains(&self.stream.class(record)) {
            return None;
        }
        let mut c = self.stream.fields(record)?;
        let head = head(&mut c)?;
        Some((c, head))
    }

    /// What a record became, if that is known.
    fn known(&self, record: usize) -> Option<Option<u32>> {
        match *self.built.get(record)? {
            NEW => None,
            NONE => Some(None),
            number => Some(Some(number)),
        }
    }

    fn body(&mut self, record: usize) {
        self.model.shape.body();
        self.model.bodies.push(Body::default());
        // A body that breaks off is shown as far as it goes.
        self.fill_body(record);
    }

    fn fill_body(&mut self, record: usize) -> Option<()> {
        let (mut c, head) = self.open(Some(record), &[b"body"])?;
        skip_ints(&mut c);
        let (lump, wire, placement) = (c.reference()?, c.reference()?, c.reference().flatten());
        let found = attributes::read(self.stream, head.attributes);
        let placement = placement.and_then(|record| self.placement(record));
        let body = self.model.bodies.last_mut()?;
        (body.name, body.placement, body.key) = (found.name, placement, (head.key >= 0).then_some(head.key));
        let mut next = lump;
        while let Some((mut c, head)) = self.open(next, &[b"lump"]) {
            let (following, shell) = (c.reference()?, c.reference()?);
            let color = attributes::read(self.stream, head.attributes).color.or(found.color);
            self.shells(shell, color);
            next = following;
        }
        self.wires(wire);
        Some(())
    }

    fn placement(&mut self, record: usize) -> Option<Placement> {
        let (mut c, _) = self.open(Some(record), &[b"transform"])?;
        let columns = [c.point()?, c.point()?, c.point()?];
        let (shift, size) = (c.point()?, c.real()?);
        let same = columns == [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]] && shift == [0.0; 3] && size == 1.0;
        (!same && size != 0.0).then(|| [0, 1, 2].map(|k| [columns[0][k] * size, columns[1][k] * size, columns[2][k] * size, shift[k]]))
    }

    fn shells(&mut self, first: Option<usize>, color: Option<[u8; 4]>) -> Option<()> {
        let mut next = first;
        while let Some((mut c, head)) = self.open(next, &[b"shell"]) {
            let (following, subshell, face) = (c.reference()?, c.reference()?, c.reference()?);
            let wire = if self.stream.version >= 107 { c.reference().flatten() } else { None };
            let color = attributes::read(self.stream, head.attributes).color.or(color);
            self.faces(face, color);
            self.subshells(subshell, color, 0);
            self.wires(wire);
            next = following;
        }
        Some(())
    }

    fn subshells(&mut self, first: Option<usize>, color: Option<[u8; 4]>, depth: u32) -> Option<()> {
        let mut next = first.filter(|_| depth < 100);
        while let Some((mut c, _)) = self.open(next, &[b"subshell"]) {
            c.reference()?;
            let (following, child, face) = (c.reference()?, c.reference()?, c.reference()?);
            let wire = c.reference().flatten();
            self.faces(face, color);
            self.subshells(child, color, depth + 1);
            self.wires(wire);
            next = following;
        }
        Some(())
    }

    fn faces(&mut self, first: Option<usize>, color: Option<[u8; 4]>) {
        let mut next = first;
        while let Some(record) = next.filter(|record| self.built.get(*record) == Some(&NEW)) {
            next = self.face(record, color).flatten();
        }
    }

    /// Adds a face and returns the one after it.
    fn face(&mut self, record: usize, color: Option<[u8; 4]>) -> Option<Option<usize>> {
        let (mut c, head) = self.open(Some(record), &[b"face"])?;
        let (following, first) = (c.reference()?, c.reference()?);
        (c.reference()?, c.reference()?);
        let (surface, reversed) = (c.reference()?, c.flag().unwrap_or(false));
        self.built[record] = NONE;
        self.model.bodies.last_mut()?.faces += 1;
        let Some((surface, chart, flipped)) = surface.and_then(|surface| self.surface(surface)) else {
            self.model.bodies.last_mut()?.unread += 1;
            return Some(following);
        };
        let color = attributes::read(self.stream, head.attributes).color.or(color).unwrap_or([0; 4]);
        self.model.shape.face(surface, reversed != flipped, color);
        self.model.face_keys.push(head.key);
        self.model.face_records.push(record as u32);
        // Round surfaces find the place of a point by themselves.
        let chart = match &*self.model.shape.surfaces[surface as usize] {
            Surface::Plane(_) | Surface::Cylinder { .. } | Surface::Cone { .. } | Surface::Sphere { .. } | Surface::Torus { .. } => None,
            _ => Some(chart),
        };
        let mut next = first;
        while let Some((mut c, _)) = self.open(next, &[b"loop"]) {
            let Some((after, coedge)) = c.reference().zip(c.reference()) else { break };
            let coedges = self.ring(coedge, chart);
            if !coedges.is_empty() {
                self.model.shape.add_loop(coedges);
            }
            next = after;
        }
        Some(following)
    }

    fn surface(&mut self, record: usize) -> Option<(u32, Chart, bool)> {
        let number = match self.known(record) {
            Some(known) => known?,
            None => {
                *self.built.get_mut(record)? = NONE;
                let mut c = self.stream.fields(record)?;
                head(&mut c)?;
                let carrier = self.reader.surface(&mut c, self.stream.class(record), false)?;
                let number = self.model.shape.surface(carrier.surface);
                self.built[record] = number;
                self.charts.push((carrier.chart, carrier.flipped));
                number
            }
        };
        let (chart, flipped) = *self.charts.get(number as usize)?;
        Some((number, chart, flipped))
    }

    /// The coedges that follow each other from `first` on.
    fn ring(&mut self, first: Option<usize>, chart: Option<Chart>) -> Vec<Coedge> {
        let mut coedges = Vec::new();
        let (mut next, mut mark, mut steps) = (first, first, 0u32);
        while let Some((mut c, _)) = self.open(next, &[b"coedge", b"tcoedge"]) {
            let mut fields = || {
                let following = c.reference()?;
                (c.reference()?, c.reference()?);
                let (edge, reversed) = (c.reference()?, c.flag()?);
                c.reference()?;
                skip_ints(&mut c);
                Some((following, edge, reversed, c.reference().flatten()))
            };
            let Some((following, edge, reversed, flat)) = fields() else { break };
            if let Some(edge) = edge.and_then(|edge| self.edge(edge)) {
                let trace = chart.zip(flat).and_then(|(chart, flat)| self.trace(edge, reversed, flat, chart)).unwrap_or(NONE);
                coedges.push(Coedge { edge, reversed, trace });
            }
            // Where wires branch or end, the last coedges lead to each other
            // and never back to the first.
            steps += 1;
            if steps.is_power_of_two() {
                mark = next;
            }
            next = following;
            if next == first || next == mark {
                break;
            }
        }
        coedges
    }

    /// The place of an edge on a face, from a pcurve record.
    fn trace(&mut self, edge: u32, reversed: bool, flat: usize, chart: Chart) -> Option<u32> {
        let stream = self.stream;
        let edge = self.model.shape.edges[edge as usize];
        let range = edge.range?;
        if stream.class(flat) != b"pcurve" {
            return None;
        }
        let fields = |record| {
            let mut c = stream.fields(record)?;
            head(&mut c).map(|_| c)
        };
        let found = self.reader.flat_curve(fields(flat)?, chart, fields)?;
        // The range counts as the curve does, but a side of a face as the edge.
        let backwards = !found.of_edge && edge.reversed != reversed;
        let sign = if backwards { -found.sign } else { found.sign };
        Some(self.model.shape.trace(Trace { curve: Curve::Nurbs(found.curve), range: range.map(|t| t * sign) }))
    }

    /// The number of an edge. Edges that are a single point have none.
    fn edge(&mut self, record: usize) -> Option<u32> {
        if let Some(known) = self.known(record) {
            return known;
        }
        *self.built.get_mut(record)? = NONE;
        let (mut c, _) = self.open(Some(record), &[b"edge", b"tedge"])?;
        let start = c.reference()?;
        let from = if self.stream.version >= 500 { c.real() } else { None };
        let end = c.reference()?;
        let to = if from.is_some() { c.real() } else { None };
        c.reference()?;
        let (curve, reversed) = (c.reference()?, c.flag().unwrap_or(false));
        let curve = curve.map_or(NONE, |curve| self.curve(curve));
        if curve == NONE && start == end {
            return None;
        }
        let ends = [self.vertex(start?)?, self.vertex(end?)?];
        // A reversed edge counts its parameters down the curve from minus.
        let range = from.zip(to).map(|(from, to)| if reversed { [-from, -to] } else { [from, to] });
        let curve_range = self.model.shape.curves.get(curve as usize).filter(|c| !matches!(c, Curve::Ellipse { .. })).and_then(Curve::range);
        let range = range.filter(|range| curve != NONE && {
            // Past the place where a curve closes the vertices tell more.
            let past = |[low, high]: [f64; 2]| range.iter().any(|t| *t < low - 1e-6 * (high - low) || *t > high + 1e-6 * (high - low));
            range[0] != range[1] && !curve_range.is_some_and(past)
        });
        let number = self.model.shape.edge(Edge { curve, ends, reversed, range });
        self.built[record] = number;
        Some(number)
    }

    fn vertex(&mut self, record: usize) -> Option<u32> {
        if let Some(known) = self.known(record) {
            return known;
        }
        let (mut c, _) = self.open(Some(record), &[b"vertex", b"tvertex"])?;
        c.reference()?;
        skip_ints(&mut c);
        let point = c.reference()?;
        let point: Point = self.open(point, &[b"point"])?.0.point()?;
        let number = self.model.shape.vertex(point);
        self.built[record] = number;
        Some(number)
    }

    fn curve(&mut self, record: usize) -> u32 {
        if let Some(known) = self.known(record) {
            return known.unwrap_or(NONE);
        }
        let read = || {
            let mut c = self.stream.fields(record)?;
            head(&mut c)?;
            self.reader.curve(&mut c, self.stream.class(record))
        };
        let number = read().map_or(NONE, |curve| self.model.shape.curve(curve));
        if let Some(built) = self.built.get_mut(record) {
            *built = number;
        }
        number
    }

    fn wires(&mut self, first: Option<usize>) -> Option<()> {
        let mut next = first;
        while let Some((mut c, _)) = self.open(next, &[b"wire"]) {
            let (following, coedge) = (c.reference()?, c.reference()?);
            for coedge in self.ring(coedge, None) {
                self.model.shape.wire(coedge.edge);
            }
            next = following;
        }
        Some(())
    }

    /// Shows faces that were saved without a body.
    fn loose(&mut self, count: usize) {
        self.model.shape.body();
        self.model.bodies.push(Body::default());
        for record in 0..count {
            if self.stream.class(record) == b"face" && self.built[record] == NEW {
                self.face(record, None);
            }
        }
        if self.model.shape.faces.is_empty() {
            self.model.bodies.clear();
        }
    }
}

