//! IGES files (`.igs`, `.iges`) for the 3D viewer: trimmed and bounded
//! surfaces, solids (MSBO), subfigures, colours and names.

mod file;
mod geometry;
#[cfg(test)]
mod tests;
mod topology;

use std::collections::HashMap;
use std::ops::Range;

use uniview_brep::{largest_first, limits, Extent, Mesher};
#[cfg(feature = "engine")]
use uniview_model::PackedModel;
use uniview_model::{Mesh, Node, Placement, Scene};
#[cfg(feature = "engine")]
use wasm_bindgen::prelude::*;

use file::{Fault, Iges, Token};
use geometry::{count, number, token, Geometry, Matrix};
use topology::{Builder, Slot};

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(&'static str);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ReadError {}

/// Subfigures inside subfigures no deeper than this.
const DEEPEST: usize = 16;

/// Entity types that are curves, for the note on what is not shown.
const CURVES: [u16; 9] = [100, 102, 104, 106, 110, 112, 126, 130, 142];

/// Surfaces that stand alone and have an end, or are trimmed.
fn is_face(iges: &Iges, entity: u32) -> bool {
    let entry = &iges.entries[entity as usize];
    match entry.kind {
        143 | 144 | 114 | 118 | 120 | 122 | 128 | 140 | 196 | 198 => true,
        108 => entry.form == 1,
        _ => false,
    }
}

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let iges = Iges::read(bytes).map_err(|fault| match fault {
        Fault::NotIges => ReadError("This is not an IGES file, or it is damaged."),
        Fault::Binary => ReadError("This IGES file is in the binary form, which cannot be read here; the usual text form can."),
        Fault::Compressed => ReadError("This IGES file is in the compressed form, which cannot be read here; the usual text form can."),
    })?;
    let mut groups = Groups::default();
    let used = used(&iges);
    let roots: Vec<u32> = (0..iges.entries.len() as u32).filter(|e| !iges.entries[*e as usize].dependent && !used[*e as usize]).collect();
    let top = groups.add(&iges, &roots, true, 0);
    let mut curves = 0;
    for &entity in &roots {
        let entry = &iges.entries[entity as usize];
        if CURVES.contains(&entry.kind) && entry.usage != 1 && entry.usage != 5 && !(entry.kind == 106 && entry.form > 13 && entry.form != 63) {
            curves += 1;
        }
    }
    let built = Builder::build(&iges, &groups.slots);
    let geometry = Geometry::new(&iges);
    let shape = &built.shape;
    let unit = iges.global.unit;
    let mut sizes: Vec<f64> = (0..shape.body_count() as u32).map(|body| shape.extent(body).size()).collect();
    for bag in &groups.bags {
        let mut whole = Extent::NONE;
        bag.clone().for_each(|body| whole.join(&shape.extent(body as u32)));
        sizes[bag.clone()].fill(whole.size());
    }
    let model = sizes.iter().copied().fold(0.0, f64::max);
    let mut mesher = Mesher::new(shape);
    let mut scene = Scene { version: version(&iges), ..Scene::default() };
    let root = scene.add_node(Node::new("Model", None));
    let mut numbers = 0..;
    let holds = |body: &u32| !shape.faces_of(*body).is_empty() || !shape.wires_of(*body).is_empty();
    let meshes: Vec<Option<u32>> = (0..sizes.len() as u32).map(|body| Some(body).filter(holds).and_then(|_| numbers.next())).collect();
    let tree = Tree { iges: &iges, geometry: &geometry, groups: &groups, meshes: &meshes, unit };
    tree.add(&top, root, &mut scene, 0);
    let order: Vec<usize> = largest_first(&sizes).into_iter().filter(|body| meshes[*body].is_some()).collect();
    scene.reorder_meshes(&order.iter().filter_map(|body| Some(meshes[*body]? as usize)).collect::<Vec<_>>());
    scene.pack_early();
    let mut refused = built.lost;
    for body in order {
        let mut made = mesher.body(body as u32, limits(model, sizes[body]));
        if !built.shells[body].is_empty() {
            made.turn_shells(&built.shells[body]);
        }
        refused += made.refused.len();
        let mm = |p: [f64; 3]| p.map(|c| c * unit);
        let mut mesh = Mesh {
            positions: made.positions.into_iter().map(mm).collect(),
            normals: made.normals,
            colors: made.colors,
            triangles: made.triangles,
            edges: Some(made.edges.into_iter().map(|line| line.into_iter().map(mm).collect()).collect()),
        };
        if mesh.colors.iter().all(|c| *c == [0; 4]) {
            mesh.colors = Vec::new();
        }
        scene.add_mesh(mesh);
        scene.look();
    }
    if refused > 0 {
        let mut note = format!("{refused} of {} faces could not be drawn", built.faces);
        if !built.unknown.is_empty() {
            let kinds: Vec<String> = built.unknown.iter().map(u16::to_string).collect();
            note += &format!("; IGES entity types {} are not supported", kinds.join(", "));
        }
        scene.notes.push(note + ".");
    }
    if curves > 0 {
        let what = if curves == 1 { "1 curve".to_owned() } else { format!("{curves} curves") };
        scene.notes.push(format!("The file also holds {what} without surfaces, which are not shown."));
    }
    if iges.damaged > 0 {
        scene.notes.push("Some entities of the file are damaged, so parts of the model may be missing.".to_owned());
    }
    if built.faces == 0 && curves == 0 {
        return Err(ReadError("This IGES file holds no surfaces or solids to show."));
    }
    Ok(scene)
}

