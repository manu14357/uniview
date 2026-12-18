//! Onshape bundles (`.onshape-bundle`) for the 3D viewer.
//!
//! Onshape keeps documents on its servers; a bundle is a ZIP archive that a
//! tool fetched from its web service. `manifest.json` lists the elements of
//! the document, each Part Studio has its final shapes as a STEP export, and
//! an assembly has `definition.json` with its instances and where each one
//! is. The STEP reader reads the shapes; this puts them in place.

mod json;
mod zip;

use std::collections::HashMap;

use json::Value;
use uniview_model::{Node, PackedModel, Placement, Scene};
use wasm_bindgen::prelude::*;

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(String);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ReadError {}

fn error(text: &str) -> ReadError {
    ReadError(text.to_owned())
}

const NOT_BUNDLE: &str = "This is not an Onshape bundle, or it is damaged.";
const NEWER: &str = "This Onshape bundle is of a newer kind that cannot be read yet.";
const NO_SHAPE: &str = "This Onshape bundle holds no final shapes of its Part Studios (their STEP exports), which is what can be shown.";
const NO_DEFINITION: &str = "The definition of the assembly (definition.json) is missing from this Onshape bundle.";
const EMPTY: &str = "This Onshape assembly holds no parts.";
const NOT_FOUND: &str = "The parts of this Onshape assembly could not be found in the shapes of their Part Studios.";

/// Assemblies inside assemblies no deeper than this.
const DEEPEST: usize = 16;
const IDENTITY: Placement = uniview_model::IDENTITY;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let entries = zip::entries(bytes).ok_or_else(|| error(NOT_BUNDLE))?;
    let files: HashMap<&str, &zip::Entry> = entries.iter().map(|e| (&*e.name, e)).collect();
    let json = |name: &str| files.get(name).and_then(|e| e.read()).and_then(|data| json::parse(&data));
    let manifest = json("manifest.json").ok_or_else(|| error(NOT_BUNDLE))?;
    match manifest.get("schema").text() {
        Some("onshape-bundle/1" | "dutchman.onshape-bundle/1") => {}
        Some(schema) if schema.contains("onshape-bundle/") => return Err(error(NEWER)),
        _ => return Err(error(NOT_BUNDLE)),
    }
    let mut bundle = Bundle { files: &files, manifest: &manifest, studios: HashMap::new(), scene: Scene::default(), lost: Lost::default() };
    bundle.scene.pack_early();
    let elements = manifest.get("elements").items();
    let named = manifest.get("root_element").text().filter(|id| !id.is_empty());
    let element = |id: &str| elements.iter().find(|e| e.get("id").text() == Some(id));
    let kind = |e: &Value| e.get("type").text().unwrap_or_default().to_owned();
    // Without a named root, an assembly shows the most.
    let root = named.and_then(element).or_else(|| elements.iter().find(|e| kind(e) == "ASSEMBLY"));
    match root.filter(|e| kind(e) == "ASSEMBLY") {
        Some(assembly) => {
            let id = assembly.get("id").text().unwrap_or_default();
            let definition = json(&format!("assemblies/{id}/definition.json")).ok_or_else(|| error(NO_DEFINITION))?;
            bundle.assembly(&definition, name_of(assembly));
        }
        None => bundle.part_studios(elements, root),
    }

    let Bundle { mut scene, lost, studios, .. } = bundle;
    if scene.mesh_count() == 0 {
        let failed = studios.values().find_map(|s| s.as_ref().err());
        return Err(match (failed, root.map(kind).as_deref()) {
            (Some(failed), _) => ReadError(failed.clone()),
            (None, Some("ASSEMBLY")) if lost.parts == 0 => error(EMPTY),
            (None, Some("ASSEMBLY")) => error(NOT_FOUND),
            _ => error(NO_SHAPE),
        });
    }
    for studio in studios.values().flatten() {
        for note in &studio.scene.notes {
            if !scene.notes.contains(note) {
                scene.notes.push(note.clone());
            }
        }
    }
    let counted = |n: usize, one: &str, many: String| if n == 1 { one.to_owned() } else { many };
    if lost.parts > 0 {
        let many = format!("{} parts of the assembly could not be found in the shapes of their Part Studios.", lost.parts);
        scene.notes.push(counted(lost.parts, "A part of the assembly could not be found in the shapes of its Part Studio.", many));
    }
    if lost.studios > 0 {
        let many = format!("The shapes of {} Part Studios could not be read.", lost.studios);
        scene.notes.push(counted(lost.studios, "The shapes of a Part Studio could not be read.", many));
    }
    if lost.placements > 0 {
        let many = format!("{} parts have no position in the bundle and are shown where their assembly is.", lost.placements);
        scene.notes.push(counted(lost.placements, "A part has no position in the bundle and is shown where its assembly is.", many));
    }
    scene.version = "Onshape".to_owned();
    Ok(scene)
}

