//! Puts the objects of a file together: one part per object, and one per
//! object of a block wherever the block is placed.

use std::collections::{BTreeMap, HashMap};

use uniview_brep::{Curve, Limits};
use uniview_model::{Mesh, Node, Placement, Scene, DEFAULT_COLOR};

use crate::archive::Uuid;
use crate::document::{Document, Record};
use crate::{brep, extrusion, mesh, shapes, solid, subd, ReadError};

/// Parts beyond this are left out: the viewer could not show them.
const MAX_NODES: usize = 200_000;
/// Blocks in blocks in blocks: deeper ones are left out.
const DEPTH: usize = 32;
/// What Rhino calls the type of all kinds of curves.
const CURVE: u32 = 0x4;
/// Curves are as smooth in every size.
const SMOOTH: Limits = Limits { chord: 1e9, angle: 0.1 };

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Mesh,
    Solid,
    Extrusion,
    SubD,
    Placed,
    Curve,
    Other,
}

fn kind(record: &Record) -> Kind {
    match record.object.class {
        0x4ED7_D4E4 => Kind::Mesh,
        // Solids had other names in older files.
        0x60B5_DBC5 | 0x0705_FDEF | 0x2D4C_FEDB | 0xF06F_C243 => Kind::Solid,
        0x36F5_3175 => Kind::Extrusion,
        0xF09B_A4D9 => Kind::SubD,
        0xF9CF_B638 => Kind::Placed,
        _ if record.kind == CURVE => Kind::Curve,
        _ => Kind::Other,
    }
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Mesh => "Mesh",
            Self::Solid => "Body",
            Self::Extrusion => "Extrusion",
            Self::SubD => "SubD",
            Self::Placed => "Block",
            Self::Curve => "Curves",
            Self::Other => "Object",
        }
    }
}

pub fn build(document: &Document) -> Result<Scene, ReadError> {
    let by_id: HashMap<_, _> =
        document.records.iter().enumerate().filter(|(_, r)| kind(r) != Kind::Other).map(|(i, r)| (r.attributes.id, i)).collect();
    let find = |members: &[Uuid]| members.iter().filter_map(|id| by_id.get(id).copied()).collect();
    let members = document.blocks.iter().map(|(id, block)| (*id, find(&block.members))).collect();
    let mut builder = Builder { document, scene: Scene::default(), members, shapes: Vec::new(), curves: BTreeMap::new(), counts: HashMap::new(), cut: false };
    let root = builder.scene.add_node(Node::new("Model", None));
    for (i, record) in document.records.iter().enumerate() {
        if !record.attributes.in_block && !record.attributes.on_sheet {
            builder.place(root, i, None, &mut Vec::new());
        }
    }
    builder.draw();
    let unread = builder.draw_curves();
    let mut scene = builder.scene;
    scene.version = "Rhino".to_owned();
    if scene.nodes.iter().all(|n| n.meshes.is_empty() && n.missing.is_none()) {
        return Err(ReadError::Empty);
    }
    scene.notes.extend(left_out(document, unread));
    Ok(scene)
}

struct Builder<'a> {
    document: &'a Document<'a>,
    scene: Scene,
    /// The records each block is made of.
    members: HashMap<Uuid, Vec<usize>>,
    /// Parts with the record they show.
    shapes: Vec<(u32, usize)>,
    /// The curves of a part or the model, which share one line of the tree.
    curves: BTreeMap<u32, Vec<usize>>,
    /// How many objects of a kind have no name.
    counts: HashMap<&'static str, usize>,
    /// Parts were left out.
    cut: bool,
}