/// Surfaces and curves that faces use, which some files mark as standing on
/// their own all the same.
fn used(iges: &Iges) -> Vec<bool> {
    let mut used = vec![false; iges.entries.len()];
    for (entity, entry) in iges.entries.iter().enumerate() {
        let p = iges.params(entity as u32);
        let fields: &[usize] = match entry.kind {
            142 => &[1, 2, 3],
            143 => &[1],
            141 => &[2],
            144 | 510 => &[0],
            _ => continue,
        };
        for &i in fields {
            let pointer = iges.pointer(token(p, i));
            if let Some(flag) = used.get_mut(pointer as usize) {
                *flag = true;
            }
        }
        if entry.kind == 144 {
            for i in 3..4 + count(p, 2) {
                if let Some(flag) = used.get_mut(iges.pointer(token(p, i)) as usize) {
                    *flag = true;
                }
            }
        }
    }
    used
}

fn version(iges: &Iges) -> String {
    match iges.global.version.as_str() {
        "" => "IGES".to_owned(),
        version => format!("IGES {version}"),
    }
}

/// Loose surfaces are meshed so many at a time, to be shown while the rest
/// is still to come. They have no edges in common.
const FACES_AT_ONCE: usize = 300;

/// What a level of the model holds: bodies as slots, and subfigures.
#[derive(Default)]
struct Group {
    /// Slots with a name for the part, and whether it is shown.
    bodies: Vec<(Range<usize>, String, bool)>,
    instances: Vec<u32>,
}

#[derive(Default)]
struct Groups {
    slots: Vec<Slot>,
    /// The slots of loose surfaces that are one part.
    bags: Vec<Range<usize>>,
    /// Subfigure definitions (308) by entity, with what they hold.
    definitions: HashMap<u32, Group>,
}

