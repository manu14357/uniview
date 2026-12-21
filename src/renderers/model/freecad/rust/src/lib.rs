//! FreeCAD documents (`.FCStd`) for the 3D viewer.
//!
//! A document is a ZIP archive: `Document.xml` lists the objects, their
//! placements and which objects hold or link to others, `GuiDocument.xml`
//! whether each is shown and in which colour, and each object with a shape
//! has it in a file of OpenCASCADE's text format. FreeCAD stores no triangles,
//! so the exact shapes are meshed. As in FreeCAD, only what is shown is drawn:
//! the result of a body and not its features, the objects of a group, and
//! whatever links show.

mod convert;
mod document;
mod occ;
mod shape;
mod xml;
mod zip;

use std::collections::{HashMap, HashSet};

use uniview_brep::{largest_first, limits, Mesher};
use uniview_model::{Mesh, Node, PackedModel, Placement, Scene};
use wasm_bindgen::prelude::*;

use document::{Document, Object};
use occ::{inverse, multiply, Brep, Matrix, IDENTITY};

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(&'static str);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ReadError {}

const NOT_FREECAD: ReadError = ReadError("This is not a FreeCAD document, or it is damaged.");
const NO_SHAPE: ReadError =
    ReadError("No 3D shape was found in this FreeCAD file. It may hold only sketches, or a kind of shape that cannot be read yet.");

/// Groups inside groups and links to links no deeper than this.
const DEEPEST: usize = 32;
/// FreeCAD's colours for shapes nobody gave one, before and since version 1.0;
/// the viewer's own is used instead.
const PLAIN: [[u8; 4]; 2] = [[204, 204, 204, 255], [173, 181, 189, 255]];

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let entries = zip::entries(bytes).ok_or(NOT_FREECAD)?;
    let files: HashMap<&str, &zip::Entry> = entries.iter().map(|e| (&*e.name, e)).collect();
    let file = |name: &str| files.get(name).and_then(|e| e.read());
    let document = file("Document.xml").ok_or(NOT_FREECAD)?;
    let gui = file("GuiDocument.xml");
    let doc = Document::read(&document, gui.as_deref());

    let lists: HashMap<String, Vec<Matrix>> = doc
        .objects
        .iter()
        .filter(|o| o.element_count > 0)
        .filter_map(|o| Some((o.name.clone(), document::placement_list(&file(o.placement_list.as_deref()?)?)?)))
        .collect();
    let mut plan = Plan { doc: &doc, lists: &lists, nodes: Vec::new(), all: false, seen: HashSet::new() };
    plan.walk_roots();
    let mut notes = Vec::new();
    if !plan.nodes.iter().any(|n| n.object.is_some()) {
        plan = Plan { doc: &doc, lists: &lists, nodes: Vec::new(), all: true, seen: HashSet::new() };
        plan.walk_roots();
        notes.push("Every part of this file is hidden in it; all are shown here.".to_owned());
    }

    // Read the shapes that are shown, then mesh them all with one sense of size.
    let mut wanted: Vec<usize> = plan.nodes.iter().filter_map(|n| n.object).collect();
    wanted.sort_unstable();
    wanted.dedup();
    let mut built = HashMap::new();
    let mut unread = 0;
    for &i in &wanted {
        let object = &doc.objects[i];
        let Some(data) = object.shape.as_deref().and_then(&file) else {
            unread += 1;
            continue;
        };
        // FreeCAD writes an empty file for an object that has no shape yet.
        if data.iter().all(u8::is_ascii_whitespace) {
            continue;
        }
        let Some(brep) = Brep::read(&data) else {
            unread += 1;
            continue;
        };
        let (color, faces) = looks(&doc, object, &file);
        built.insert(i, shape::build(&brep, &shape::Looks { color, faces: &faces }));
    }
    let mut extent = uniview_brep::Extent::NONE;
    for b in built.values() {
        for body in 0..b.shape.body_count() as u32 {
            let e = b.shape.extent(body);
            for k in 0..3 {
                extent.low[k] = extent.low[k].min(e.low[k]);
                extent.high[k] = extent.high[k].max(e.high[k]);
            }
        }
    }
    let model = extent.size();

    let mut scene = Scene { version: version(&document), ..Scene::default() };
    // The meshes get their numbers here, and are made at the end.
    let mut first = 0;
    let mut meshes: HashMap<usize, (u32, &[shape::Part])> = HashMap::new();
    // Of each mesh the size, and its object and part.
    let mut sizes = Vec::new();
    let mut parts = Vec::new();
    for i in &wanted {
        if let Some(b) = built.get(i) {
            meshes.insert(*i, (first, &b.parts));
            sizes.extend(b.parts.iter().map(|part| b.shape.extent(part.body).size()));
            parts.extend(b.parts.iter().map(|part| (*i, part)));
            first += b.parts.len() as u32;
        }
    }
    for planned in &plan.nodes {
        let mut node = Node::new(planned.name.clone(), planned.parent);
        node.placement = planned.placement;
        let at = scene.add_node(node);
        let Some((first, parts)) = planned.object.and_then(|i| meshes.get(&i)) else { continue };
        for (mesh, part) in (*first..).zip(*parts) {
            if let [only] = part.placements.as_slice() {
                if *only == IDENTITY {
                    scene.nodes[at as usize].meshes.push(mesh);
                    continue;
                }
            }
            for (k, placement) in part.placements.iter().enumerate() {
                let name = format!("{} {}", planned.name, k + 1);
                scene.add_node(Node { placement: *placement, meshes: vec![mesh], ..Node::new(name, Some(at)) });
            }
        }
    }

    let order = largest_first(&sizes);
    scene.reorder_meshes(&order);
    scene.pack_early();
    let faces: usize = built.values().map(|b| b.faces).sum();
    let mut refused: usize = built.values().map(|b| b.lost).sum();
    let mut meshers: HashMap<usize, Mesher> = built.iter().map(|(i, b)| (*i, Mesher::new(&b.shape))).collect();
    for number in order {
        let ((object, part), size) = (parts[number], sizes[number]);
        let mesher = meshers.get_mut(&object).expect("one for each object");
        let made = mesher.body(part.body, limits(model.max(size), size));
        refused += made.refused.len();
        scene.add_mesh(finished(made, built[&object].stored.get(&part.body)));
        scene.look();
    }
    if !(0..scene.mesh_count() as u32).any(|mesh| scene.shows(mesh)) {
        return Err(NO_SHAPE);
    }
    if refused > 0 {
        notes.push(format!("{refused} of {faces} faces could not be drawn."));
    }
    if unread > 0 {
        notes.push(format!("The shapes of {unread} objects could not be read."));
    }
    scene.notes.extend(notes);
    Ok(scene)
}