fn name_of(element: &Value) -> &str {
    element.get("name").text().or(element.get("id").text()).unwrap_or("Onshape")
}

/// A Part Studio's shapes, and where its meshes start in the scene once they are in it.
struct Studio {
    scene: Scene,
    base: Option<u32>,
}

#[derive(Default)]
struct Lost {
    parts: usize,
    studios: usize,
    placements: usize,
}

struct Bundle<'a> {
    files: &'a HashMap<&'a str, &'a zip::Entry<'a>>,
    manifest: &'a Value,
    /// Each Part Studio read so far, by the path of its STEP export.
    studios: HashMap<String, Result<Studio, String>>,
    scene: Scene,
    lost: Lost,
}

impl Bundle<'_> {
    /// Reads the STEP export at `path` once. False if there is none or it cannot be read.
    fn studio(&mut self, path: &str) -> bool {
        if !self.studios.contains_key(path) {
            let Some(data) = self.files.get(path).and_then(|e| e.read()) else { return false };
            let read = uniview_step::read(&data).map(|scene| Studio { scene, base: None }).map_err(|e| e.to_string());
            self.lost.studios += usize::from(read.is_err());
            self.studios.insert(path.to_owned(), read);
        }
        self.studios.get(path).is_some_and(|s| s.is_ok())
    }

    /// Every Part Studio with shapes, the root one shown and the others hidden.
    fn part_studios(&mut self, elements: &[Value], root: Option<&Value>) {
        let mut found = Vec::new();
        for element in elements.iter().filter(|e| e.get("type").text() == Some("PARTSTUDIO")) {
            let Some(id) = element.get("id").text().filter(|id| folder_name(id)) else { continue };
            let path = format!("partstudios/{id}/export.step");
            if self.studio(&path) {
                found.push((element, path));
            }
        }
        let root = root.and_then(|r| found.iter().position(|(e, _)| std::ptr::eq(*e, r))).unwrap_or(0);
        for (k, (element, path)) in found.iter().enumerate() {
            let node = self.scene.add_node(Node { visible: k == root, ..Node::new(name_of(element), None) });
            let tops: Vec<usize> = self.parts_of(path).iter().enumerate().filter(|(_, n)| n.parent.is_none()).map(|(i, _)| i).collect();
            for top in tops {
                self.copy(path, top, node);
            }
        }
    }

    fn parts_of(&self, path: &str) -> &[Node] {
        match self.studios.get(path) {
            Some(Ok(studio)) => &studio.scene.nodes,
            _ => &[],
        }
    }

    /// Puts part `root` of a Part Studio, and what it holds, under `parent`.
    fn copy(&mut self, path: &str, root: usize, parent: u32) {
        let Some(Ok(studio)) = self.studios.get_mut(path) else { return };
        let base = *studio.base.get_or_insert_with(|| {
            let base = self.scene.mesh_count() as u32;
            for mesh in std::mem::take(&mut studio.scene.meshes) {
                self.scene.add_mesh(mesh);
            }
            base
        });
        let nodes = &studio.scene.nodes;
        // Where the part is in its Part Studio.
        let mut world = IDENTITY;
        let mut at = Some(root);
        for _ in 0..nodes.len() {
            let Some(i) = at else { break };
            world = multiply(&nodes[i].placement, &world);
            at = nodes[i].parent.map(|p| p as usize);
        }
        let mut copies: Vec<Option<u32>> = vec![None; nodes.len()];
        for (i, source) in nodes.iter().enumerate().skip(root) {
            let (parent, placement) = match source.parent.map(|p| p as usize) {
                _ if i == root => (parent, world),
                Some(p) if p < i => match copies[p] {
                    Some(copy) => (copy, source.placement),
                    None => continue,
                },
                _ => continue,
            };
            let mut node = source.clone();
            node.parent = Some(parent);
            node.placement = placement;
            node.meshes.iter_mut().for_each(|m| *m += base);
            copies[i] = Some(self.scene.add_node(node));
        }
        self.scene.look();
    }

    fn assembly(&mut self, definition: &Value, name: &str) {
        let root = definition.get("rootAssembly");
        let mut index = Index::default();
        for occurrence in root.get("occurrences").items() {
            let path: Option<Vec<&str>> = occurrence.get("path").items().iter().map(Value::text).collect();
            if let Some(path) = path {
                index.occurrences.insert(path, occurrence);
            }
        }
        for sub in definition.get("subAssemblies").items() {
            index.subassemblies.insert(key(sub), sub);
        }
        for part in definition.get("parts").items() {
            if let (Some(id), Some(name)) = (part.get("partId").text(), part.get("name").text()) {
                index.names.insert((key(part), id), name);
            }
        }
        let top = self.scene.add_node(Node::new(name, None));
        self.level(&index, root, &[], &IDENTITY, top, 0);
    }

    fn level(&mut self, index: &Index, assembly: &Value, path: &[&str], above: &Placement, parent: u32, depth: usize) {
        for instance in assembly.get("instances").items() {
            let Some(id) = instance.get("id").text() else { continue };
            let mut here = path.to_vec();
            here.push(id);
            let occurrence = index.occurrences.get(&here).copied().unwrap_or(&Value::Null);
            if instance.get("suppressed").flag() == Some(true) || occurrence.get("suppressed").flag() == Some(true) {
                continue;
            }
            let world = match transform(occurrence.get("transform")) {
                Some(world) => world,
                None => {
                    self.lost.placements += 1;
                    *above
                }
            };
            let placement = inverse(above).map_or(world, |back| multiply(&back, &world));
            let hidden = occurrence.get("hidden").flag().or(instance.get("hidden").flag()) == Some(true);
            let name = instance.get("name").text().unwrap_or(id);
            let node = self.scene.add_node(Node { placement, visible: !hidden, ..Node::new(name, Some(parent)) });
            match instance.get("type").text() {
                Some("Assembly") if depth < DEEPEST => {
                    if let Some(sub) = index.subassemblies.get(&key(instance)) {
                        self.level(index, sub, &here, &world, node, depth + 1);
                    }
                }
                Some("Part") => self.part(index, instance, node),
                _ => {}
            }
        }
    }

    fn part(&mut self, index: &Index, instance: &Value, node: u32) {
        let found = self.step_of(instance).filter(|path| self.studio(path)).and_then(|path| {
            let wanted = instance.get("partId").text().and_then(|id| index.names.get(&(key(instance), id)).copied());
            let wanted = wanted.or_else(|| instance.get("name").text().map(without_number))?;
            let nodes = self.parts_of(&path);
            let holds = |n: &Node| !n.meshes.is_empty();
            let named = nodes.iter().position(|n| n.name == wanted);
            // A Part Studio with one part needs no name to match.
            let only = (nodes.iter().filter(|n| holds(n)).count() == 1).then(|| nodes.iter().position(holds)).flatten();
            Some((path, named.or(only)?))
        });
        match found {
            Some((path, root)) => self.copy(&path, root, node),
            None => self.lost.parts += 1,
        }
    }

    /// The STEP export of the Part Studio an instance comes from: in this
    /// document, or fetched from another one.
    fn step_of(&self, instance: &Value) -> Option<String> {
        let element = instance.get("elementId").text()?;
        let document = instance.get("documentId").text();
        let home = self.manifest.get("document").get("id").text();
        if document.is_none() || document == home {
            return folder_name(element).then(|| format!("partstudios/{element}/export.step"));
        }
        self.manifest.get("external").items().iter().enumerate().find_map(|(i, entry)| {
            let same = entry.get("documentId").text() == document && entry.get("elementId").text() == Some(element);
            let folder = entry.get("fetched").text().filter(|f| *f == format!("external/{i}"))?;
            same.then(|| format!("{folder}/export.step"))
        })
    }
}