impl<'a> Builder<'a> {
    /// Adds a record as a part of `parent`; `block` is the colour of the block
    /// it belongs to.
    fn place(&mut self, parent: u32, index: usize, block: Option<[u8; 4]>, path: &mut Vec<Uuid>) {
        let record = &self.document.records[index];
        let kind = kind(record);
        if kind == Kind::Other {
            return;
        }
        if self.scene.nodes.len() >= MAX_NODES {
            self.cut = true;
            return;
        }
        let attributes = &record.attributes;
        if kind == Kind::Curve {
            if self.document.visible(attributes) {
                self.curves.entry(parent).or_default().push(index);
            }
            return;
        }
        let mut node = Node::new(attributes.name.trim(), Some(parent));
        node.color = self.document.color(attributes, block);
        node.visible = self.document.visible(attributes);
        if kind != Kind::Placed {
            if node.name.is_empty() {
                node.name = self.number(kind);
            }
            let node = self.scene.add_node(node);
            self.shapes.push((node, index));
            return;
        }
        let Some((id, placement)) = read_reference(record, self.document.scale) else { return };
        let Some(definition) = self.document.blocks.get(&id) else { return };
        if path.contains(&id) || path.len() >= DEPTH {
            return;
        }
        if node.name.is_empty() {
            node.name = definition.name.trim().to_owned();
        }
        if node.name.is_empty() {
            node.name = self.number(kind);
        }
        node.placement = placement;
        if definition.members.is_empty() {
            node.missing = definition.file.as_deref().and_then(|f| f.rsplit(['/', '\\']).next()).map(str::to_owned);
        }
        let color = node.color.take();
        let node = self.scene.add_node(node);
        path.push(id);
        for index in self.members.get(&id).cloned().unwrap_or_default() {
            self.place(node, index, color, path);
        }
        path.pop();
    }

    fn number(&mut self, kind: Kind) -> String {
        let count = self.counts.entry(kind.name()).or_default();
        *count += 1;
        format!("{} {count}", kind.name())
    }

    /// Reads the shape of every placed record once.
    fn draw(&mut self) {
        let mut shown = vec![true; self.scene.nodes.len()];
        for (i, node) in self.scene.nodes.iter().enumerate() {
            shown[i] = node.visible && node.parent.is_none_or(|p| shown[p as usize]);
        }
        let anything = self.shapes.iter().any(|(node, _)| shown[*node as usize]);
        let mut places: BTreeMap<usize, Vec<u32>> = BTreeMap::new();
        for (node, record) in std::mem::take(&mut self.shapes) {
            places.entry(record).or_default().push(node);
        }
        // Meshing takes long, and what a file hides is mostly the steps that
        // led to the rest: without triangles, they are left out.
        let mut hidden: Vec<u32> = Vec::new();
        places.retain(|index, nodes| {
            let record = &self.document.records[*index];
            let is_left_out = anything
                && kind(record) == Kind::Solid
                && !nodes.iter().any(|node| shown[*node as usize])
                && brep::stored(record.object.data, self.document.writer).is_none_or(|stored| stored.missing > 0);
            if is_left_out {
                hidden.append(nodes);
            }
            !is_left_out
        });
        if !hidden.is_empty() {
            hidden.sort_unstable();
            let (parts, are) = if hidden.len() == 1 { ("part", "is") } else { ("parts", "are") };
            self.scene.notes.push(format!("{} hidden {parts} without triangles {are} left out.", hidden.len()));
            self.remove(&hidden);
            let now = |node: u32| node - hidden.partition_point(|gone| *gone < node) as u32;
            places.values_mut().flatten().for_each(|node| *node = now(*node));
            self.curves = std::mem::take(&mut self.curves).into_iter().map(|(node, curves)| (now(node), curves)).collect();
        }

        self.scene.pack_early();
        let mut unmeshed = Vec::new();
        // What the file has of solids that it has not all triangles of.
        let mut parts: HashMap<usize, Mesh> = HashMap::new();
        let mut unread = 0;
        for (index, nodes) in &places {
            let record = &self.document.records[*index];
            let data = record.object.data;
            let read = match kind(record) {
                Kind::Mesh => {
                    let mut to = Mesh::default();
                    mesh::read_mesh(data, self.document.writer, &mut to).map(|()| mesh::finish(to))
                }
                Kind::Extrusion => extrusion::read_extrusion(data),
                Kind::SubD => subd::read_subd(data, self.document.archive),
                _ => {
                    let stored = brep::stored(data, self.document.writer);
                    if stored.as_ref().is_none_or(|s| s.missing > 0) {
                        unmeshed.push(*index);
                        parts.extend(stored.map(|s| (*index, s.mesh)).filter(|(_, mesh)| !mesh.triangles.is_empty()));
                        continue;
                    }
                    stored.map(|s| s.mesh)
                }
            };
            match read.filter(|mesh| !mesh.triangles.is_empty()) {
                Some(mesh) => self.show(*index, mesh, nodes),
                None => unread += 1,
            }
        }
        let mut partly = 0;
        let notes = solid::mesh(self.document, &unmeshed, |index, mesh| {
            // A few stored faces are better than none.
            let stored = parts.remove(&index).filter(|_| mesh.is_none());
            partly += usize::from(stored.is_some());
            match mesh.or(stored) {
                Some(mesh) => self.show(index, mesh, &places[&index]),
                None => unread += 1,
            }
        });
        self.scene.notes.extend(notes);
        if unread > 0 {
            let (shapes, are) = if unread == 1 { ("shape", "is") } else { ("shapes", "are") };
            self.scene.notes.push(format!("{unread} {shapes} of this file could not be read and {are} missing here."));
        }
        if partly > 0 {
            self.scene.notes.push("Some surfaces could not be drawn.".to_owned());
        }
        if self.cut {
            self.scene.notes.push(format!("Only the first {MAX_NODES} parts are shown."));
        }
    }