fn version(document: &[u8]) -> String {
    let found = xml::Tags::new(document).find(|t| t.name == b"Document").and_then(|t| t.attribute("ProgramVersion"));
    match found.as_deref().and_then(|v| v.split(['R', ' ']).next()).filter(|v| !v.is_empty()) {
        Some(number) => format!("FreeCAD {number}"),
        None => "FreeCAD".to_owned(),
    }
}

/// The colour of an object, and of each of its faces if they differ.
fn looks<'a>(doc: &Document, object: &Object, file: &impl Fn(&str) -> Option<std::borrow::Cow<'a, [u8]>>) -> ([u8; 4], Vec<[u8; 4]>) {
    let Some(view) = doc.views.get(&object.name) else { return ([0; 4], Vec::new()) };
    let listed = match (&view.appearance, &view.diffuse) {
        (Some((name, version)), _) => file(name).and_then(|data| document::appearance_colors(&data, *version)),
        (None, Some(name)) => file(name).and_then(|data| document::diffuse_colors(&data)),
        _ => None,
    };
    let mut colors = listed.filter(|l| !l.is_empty()).unwrap_or_else(|| match view.color {
        Some([r, g, b]) => vec![[r, g, b, 255]],
        None => vec![PLAIN[0]],
    });
    if view.transparency > 0 {
        let alpha = (255.0 * (1.0 - f32::from(view.transparency) / 100.0)).round() as u8;
        colors.iter_mut().for_each(|c| c[3] = alpha);
    }
    for c in &mut colors {
        if PLAIN.contains(c) {
            *c = [0; 4];
        }
    }
    if colors.windows(2).all(|w| w[0] == w[1]) {
        (colors[0], Vec::new())
    } else {
        (colors[0], colors)
    }
}