/// What an assembly definition says about its occurrences, subassemblies and parts.
#[derive(Default)]
struct Index<'a> {
    occurrences: HashMap<Vec<&'a str>, &'a Value>,
    subassemblies: HashMap<(&'a str, &'a str), &'a Value>,
    names: HashMap<((&'a str, &'a str), &'a str), &'a str>,
}

/// The document and element a record names.
fn key(record: &Value) -> (&str, &str) {
    (record.get("documentId").text().unwrap_or_default(), record.get("elementId").text().unwrap_or_default())
}

/// Element ids name folders of the archive; nothing else may.
fn folder_name(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// "Bracket <2>" is the second instance of the part "Bracket".
fn without_number(name: &str) -> &str {
    match name.rsplit_once(" <") {
        Some((part, number)) if number.strip_suffix('>').is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) => part,
        _ => name,
    }
}

/// An occurrence's 4×4 matrix, row by row, with its move in metres.
fn transform(value: &Value) -> Option<Placement> {
    let numbers: Vec<f64> = value.items().iter().map(Value::number).collect::<Option<_>>()?;
    let [r00, r01, r02, x, r10, r11, r12, y, r20, r21, r22, z, a, b, c, d] = numbers.try_into().ok()?;
    if (a, b, c) != (0.0, 0.0, 0.0) || (d - 1.0).abs() > 1e-9 {
        return None;
    }
    Some([[r00, r01, r02, x * 1000.0], [r10, r11, r12, y * 1000.0], [r20, r21, r22, z * 1000.0]])
}