impl Groups {
    /// Sorts entities into bodies; `top` for those of the model itself.
    fn add(&mut self, iges: &Iges, entities: &[u32], top: bool, depth: usize) -> Group {
        let mut group = Group::default();
        let (mut shown, mut hidden) = (Vec::new(), Vec::new());
        let (mut solids, mut shells) = (0, 0);
        for &entity in entities {
            let Some(entry) = iges.entries.get(entity as usize) else { continue };
            if matches!(entry.usage, 1 | 5 | 6) {
                continue;
            }
            let visible = !entry.blank;
            match entry.kind {
                186 => {
                    solids += 1;
                    let name = iges.name(entity, 3 + 2 * count(iges.params(entity), 2)).unwrap_or_else(|| format!("Solid {solids}"));
                    group.bodies.push((self.slots.len()..self.slots.len() + 1, name, visible));
                    self.slots.push(Slot::Solid(entity));
                }
                514 => {
                    shells += 1;
                    let name = iges.name(entity, 1 + 2 * count(iges.params(entity), 0)).unwrap_or_else(|| format!("Shell {shells}"));
                    group.bodies.push((self.slots.len()..self.slots.len() + 1, name, visible));
                    self.slots.push(Slot::Shell(entity));
                }
                408 => group.instances.push(entity),
                _ if is_face(iges, entity) => {
                    if visible { shown.push(entity) } else { hidden.push(entity) }
                }
                _ => {}
            }
        }
        // A subfigure's own faces are one body; at the top they say what they are.
        for (faces, visible) in [(shown, true), (hidden, false)] {
            if faces.is_empty() {
                continue;
            }
            let name = if visible || !top { "Surfaces" } else { "Hidden surfaces" };
            let start = self.slots.len();
            self.slots.extend(faces.chunks(FACES_AT_ONCE).map(|faces| Slot::Surfaces(faces.to_vec())));
            group.bodies.push((start..self.slots.len(), name.to_owned(), visible));
            self.bags.push(start..self.slots.len());
        }
        // The definitions the instances use, each once.
        for &instance in &group.instances {
            self.define(iges, iges.pointer(token(iges.params(instance), 0)), depth + 1);
        }
        group
    }

    fn define(&mut self, iges: &Iges, definition: u32, depth: usize) {
        if iges.kind(definition) != 308 || self.definitions.contains_key(&definition) || depth > DEEPEST {
            return;
        }
        // Taken before its members, so that a subfigure holding itself ends.
        self.definitions.insert(definition, Group::default());
        let p = iges.params(definition);
        let members: Vec<u32> = (0..count(p, 2)).map(|k| iges.pointer(token(p, 3 + k))).filter(|e| *e != uniview_brep::NONE).collect();
        let group = self.add(iges, &members, false, depth);
        self.definitions.insert(definition, group);
    }
}

/// Places the parts of the model in the scene.
struct Tree<'a> {
    iges: &'a Iges,
    geometry: &'a Geometry<'a>,
    groups: &'a Groups,
    /// The mesh to come for each slot that has faces.
    meshes: &'a [Option<u32>],
    unit: f64,
}

impl Tree<'_> {
    fn add(&self, group: &Group, parent: u32, scene: &mut Scene, depth: usize) {
        for (slots, name, visible) in &group.bodies {
            let meshes: Vec<u32> = self.meshes[slots.clone()].iter().copied().flatten().collect();
            if !meshes.is_empty() {
                scene.add_node(Node { visible: *visible, meshes, ..Node::new(name.clone(), Some(parent)) });
            }
        }
        if depth >= DEEPEST {
            return;
        }
        for (i, &instance) in group.instances.iter().enumerate() {
            let p = self.iges.params(instance);
            let definition = self.iges.pointer(token(p, 0));
            let Some(inner) = self.groups.definitions.get(&definition) else { continue };
            let scale = match p.get(4) {
                Some(Token::Number(s)) if *s != 0.0 && s.is_finite() => *s,
                _ => 1.0,
            };
            let shift = Matrix([[scale, 0.0, 0.0, number(p, 1)], [0.0, scale, 0.0, number(p, 2)], [0.0, 0.0, scale, number(p, 3)]]);
            let place = self.geometry.own(instance).then(&shift);
            let name = self.iges.text(token(self.iges.params(definition), 1)).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Subfigure {}", i + 1));
            let visible = !self.iges.entries[instance as usize].blank;
            let node = scene.add_node(Node { placement: self.placement(&place), visible, ..Node::new(name, Some(parent)) });
            self.add(inner, node, scene, depth + 1);
        }
    }

    /// A matrix of the file as a placement in millimetres.
    fn placement(&self, m: &Matrix) -> Placement {
        m.0.map(|row| [row[0], row[1], row[2], row[3] * self.unit])
    }
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[cfg(feature = "engine")]
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.igs")).map(Scene::pack));
}

#[cfg(feature = "engine")]
#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(6).min(1 << 29)));
    Ok(read(bytes)?.pack())
}
