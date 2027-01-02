//! Faces of trimmed surfaces (144, 143) and of solids (186) as one shape.
//!
//! Trimmed surfaces stand each on their own in IGES: two faces that meet have
//! a boundary curve each. Their ends are joined where they meet and the same
//! curve on both sides becomes one edge, so that faces meet without cracks and
//! seams are known as such.

use std::collections::HashMap;
use std::f64::consts::PI;
use std::ops::Range;
use std::rc::Rc;

use uniview_brep::math::{distance, dot, Point};
use uniview_brep::{Coedge, Curve, Edge, Shape, Surface, Trace, NONE};

use crate::file::Iges;
use crate::geometry::{copy, count, joined, number, token, Geometry, Lost, Matrix, Piece, Sheet};

/// What goes into one body of the shape.
pub enum Slot {
    /// Trimmed and untrimmed surfaces that stand each on their own.
    Surfaces(Vec<u32>),
    /// A solid (186).
    Solid(u32),
    /// A shell (514) outside a solid.
    Shell(u32),
    /// Curves that no surface has.
    Curves(Vec<u32>),
}

/// What became of the slots.
pub struct Built {
    pub shape: Shape,
    /// For each body, its shells if it is a solid.
    pub shells: Vec<Vec<Range<u32>>>,
    /// Faces in the file, and of them those that could not be read.
    pub faces: usize,
    pub lost: usize,
    /// Loose curves that could be read.
    pub curves: usize,
    /// Surface or curve types this reader does not know, found in faces.
    pub unknown: Vec<u16>,
}

/// A side of a face, before its ends are joined to those of other faces.
struct Part {
    piece: Piece,
    trace: Option<Candidate>,
}

/// A curve in the parameters of a surface, as the file gives it.
struct Candidate {
    entity: u32,
    /// Which piece of the entity, or `None` for all pieces joined.
    index: Option<usize>,
    piece: Piece,
}

/// A trimmed surface before its edges are known.
struct Pending {
    surface: Rc<Surface>,
    color: [u8; 4],
    loops: Vec<Vec<Part>>,
}

/// A side of a face with its edge known.
struct Use {
    edge: u32,
    reversed: bool,
    /// Where it starts and ends, in the direction of the loop.
    ends: [Point; 2],
    trace: Option<Candidate>,
}

pub struct Builder<'a> {
    iges: &'a Iges,
    geometry: Geometry<'a>,
    shape: Shape,
    faces: usize,
    lost: usize,
    unknown: Vec<u16>,
    /// Ends closer than this are one vertex.
    tolerance: f64,
    /// Points closer than this lie on the same curve or surface.
    near: f64,
    grid: HashMap<[i64; 3], Vec<u32>, Quick>,
    /// Edges by their vertices, with their points at a third and two thirds.
    by_ends: HashMap<(u32, u32), Vec<(u32, [Point; 2])>, Quick>,
}

/// Turns the parameters a file gives for a surface into those of the crate:
/// some writers swap U and V, or give angles in degrees.
fn maps() -> [Matrix; 8] {
    let degree = PI / 180.0;
    std::array::from_fn(|i| {
        let (swap, su, sv) = match i % 4 {
            0 => (i >= 4, 1.0, 1.0),
            1 => (i >= 4, degree, 1.0),
            2 => (i >= 4, degree, degree),
            _ => (i >= 4, 1.0, degree),
        };
        if swap {
            Matrix([[0.0, sv, 0.0, 0.0], [su, 0.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]])
        } else {
            Matrix([[su, 0.0, 0.0, 0.0], [0.0, sv, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]])
        }
    })
}