    /// Adds the lines of the curves, and counts those that cannot be read.
    fn draw_curves(&mut self) -> usize {
        let mut unread = 0;
        for (parent, curves) in std::mem::take(&mut self.curves) {
            let mut lines = Vec::with_capacity(curves.len());
            for index in curves {
                let Some(line) = line_of(&self.document.records[index], self.document.scale) else {
                    unread += 1;
                    continue;
                };
                lines.push(line);
            }
            if !lines.is_empty() {
                let mesh = self.scene.add_mesh(Mesh { edges: Some(lines), ..Mesh::default() });
                self.scene.add_node(Node { meshes: vec![mesh], ..Node::new(Kind::Curve.name(), Some(parent)) });
            }
        }
        unread
    }

    /// Puts the mesh of a record, in the units of the file, into its parts.
    fn show(&mut self, index: usize, mut mesh: Mesh, nodes: &[u32]) {
        let record = &self.document.records[index];
        if self.document.scale != 1.0 {
            let lines = mesh.edges.iter_mut().flatten().flatten();
            mesh.positions.iter_mut().chain(lines).flatten().for_each(|v| *v *= self.document.scale);
        }
        let own_colors = !mesh.colors.is_empty();
        if own_colors {
            if let Some(color) = self.document.color(&record.attributes, None) {
                mesh.colors.iter_mut().filter(|c| **c == DEFAULT_COLOR).for_each(|c| *c = color);
            }
        }
        let mesh = self.scene.add_mesh(mesh);
        for node in nodes {
            let node = &mut self.scene.nodes[*node as usize];
            node.meshes.push(mesh);
            if own_colors {
                node.color = None;
            }
        }
        self.scene.look();
    }

    /// Takes parts without parts of their own out of the tree.
    fn remove(&mut self, sorted: &[u32]) {
        let mut index = 0;
        self.scene.nodes.retain_mut(|node| {
            node.parent = node.parent.map(|p| p - sorted.partition_point(|gone| *gone < p) as u32);
            index += 1;
            sorted.binary_search(&(index - 1)).is_err()
        });
    }
}

/// The points of a curve in millimetres.
fn line_of(record: &Record, scale: f64) -> Option<Vec<[f64; 3]>> {
    let found = shapes::curve(&record.object)?;
    let [from, to] = found.domain.map(|t| found.map.at(t));
    points_of(&found.curve, from, to, scale)
}

pub fn points_of(curve: &Curve, from: f64, to: f64, scale: f64) -> Option<Vec<[f64; 3]>> {
    let mut points = Vec::new();
    curve.sample(from, to, SMOOTH, &mut points);
    let line: Vec<_> = points.into_iter().map(|(point, _)| point.map(|v| v * scale)).collect();
    (line.len() > 1 && line.iter().flatten().all(|v| v.is_finite())).then_some(line)
}