/// The mesh of a body, with the triangles the file stores for some faces.
fn finished(made: uniview_brep::Mesh, stored: Option<&shape::Stored>) -> Mesh {
    let mut mesh = Mesh { positions: made.positions, normals: made.normals, colors: made.colors, triangles: made.triangles, edges: Some(made.edges) };
    if let Some(stored) = stored {
        let base = mesh.positions.len() as u32;
        mesh.positions.extend_from_slice(&stored.positions);
        mesh.colors.extend_from_slice(&stored.colors);
        mesh.triangles.extend(stored.triangles.iter().map(|t| t.map(|i| i + base)));
        if !mesh.normals.is_empty() {
            mesh.normals.extend(smooth_normals(&stored.positions, &stored.triangles));
        }
    }
    if mesh.colors.iter().all(|c| *c == [0; 4]) {
        mesh.colors = Vec::new();
    }
    mesh
}

/// Normals of the corners of a stored triangulation, from the triangles around each.
fn smooth_normals(positions: &[[f64; 3]], triangles: &[[u32; 3]]) -> Vec<[f32; 3]> {
    let mut sums = vec![[0.0f64; 3]; positions.len()];
    for t in triangles {
        let [a, b, c] = t.map(|i| positions[i as usize]);
        let n = uniview_brep::math::cross(uniview_brep::math::sub(b, a), uniview_brep::math::sub(c, a));
        for i in t {
            let s = &mut sums[*i as usize];
            (0..3).for_each(|k| s[k] += n[k]);
        }
    }
    sums.iter().map(|s| uniview_brep::math::unit(*s).unwrap_or([0.0, 0.0, 1.0]).map(|v| v as f32)).collect()
}

/// A part of the tree, and the object whose shape it shows.
struct Planned {
    name: String,
    parent: Option<u32>,
    placement: Placement,
    object: Option<usize>,
}

/// Lays out what FreeCAD shows of a document.
struct Plan<'a> {
    doc: &'a Document,
    /// The placements of link arrays, by the name of the link.
    lists: &'a HashMap<String, Vec<Matrix>>,
    nodes: Vec<Planned>,
    /// Shows hidden objects too.
    all: bool,
    seen: HashSet<usize>,
}

/// Planes, axes and points to build on, which FreeCAD shows as markers of no
/// real size.
fn construction(kind: &str) -> bool {
    matches!(
        kind,
        "PartDesign::Plane"
            | "PartDesign::Line"
            | "PartDesign::Point"
            | "PartDesign::CoordinateSystem"
            | "Part::DatumPlane"
            | "Part::DatumLine"
            | "Part::DatumPoint"
            | "Part::LocalCoordinateSystem"
    )
}

/// Groups that place what they hold.
fn moves_children(kind: &str) -> bool {
    matches!(kind, "App::Part" | "PartDesign::Body" | "Assembly::AssemblyObject" | "Assembly::AssemblyLink")
}