impl<'a> Builder<'a> {
    pub fn build(iges: &'a Iges, slots: &[Slot]) -> Built {
        let mut builder = Self {
            iges,
            geometry: Geometry::new(iges),
            shape: Shape::default(),
            faces: 0,
            lost: 0,
            unknown: Vec::new(),
            tolerance: 0.0,
            near: 0.0,
            grid: HashMap::default(),
            by_ends: HashMap::default(),
        };
        // First the faces of surfaces, to learn the size of the model.
        let mut pending: Vec<Vec<Pending>> = Vec::with_capacity(slots.len());
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        let mut grow = |p: Point| {
            if p.iter().all(|c| c.is_finite()) {
                for k in 0..3 {
                    low[k] = low[k].min(p[k]);
                    high[k] = high[k].max(p[k]);
                }
            }
        };
        for slot in slots {
            let mut faces = Vec::new();
            match slot {
                Slot::Surfaces(entities) => {
                    for &entity in entities {
                        builder.faces += 1;
                        match builder.pending(entity) {
                            Ok(face) => faces.push(face),
                            Err(lost) => builder.lose(lost),
                        }
                    }
                    for part in faces.iter().flat_map(|f: &Pending| f.loops.iter().flatten()) {
                        part.piece.ends().into_iter().for_each(&mut grow);
                    }
                }
                Slot::Curves(_) => {}
                Slot::Solid(entity) | Slot::Shell(entity) => {
                    for list in builder.vertex_lists(*entity) {
                        let p = iges.params(list);
                        let m = builder.geometry.own(*entity);
                        for i in 0..count(p, 0).min(p.len() / 3) {
                            grow(m.point([number(p, 1 + 3 * i), number(p, 2 + 3 * i), number(p, 3 + 3 * i)]));
                        }
                    }
                }
            }
            pending.push(faces);
        }
        let size = (0..3).map(|k| high[k] - low[k]).filter(|d| d.is_finite()).fold(0.0, f64::max);
        let size = if size > 0.0 { size } else { 1.0 };
        let resolution = iges.global.resolution;
        builder.tolerance = if resolution > 0.0 { resolution.clamp(size * 1e-8, size * 1e-5) } else { size * 1e-7 };
        builder.near = (builder.tolerance * 20.0).max(size * 1e-5);
        let mut shells = Vec::with_capacity(slots.len());
        let mut curves = 0;
        for (slot, faces) in slots.iter().zip(pending) {
            builder.shape.body();
            shells.push(match slot {
                Slot::Surfaces(_) => {
                    for face in faces {
                        builder.add_pending(face);
                    }
                    Vec::new()
                }
                Slot::Solid(entity) => builder.solid(*entity),
                Slot::Curves(entities) => {
                    curves += entities.iter().filter(|entity| builder.wire(**entity)).count();
                    Vec::new()
                }
                Slot::Shell(entity) => {
                    let m = builder.geometry.own(*entity);
                    builder.shell(*entity, &m, [0; 4]);
                    Vec::new()
                }
            });
        }
        Built { shape: builder.shape, shells, faces: builder.faces, lost: builder.lost, curves, unknown: builder.unknown }
    }

    /// Adds a curve without a surface. False if there is nothing to draw.
    fn wire(&mut self, entity: u32) -> bool {
        let iges = self.iges;
        let (mut pieces, mut matrix, mut curve) = (Vec::new(), Matrix::IDENTITY, entity);
        if iges.kind(entity) == 142 {
            // A curve on a surface also says where it runs in space.
            matrix = self.geometry.own(entity);
            curve = iges.pointer(token(iges.params(entity), 3));
        }
        if self.geometry.curve(curve, &matrix, &mut pieces).is_err() {
            return false;
        }
        let mut any = false;
        for piece in pieces {
            let ends = piece.ends();
            if !ends.iter().flatten().all(|c| c.is_finite()) {
                continue;
            }
            let [from, to] = piece.range;
            let ends = ends.map(|end| self.shape.vertex(end));
            let curve = self.shape.curve(piece.curve);
            let edge = self.shape.edge(Edge { curve, ends, reversed: from > to, range: Some([from, to]) });
            self.shape.wire(edge);
            any = true;
        }
        any
    }

    fn lose(&mut self, lost: Lost) {
        self.lost += 1;
        if let Lost::Unknown(kind) = lost {
            if !self.unknown.contains(&kind) {
                self.unknown.push(kind);
            }
        }
    }