/// `outer` after `inner`.
fn multiply(outer: &Placement, inner: &Placement) -> Placement {
    let mut m = [[0.0; 4]; 3];
    for (row, target) in outer.iter().zip(&mut m) {
        for (column, value) in target.iter_mut().enumerate() {
            *value = row[0] * inner[0][column] + row[1] * inner[1][column] + row[2] * inner[2][column];
        }
        target[3] += row[3];
    }
    m
}

fn inverse(m: &Placement) -> Option<Placement> {
    let [a, b, c] = [m[0], m[1], m[2]];
    let det = a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    if det.is_nan() || det.abs() <= 1e-12 {
        return None;
    }
    let r = [
        [(b[1] * c[2] - b[2] * c[1]) / det, (a[2] * c[1] - a[1] * c[2]) / det, (a[1] * b[2] - a[2] * b[1]) / det],
        [(b[2] * c[0] - b[0] * c[2]) / det, (a[0] * c[2] - a[2] * c[0]) / det, (a[2] * b[0] - a[0] * b[2]) / det],
        [(b[0] * c[1] - b[1] * c[0]) / det, (a[1] * c[0] - a[0] * c[1]) / det, (a[0] * b[1] - a[1] * b[0]) / det],
    ];
    let t = [a[3], b[3], c[3]];
    Some(r.map(|row| [row[0], row[1], row[2], -(row[0] * t[0] + row[1] * t[1] + row[2] * t[2])]))
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(16).min(1 << 29)));
    Ok(read(bytes)?.pack())
}

/// Reads a small built-in bundle. Browsers compile a function when it first
/// runs; after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.onshape-bundle")).map(Scene::pack));
}

#[cfg(test)]
mod tests;