/// The block that a record places, and where.
fn read_reference(record: &Record, scale: f64) -> Option<(Uuid, Placement)> {
    let mut data = record.object.data;
    data.skip(1)?;
    let id = data.uuid()?;
    let mut rows = [data.numbers()?, data.numbers()?, data.numbers()?];
    let [_, _, _, whole] = data.numbers()?;
    for row in &mut rows {
        if whole != 0.0 {
            row.iter_mut().for_each(|v| *v /= whole);
        }
        row[3] *= scale;
    }
    Some((id, rows))
}

/// Says what the file shows and the viewer does not.
fn left_out(document: &Document, curves: usize) -> Option<String> {
    let mut counts = [curves, 0, 0, 0, 0, 0];
    for record in document.records.iter().filter(|r| document.visible(&r.attributes)) {
        let place = match record.kind {
            _ if record.attributes.on_sheet => 5,
            _ if kind(record) != Kind::Other => continue,
            0x1 | 0x2 => 1,
            0x200 | 0x2000 => 2,
            0x8 => 3,
            _ => 4,
        };
        counts[place] += 1;
    }
    let names = [
        ["curve", "curves"],
        ["point", "points"],
        ["text or dimension", "texts or dimensions"],
        ["surface", "surfaces"],
        ["other object", "other objects"],
        ["object on a layout sheet", "objects on layout sheets"],
    ];
    let items: Vec<_> =
        counts.iter().zip(names).filter(|(n, _)| **n > 0).map(|(n, [one, many])| format!("{n} {}", if *n == 1 { one } else { many })).collect();
    let (last, first) = items.split_last()?;
    Some(if first.is_empty() { format!("Not shown: {last}.") } else { format!("Not shown: {} and {last}.", first.join(", ")) })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    const OBJECTS: u32 = 0x1000_0013;
    const LAYERS: u32 = 0x1000_0011;
    const BLOCKS: u32 = 0x1000_0021;

    fn triangle() -> Vec<u8> {
        object(0x4ED7_D4E4, &mesh(&[[0.0, 0.0, 0.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], &[[0, 1, 2, 2]], true, true))
    }

    fn read(file: &[u8]) -> Result<Scene, ReadError> {
        crate::read(file)
    }

    #[test]
    fn gives_every_object_its_name_colour_and_layer() {
        let layers = vec![
            layer(0, [0, 0, 0, 0], true, 10, 0),
            layer(1, [10, 20, 30, 0], true, 11, 0),
            layer(2, [10, 20, 30, 0], false, 12, 0),
            layer(3, [10, 20, 30, 0], true, 13, 12),
        ];
        let named = [vec![1], text("Lid"), vec![6, 1, 2, 3, 0, 13, 1]].concat();
        let objects = vec![
            record(0x20, triangle(), 1, 0, &[]),
            record(0x20, triangle(), 2, 1, &[]),
            record(0x20, triangle(), 3, 0, &named),
            record(0x20, triangle(), 4, 1, &[11, 0]),
            record(0x20, triangle(), 5, 3, &[]),
            record(0x4, line([0.0, 0.0], [1.0, 1.0]), 6, 0, &[]),
        ];
        let scene = read(&file(8, &[(LAYERS, layers), (OBJECTS, objects)])).expect("a model");
        let found: Vec<_> = scene.nodes[1..].iter().map(|n| (n.name.as_str(), n.color, n.visible)).collect();
        let blue = Some([10, 20, 30, 255]);
        let expected = [
            ("Mesh 1", None, true),
            ("Mesh 2", blue, true),
            ("Lid", Some([1, 2, 3, 255]), true),
            ("Mesh 3", blue, false),
            ("Mesh 4", blue, false),
            ("Curves", None, true),
        ];
        assert_eq!(found, expected);
        assert_eq!(scene.meshes[0].positions[1], [25.4, 0.0, 0.0]);
        assert_eq!(scene.meshes[5].edges, Some(vec![vec![[0.0; 3], [25.4, 25.4, 0.0]]]));
        assert!(scene.notes.is_empty());
    }

    #[test]
    fn places_blocks_with_one_mesh() {
        let hidden_in_block = [12, 3];
        let objects = vec![
            record(0x20, triangle(), 1, 0, &hidden_in_block),
            record(0x1000, reference(21, [1.0, 2.0, 3.0]), 2, 0, &hidden_in_block),
            record(0x1000, reference(20, [5.0, 0.0, 0.0]), 3, 0, &[]),
            record(0x1000, reference(21, [7.0, 0.0, 0.0]), 4, 0, &[6, 9, 8, 7, 0, 13, 1]),
        ];
        let blocks = vec![block(20, "Outer", &[2]), block(21, "Inner", &[1])];
        let scene = read(&file(0, &[(BLOCKS, blocks), (OBJECTS, objects)])).expect("a model");
        let found: Vec<_> = scene.nodes.iter().map(|n| (n.name.as_str(), n.parent, n.placement[0][3], n.meshes.len())).collect();
        let expected = [
            ("Model", None, 0.0, 0),
            ("Outer", Some(0), 5.0, 0),
            ("Inner", Some(1), 1.0, 0),
            ("Mesh 1", Some(2), 0.0, 1),
            ("Inner", Some(0), 7.0, 0),
            ("Mesh 2", Some(4), 0.0, 1),
        ];
        assert_eq!(found, expected);
        assert_eq!(scene.meshes.len(), 1);
    }

    #[test]
    fn ends_at_a_block_that_contains_itself() {
        let inner = record(0x1000, reference(20, [1.0, 0.0, 0.0]), 2, 0, &[12, 3]);
        let objects = vec![record(0x20, triangle(), 1, 0, &[12, 3]), inner, record(0x1000, reference(20, [0.0; 3]), 3, 0, &[])];
        let scene = read(&file(2, &[(BLOCKS, vec![block(20, "Ring", &[1, 2])]), (OBJECTS, objects)])).expect("a model");
        assert_eq!(scene.nodes.iter().map(|n| n.name.as_str()).collect::<Vec<_>>(), ["Model", "Ring", "Mesh 1"]);
    }

    #[test]
    fn says_when_there_is_nothing_to_show() {
        let empty = read(&file(2, &[(OBJECTS, vec![record(0x1, object(0xC310_1A1D, &[16]), 1, 0, &[])])]));
        assert!(matches!(empty, Err(ReadError::Empty)));
        let wrong = record(0x4, object(0x4ED7_D4DB, &[16]), 2, 0, &[]);
        let scene = read(&file(2, &[(OBJECTS, vec![record(0x20, triangle(), 1, 0, &[]), wrong])])).expect("a model");
        assert_eq!(scene.notes, ["Not shown: 1 curve."]);
        let broken = record(0x40000, object(0xF09B_A4D9, &[1, 2, 3]), 2, 0, &[]);
        let scene = read(&file(2, &[(OBJECTS, vec![record(0x20, triangle(), 1, 0, &[]), broken])])).expect("a model");
        assert_eq!(scene.notes, ["1 shape of this file could not be read and is missing here."]);
    }

    #[test]
    fn meshes_only_the_solids_that_are_seen() {
        let bare = || object(0x60B5_DBC5, &solid(&[None]));
        let file = |fields: &[u8]| {
            let objects = vec![record(0x20, triangle(), 1, 0, &[]), record(0x10, bare(), 2, 0, fields)];
            file(2, &[(OBJECTS, objects)])
        };
        let scene = read(&file(&[])).expect("a model");
        assert_eq!(scene.notes, ["1 shape of this file could not be read and is missing here."]);
        let scene = read(&file(&[12, 1])).expect("a model");
        assert_eq!(scene.notes, ["1 hidden part without triangles is left out."]);
        assert_eq!(scene.nodes.iter().map(|n| (n.name.as_str(), n.parent)).collect::<Vec<_>>(), [("Model", None), ("Mesh 1", Some(0))]);
    }

    #[test]
    fn survives_every_cut() {
        let objects = vec![record(0x20, triangle(), 1, 0, &[]), record(0x1000, reference(20, [0.0; 3]), 2, 0, &[])];
        let tables = [(LAYERS, vec![layer(0, [1; 4], true, 1, 0)]), (BLOCKS, vec![block(20, "B", &[1])]), (OBJECTS, objects)];
        let data = file(2, &tables);
        for length in 0..data.len() {
            let _ = read(&data[..length]);
        }
    }
}