    /// The colour of an entity: a number from 1 to 8 or a colour entity.
    pub fn color(iges: &Iges, entity: u32) -> [u8; 4] {
        let Some(entry) = iges.entries.get(entity as usize) else { return [0; 4] };
        match entry.color {
            1 => [32, 32, 32, 255],
            2 => [255, 0, 0, 255],
            3 => [0, 255, 0, 255],
            4 => [0, 0, 255, 255],
            5 => [255, 255, 0, 255],
            6 => [255, 0, 255, 255],
            7 => [0, 255, 255, 255],
            8 => [255, 255, 255, 255],
            value if value < 0 => {
                let pointer = iges.pointer(crate::file::Token::Number(-f64::from(value)));
                if iges.kind(pointer) != 314 {
                    return [0; 4];
                }
                let p = iges.params(pointer);
                let share = |i: usize| (number(p, i).clamp(0.0, 100.0) * 2.55).round() as u8;
                [share(0), share(1), share(2), 255]
            }
            _ => [0; 4],
        }
    }

    /// Reads a trimmed, bounded or plain surface.
    fn pending(&self, entity: u32) -> Result<Pending, Lost> {
        let iges = self.iges;
        let p = iges.params(entity);
        let pointer = |i: usize| iges.pointer(token(p, i));
        let m = self.geometry.own(entity);
        let mut color = Self::color(iges, entity);
        match iges.kind(entity) {
            144 => {
                let surface_entity = pointer(0);
                let sheet = self.geometry.surface(surface_entity, &m)?;
                if color == [0; 4] {
                    color = Self::color(iges, surface_entity);
                }
                let (outer, inner) = (number(p, 1) as i64, count(p, 2));
                let surface = Rc::new(sheet.surface);
                let mut loops = Vec::with_capacity(inner + 1);
                if outer == 0 {
                    loops.push(natural(&surface, sheet.range).ok_or(Lost::Broken)?);
                } else {
                    loops.push(self.boundary(pointer(3), &m, &surface)?);
                }
                for k in 0..inner {
                    loops.push(self.boundary(pointer(4 + k), &m, &surface)?);
                }
                Ok(Pending { surface, color, loops })
            }
            143 => {
                let surface_entity = pointer(1);
                let sheet = self.geometry.surface(surface_entity, &m)?;
                if color == [0; 4] {
                    color = Self::color(iges, surface_entity);
                }
                let surface = Rc::new(sheet.surface);
                let loops = (0..count(p, 2)).map(|k| self.bounded(pointer(3 + k), &m, &surface)).collect::<Result<Vec<_>, _>>()?;
                Ok(Pending { surface, color, loops })
            }
            108 if iges.entries[entity as usize].form == 1 => {
                let sheet = self.geometry.surface(entity, &Matrix::IDENTITY)?;
                let mut pieces = Vec::new();
                self.geometry.curve(pointer(4), &m, &mut pieces)?;
                let loops = vec![pieces.into_iter().map(|piece| Part { piece, trace: None }).collect()];
                Ok(Pending { surface: Rc::new(sheet.surface), color, loops })
            }
            _ => {
                // Its rim as edges meshes finer than a face without loops would.
                let Sheet { surface, range } = self.geometry.surface(entity, &Matrix::IDENTITY)?;
                let surface = Rc::new(surface);
                let loops = vec![natural(&surface, range).ok_or(Lost::Broken)?];
                Ok(Pending { surface, color, loops })
            }
        }
    }

    /// One boundary of a trimmed surface (142).
    fn boundary(&self, entity: u32, m: &Matrix, surface: &Rc<Surface>) -> Result<Vec<Part>, Lost> {
        let iges = self.iges;
        if iges.kind(entity) != 142 {
            return Err(Lost::Broken);
        }
        let p = iges.params(entity);
        let (on_surface, in_space) = (iges.pointer(token(p, 2)), iges.pointer(token(p, 3)));
        let mut model = Vec::new();
        let found = if in_space != NONE { self.geometry.curve(in_space, m, &mut model) } else { Ok(()) };
        if found.is_err() {
            model.clear();
        }
        let mut param = Vec::new();
        if on_surface != NONE {
            // Parameter curves have their own matrices, but not those of the surface.
            let _ = self.geometry.curve(on_surface, &Matrix::IDENTITY, &mut param);
        }
        if !model.is_empty() {
            let paired = param.len() == model.len();
            let mut param = param.into_iter();
            return Ok(model
                .into_iter()
                .enumerate()
                .map(|(i, piece)| {
                    let trace = param.next().filter(|_| paired).map(|piece| Candidate { entity: on_surface, index: Some(i), piece });
                    Part { piece, trace }
                })
                .collect());
        }
        if param.is_empty() {
            found?;
            return Err(Lost::Broken);
        }
        Ok(param.into_iter().enumerate().map(|(i, piece)| on(surface, on_surface, Some(i), piece)).collect())
    }