impl Plan<'_> {
    fn add(&mut self, name: &str, parent: Option<u32>, placement: Placement, object: Option<usize>) -> u32 {
        self.nodes.push(Planned { name: name.to_owned(), parent, placement, object });
        (self.nodes.len() - 1) as u32
    }

    fn shown(&self, object: &Object) -> bool {
        if self.all {
            return true;
        }
        let view = self.doc.views.get(&object.name).and_then(|v| v.visible);
        view.or(object.visible).unwrap_or(true)
    }

    fn walk_roots(&mut self) {
        let doc = self.doc;
        let held: HashSet<&str> = doc.objects.iter().flat_map(|o| o.group.iter().chain(&o.elements)).map(String::as_str).collect();
        let name = if doc.label.trim().is_empty() { "FreeCAD document" } else { doc.label.as_str() };
        let root = self.add(name, None, IDENTITY, None);
        for (i, object) in doc.objects.iter().enumerate() {
            if !held.contains(object.name.as_str()) {
                self.walk(i, root, 0);
            }
        }
    }

    fn walk(&mut self, i: usize, parent: u32, depth: usize) {
        let doc = self.doc;
        let object = &doc.objects[i];
        if depth > DEEPEST || !self.seen.insert(i) {
            return;
        }
        let label = if object.label.is_empty() { &object.name } else { &object.label };
        if !object.group.is_empty() {
            let moves = moves_children(&object.kind);
            if moves && !self.shown(object) {
                return;
            }
            let placement = if moves { object.placement.unwrap_or(IDENTITY) } else { IDENTITY };
            let node = self.add(label, Some(parent), placement, None);
            for child in &object.group {
                if let Some(&c) = doc.by_name.get(child) {
                    self.walk(c, node, depth + 1);
                }
            }
            return;
        }
        if !self.shown(object) || construction(&object.kind) {
            return;
        }
        if object.shape.is_some() {
            self.add(label, Some(parent), IDENTITY, Some(i));
        } else if object.linked.is_some() || !object.elements.is_empty() {
            self.link(object, None, parent, depth);
        }
    }

    /// A link shows the object it links to in its own place. `owner` is the
    /// link whose elements these are.
    fn link(&mut self, link: &Object, owner: Option<&Object>, parent: u32, depth: usize) {
        let doc = self.doc;
        if depth > DEEPEST {
            return;
        }
        let label = if link.label.is_empty() { &link.name } else { &link.label };
        let own = link.placement.or(link.link_placement).unwrap_or(IDENTITY);
        if !link.elements.is_empty() {
            let node = self.add(label, Some(parent), own, None);
            for element in &link.elements {
                if let Some(e) = doc.object(element).filter(|e| self.shown(e)) {
                    self.link(e, Some(link), node, depth + 1);
                }
            }
            return;
        }
        let Some(target) = link.linked.as_deref().or(owner.and_then(|o| o.linked.as_deref())).and_then(|n| doc.by_name.get(n)) else { return };
        let target_object = &doc.objects[*target];
        let target_placement = target_object.placement.unwrap_or(IDENTITY);
        let base = if link.link_transform { multiply(&own, &target_placement) } else { own };
        let node = self.add(label, Some(parent), base, None);
        // Arrays of links without element objects: one copy per placement.
        match self.lists.get(&link.name).filter(|l| l.len() == link.element_count && link.element_count > 0) {
            Some(copies) => {
                for (k, copy) in copies.iter().enumerate() {
                    let at = self.add(&format!("{label} {}", k + 1), Some(node), *copy, None);
                    self.content(*target, at, depth + 1);
                }
            }
            None => self.content(*target, node, depth + 1),
        }
    }

    /// What an object shows, in its own frame: without its placement.
    fn content(&mut self, i: usize, parent: u32, depth: usize) {
        let doc = self.doc;
        let object = &doc.objects[i];
        if depth > DEEPEST {
            return;
        }
        let label = if object.label.is_empty() { &object.name } else { &object.label };
        if !object.group.is_empty() {
            let saved = std::mem::take(&mut self.seen);
            for child in &object.group {
                if let Some(&c) = doc.by_name.get(child) {
                    self.walk(c, parent, depth + 1);
                }
            }
            self.seen = saved;
        } else if object.shape.is_some() {
            // The shape of an object includes its placement.
            let back = inverse(&object.placement.unwrap_or(IDENTITY)).unwrap_or(IDENTITY);
            self.add(label, Some(parent), back, Some(i));
        } else if object.linked.is_some() || !object.elements.is_empty() {
            let mut inner = object.clone();
            inner.placement = Some(IDENTITY);
            inner.link_placement = None;
            self.link(&inner, None, parent, depth + 1);
        }
    }
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(16).min(1 << 29)));
    Ok(read(bytes)?.pack())
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.FCStd")).map(Scene::pack));
}

#[cfg(test)]
mod tests;