    /// One boundary of a bounded surface (141).
    fn bounded(&self, entity: u32, m: &Matrix, surface: &Rc<Surface>) -> Result<Vec<Part>, Lost> {
        let iges = self.iges;
        if iges.kind(entity) != 141 {
            return Err(Lost::Broken);
        }
        let p = iges.params(entity);
        let mut parts = Vec::new();
        let mut at = 4;
        for _ in 0..count(p, 3) {
            let (curve, sense, k) = (iges.pointer(token(p, at)), number(p, at + 1) as i64, count(p, at + 2));
            let first = if k > 0 { iges.pointer(token(p, at + 3)) } else { NONE };
            at += 3 + k;
            let mut model = Vec::new();
            if curve != NONE {
                self.geometry.curve(curve, m, &mut model)?;
            }
            let mut param = Vec::new();
            if first != NONE && k == 1 {
                let _ = self.geometry.curve(first, &Matrix::IDENTITY, &mut param);
            }
            let param = joined(param).map(|piece| Candidate { entity: first, index: None, piece });
            if model.is_empty() {
                match param {
                    Some(candidate) => parts.push(on(surface, candidate.entity, None, candidate.piece)),
                    None => return Err(Lost::Broken),
                }
                continue;
            }
            if sense == 2 {
                model.reverse();
                model.iter_mut().for_each(|piece| piece.range.reverse());
            }
            let piece = joined(model).ok_or(Lost::Broken)?;
            parts.push(Part { piece, trace: param });
        }
        Ok(parts)
    }

    /// Adds a trimmed surface, its sides joined to those already there.
    fn add_pending(&mut self, face: Pending) {
        let surface = self.shape.surface(face.surface.clone());
        let mut loops = Vec::with_capacity(face.loops.len());
        for parts in face.loops {
            let mut uses = Vec::with_capacity(parts.len());
            for part in parts {
                let ends = part.piece.ends();
                let [v0, v1] = ends.map(|p| self.vertex(p));
                let probe = part.piece.curve.point(part.piece.range[0] + (part.piece.range[1] - part.piece.range[0]) / 3.0);
                if v0 == v1 && distance(probe, ends[0]) <= self.tolerance {
                    continue;
                }
                let (edge, reversed) = self.edge(part.piece, [v0, v1]);
                uses.push(Use { edge, reversed, ends, trace: part.trace });
            }
            loops.push(uses);
        }
        self.add_face(surface, &face.surface, false, face.color, loops);
    }

    fn vertex(&mut self, p: Point) -> u32 {
        let cell = self.tolerance;
        let key = p.map(|c| (c / cell).floor().clamp(-1e15, 1e15) as i64);
        let near = |v: &&u32| distance(self.shape.vertices[**v as usize], p) <= cell;
        if let Some(v) = self.grid.get(&key).and_then(|found| found.iter().find(near)) {
            return *v;
        }
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    if let Some(found) = self.grid.get(&[key[0] + dx, key[1] + dy, key[2] + dz]) {
                        if let Some(v) = found.iter().find(|v| distance(self.shape.vertices[**v as usize], p) <= cell) {
                            return *v;
                        }
                    }
                }
            }
        }
        let v = self.shape.vertex(p);
        self.grid.entry(key).or_default().push(v);
        v
    }

    /// The edge of a piece, shared with an earlier face where it is the same
    /// curve between the same vertices; and whether the piece runs against it.
    fn edge(&mut self, piece: Piece, [v0, v1]: [u32; 2]) -> (u32, bool) {
        let key = (v0.min(v1), v0.max(v1));
        let [from, to] = piece.range;
        let probes = [1.0 / 3.0, 2.0 / 3.0].map(|share| piece.curve.eval(from + (to - from) * share));
        let points = probes.map(|p| p.0);
        // Most often the other face has the same curve, the other way round.
        for &(edge, [p, q]) in self.by_ends.get(&key).into_iter().flatten() {
            let ends = self.shape.edges[edge as usize].ends;
            let close = |a: Point, b: Point| distance(a, b) <= self.near;
            if [v0, v1] == [ends[1], ends[0]] && close(points[0], q) && close(points[1], p) {
                return (edge, true);
            }
            if [v0, v1] == ends && close(points[0], p) && close(points[1], q) {
                return (edge, false);
            }
        }
        for &(edge, _) in self.by_ends.get(&key).into_iter().flatten() {
            let Edge { curve, ends, range, .. } = self.shape.edges[edge as usize];
            let Some(their) = self.shape.curves.get(curve as usize) else { continue };
            let Some([a, b]) = range else { continue };
            let mut ways = Vec::with_capacity(2);
            for (point, slope) in probes {
                let t = their.parameter(point);
                let (at, along) = their.eval(t);
                if distance(at, point) > self.near || !inside(t, [a, b], matches!(their, Curve::Ellipse { .. })) {
                    ways.clear();
                    break;
                }
                ways.push(dot(along, slope) * (b - a) * (to - from) > 0.0);
            }
            if ways.len() == 2 && ways[0] == ways[1] {
                let reversed = !ways[0];
                if v0 == v1 || [v0, v1] == if reversed { [ends[1], ends[0]] } else { ends } {
                    return (edge, reversed);
                }
            }
        }
        let curve = self.shape.curve(piece.curve);
        let edge = self.shape.edge(Edge { curve, ends: [v0, v1], reversed: from > to, range: Some([from, to]) });
        self.by_ends.entry(key).or_default().push((edge, points));
        (edge, false)
    }

    /// Adds a face whose sides are known, with traces where they fit.
    fn add_face(&mut self, surface: u32, rc: &Rc<Surface>, reversed: bool, color: [u8; 4], loops: Vec<Vec<Use>>) {
        let map = self.map(rc, loops.iter().flatten());
        let mut coedges: Vec<Vec<Coedge>> = Vec::with_capacity(loops.len());
        for uses in loops {
            let mut row = Vec::with_capacity(uses.len());
            for side in uses {
                let mut coedge = Coedge::new(side.edge, side.reversed);
                if let (Some(map), Some(candidate)) = (map, side.trace) {
                    if let Some(trace) = self.trace(rc, &map, candidate, side.ends, side.reversed) {
                        coedge.trace = self.shape.trace(trace);
                    }
                }
                row.push(coedge);
            }
            coedges.push(row);
        }
        self.shape.face(surface, reversed, color);
        for row in coedges {
            if !row.is_empty() {
                self.shape.add_loop(row);
            }
        }
    }

    /// Which way the parameters of the face's traces are meant, judged by
    /// the first trace whose ends land on those of its side.
    fn map<'u>(&self, surface: &Surface, mut uses: impl Iterator<Item = &'u Use>) -> Option<Matrix> {
        let side = uses.find(|u| u.trace.is_some())?;
        let candidate = side.trace.as_ref()?;
        let [a, b] = candidate.piece.ends();
        maps().into_iter().find(|map| {
            let [p, q] = [a, b].map(|uv| {
                let uv = map.point(uv);
                surface.eval(uv[0], uv[1]).point
            });
            let fits = |x: Point, y: Point| distance(p, x) <= self.near * 10.0 && distance(q, y) <= self.near * 10.0;
            fits(side.ends[0], side.ends[1]) || fits(side.ends[1], side.ends[0])
        })
    }

    /// The trace of a side, if its ends land where the side's do.
    fn trace(&self, surface: &Surface, map: &Matrix, candidate: Candidate, ends: [Point; 2], reversed: bool) -> Option<Trace> {
        let piece = if *map == Matrix::IDENTITY {
            candidate.piece
        } else {
            let mut pieces = Vec::new();
            self.geometry.curve(candidate.entity, map, &mut pieces).ok()?;
            match candidate.index {
                Some(i) => pieces.into_iter().nth(i)?,
                None => joined(pieces)?,
            }
        };
        let [p, q] = piece.ends().map(|uv| surface.eval(uv[0], uv[1]).point);
        let close = self.near * 10.0;
        let [from, to] = piece.range;
        // Parameters along the loop, then along the edge.
        let along = if distance(p, ends[0]) <= close && distance(q, ends[1]) <= close {
            [from, to]
        } else if distance(q, ends[0]) <= close && distance(p, ends[1]) <= close {
            [to, from]
        } else {
            return None;
        };
        let range = if reversed { [along[1], along[0]] } else { along };
        Some(Trace { curve: piece.curve, range })
    }

    /// The vertex lists (502) a solid or shell uses.
    fn vertex_lists(&self, entity: u32) -> Vec<u32> {
        let mut lists = Vec::new();
        for shell in self.shells_of(entity) {
            for face in self.faces_of(shell.0) {
                for loop_ in self.loops_of(face.0) {
                    let p = self.iges.params(loop_);
                    let mut at = 1;
                    for _ in 0..count(p, 0) {
                        let (kind, list, k) = (number(p, at) as i64, self.iges.pointer(token(p, at + 1)), count(p, at + 4));
                        at += 5 + 2 * k;
                        let list = if kind == 1 { list } else { self.edge_list_vertices(list) };
                        if list != NONE && !lists.contains(&list) {
                            lists.push(list);
                        }
                    }
                }
            }
        }
        lists
    }

    fn edge_list_vertices(&self, list: u32) -> u32 {
        if self.iges.kind(list) != 504 {
            return NONE;
        }
        self.iges.pointer(token(self.iges.params(list), 2))
    }

    /// The shells of a solid (186) with their orientation, or a shell alone.
    fn shells_of(&self, entity: u32) -> Vec<(u32, bool)> {
        let iges = self.iges;
        let p = iges.params(entity);
        match iges.kind(entity) {
            186 => {
                let mut shells = vec![(iges.pointer(token(p, 0)), number(p, 1) != 0.0)];
                shells.extend((0..count(p, 2)).map(|k| (iges.pointer(token(p, 3 + 2 * k)), number(p, 4 + 2 * k) != 0.0)));
                shells.retain(|s| iges.kind(s.0) == 514);
                shells
            }
            514 => vec![(entity, true)],
            _ => Vec::new(),
        }
    }

    fn faces_of(&self, shell: u32) -> Vec<(u32, bool)> {
        let p = self.iges.params(shell);
        (0..count(p, 0).min(p.len() / 2)).map(|k| (self.iges.pointer(token(p, 1 + 2 * k)), number(p, 2 + 2 * k) != 0.0)).filter(|f| self.iges.kind(f.0) == 510).collect()
    }

    fn loops_of(&self, face: u32) -> Vec<u32> {
        let p = self.iges.params(face);
        (0..count(p, 1)).map(|k| self.iges.pointer(token(p, 3 + k))).filter(|l| self.iges.kind(*l) == 508).collect()
    }

    /// Adds the shells of a solid and returns which faces each one has.
    fn solid(&mut self, entity: u32) -> Vec<Range<u32>> {
        let m = self.geometry.own(entity);
        let color = Self::color(self.iges, entity);
        let mut ranges = Vec::new();
        let mut vertices = HashMap::new();
        let mut edges = HashMap::new();
        for (shell, _) in self.shells_of(entity) {
            let start = self.shape.faces.len() as u32;
            self.shell_with(shell, &m, color, &mut vertices, &mut edges);
            ranges.push(start..self.shape.faces.len() as u32);
        }
        ranges
    }

    fn shell(&mut self, shell: u32, m: &Matrix, color: [u8; 4]) {
        self.shell_with(shell, m, color, &mut HashMap::new(), &mut HashMap::new());
    }

    fn shell_with(&mut self, shell: u32, m: &Matrix, color: [u8; 4], vertices: &mut HashMap<(u32, usize), u32>, edges: &mut HashMap<(u32, usize), u32>) {
        let m = m.then(&self.geometry.own(shell));
        let shell_color = Some(Self::color(self.iges, shell)).filter(|c| *c != [0; 4]).unwrap_or(color);
        for (face, agrees) in self.faces_of(shell) {
            self.faces += 1;
            if let Err(lost) = self.solid_face(face, !agrees, &m, shell_color, vertices, edges) {
                self.lose(lost);
            }
        }
    }

    fn solid_face(
        &mut self,
        face: u32,
        reversed: bool,
        m: &Matrix,
        color: [u8; 4],
        vertices: &mut HashMap<(u32, usize), u32>,
        edges: &mut HashMap<(u32, usize), u32>,
    ) -> Result<(), Lost> {
        let iges = self.iges;
        let p = iges.params(face);
        let m = m.then(&self.geometry.own(face));
        let surface_entity = iges.pointer(token(p, 0));
        let sheet = self.geometry.surface(surface_entity, &m)?;
        let own = Self::color(iges, face);
        let color = [own, Self::color(iges, surface_entity), color].into_iter().find(|c| *c != [0; 4]).unwrap_or([0; 4]);
        let rc = Rc::new(sheet.surface);
        let mut loops = Vec::new();
        for loop_ in self.loops_of(face) {
            let p = iges.params(loop_);
            let mut at = 1;
            let mut uses = Vec::new();
            for _ in 0..count(p, 0) {
                let (kind, list, index, agrees, k) =
                    (number(p, at) as i64, iges.pointer(token(p, at + 1)), number(p, at + 2) as i64, number(p, at + 3) != 0.0, count(p, at + 4));
                let first = if k > 0 { iges.pointer(token(p, at + 6)) } else { NONE };
                at += 5 + 2 * k;
                if kind != 0 || index < 1 {
                    continue;
                }
                let index = index as usize;
                let Some((edge, ends)) = self.solid_edge(list, index, &m, vertices, edges) else { return Err(Lost::Broken) };
                let ends = if agrees { ends } else { [ends[1], ends[0]] };
                let mut param = Vec::new();
                if first != NONE {
                    let _ = self.geometry.curve(first, &Matrix::IDENTITY, &mut param);
                }
                let trace = joined(param).map(|piece| Candidate { entity: first, index: None, piece });
                uses.push(Use { edge, reversed: !agrees, ends, trace });
            }
            loops.push(uses);
        }
        let surface = self.shape.surface(rc.clone());
        self.add_face(surface, &rc, reversed, color, loops);
        Ok(())
    }

    /// The edge `index` of an edge list (504) and the points of its ends.
    fn solid_edge(
        &mut self,
        list: u32,
        index: usize,
        m: &Matrix,
        vertices: &mut HashMap<(u32, usize), u32>,
        edges: &mut HashMap<(u32, usize), u32>,
    ) -> Option<(u32, [Point; 2])> {
        let iges = self.iges;
        if iges.kind(list) != 504 || index > count(iges.params(list), 0) {
            return None;
        }
        let p = iges.params(list);
        let at = 1 + 5 * (index - 1);
        let mut vertex = |this: &mut Self, list: u32, index: i64| -> Option<u32> {
            if iges.kind(list) != 502 || index < 1 {
                return None;
            }
            let index = index as usize;
            if let Some(v) = vertices.get(&(list, index)) {
                return Some(*v);
            }
            let q = iges.params(list);
            if index > count(q, 0) {
                return None;
            }
            let point = m.point([number(q, 3 * index - 2), number(q, 3 * index - 1), number(q, 3 * index)]);
            let v = this.shape.vertex(point);
            vertices.insert((list, index), v);
            Some(v)
        };
        let start = vertex(self, iges.pointer(token(p, at + 1)), number(p, at + 2) as i64)?;
        let end = vertex(self, iges.pointer(token(p, at + 3)), number(p, at + 4) as i64)?;
        let ends = [start, end].map(|v| self.shape.vertices[v as usize]);
        if let Some(edge) = edges.get(&(list, index)) {
            return Some((*edge, ends));
        }
        let mut pieces = Vec::new();
        self.geometry.curve(iges.pointer(token(p, at)), m, &mut pieces).ok()?;
        let edge = match joined(pieces) {
            Some(piece) => {
                let [a, b] = piece.ends();
                let [from, to] = piece.range;
                let fits = |x: Point, y: Point| distance(x, ends[0]) <= self.near && distance(y, ends[1]) <= self.near;
                let range = if fits(a, b) {
                    Some([from, to])
                } else if fits(b, a) {
                    Some([to, from])
                } else {
                    None
                };
                let curve = self.shape.curve(piece.curve);
                self.shape.edge(Edge { curve, ends: [start, end], reversed: range.is_some_and(|[a, b]| a > b), range })
            }
            None => self.shape.edge(Edge { curve: NONE, ends: [start, end], reversed: false, range: None }),
        };
        edges.insert((list, index), edge);
        Some((edge, ends))
    }
}

/// A hasher for keys of a few integers, which need no defence against
/// crafted collisions and are hashed millions of times.
#[derive(Default, Clone, Copy)]
struct Quick;

impl std::hash::BuildHasher for Quick {
    type Hasher = QuickHasher;
    fn build_hasher(&self) -> QuickHasher {
        QuickHasher(0)
    }
}

struct QuickHasher(u64);

impl std::hash::Hasher for QuickHasher {
    fn finish(&self) -> u64 {
        self.0
    }
    fn write(&mut self, bytes: &[u8]) {
        for chunk in bytes.chunks(8) {
            let mut word = [0u8; 8];
            word[..chunk.len()].copy_from_slice(chunk);
            self.write_u64(u64::from_le_bytes(word));
        }
    }
    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(5) ^ value).wrapping_mul(0x51_7c_c1_b7_27_22_0a_95);
    }
    fn write_u32(&mut self, value: u32) {
        self.write_u64(u64::from(value));
    }
    fn write_i64(&mut self, value: i64) {
        self.write_u64(value as u64);
    }
}

/// Whether a parameter is between two others; on an ellipse also a round later.
fn inside(t: f64, [a, b]: [f64; 2], periodic: bool) -> bool {
    let (low, high) = (a.min(b), a.max(b));
    let slack = 1e-9 * (high - low).abs().max(1.0);
    let t = if periodic { low + (t - low).rem_euclid(std::f64::consts::TAU) } else { t };
    t >= low - slack && t <= high + slack || periodic && t - std::f64::consts::TAU >= low - slack
}

/// A side given only on the surface.
fn on(surface: &Rc<Surface>, entity: u32, index: Option<usize>, piece: Piece) -> Part {
    let trace = Candidate { entity, index, piece: Piece { curve: copy(&piece.curve), range: piece.range } };
    let curve = Curve::OnSurface { surface: surface.clone(), curve: Box::new(piece.curve) };
    Part { piece: Piece { curve, range: piece.range }, trace: Some(trace) }
}

/// The rim of a surface where its parameters end, for a trimmed surface
/// whose outer boundary is that of the surface.
fn natural(surface: &Rc<Surface>, [[u0, u1], [v0, v1]]: [[f64; 2]; 2]) -> Option<Vec<Part>> {
    if ![u0, u1, v0, v1].iter().all(|v| v.is_finite()) || u0 >= u1 || v0 >= v1 {
        return None;
    }
    let corners = [[u0, v0], [u1, v0], [u1, v1], [u0, v1]];
    Some(
        (0..4)
            .map(|i| {
                let (a, b) = (corners[i], corners[(i + 1) % 4]);
                let line = Curve::Line { origin: [a[0], a[1], 0.0], direction: [b[0] - a[0], b[1] - a[1], 0.0] };
                on(surface, NONE, None, Piece { curve: line, range: [0.0, 1.0] })
            })
            .collect(),
    )
}
