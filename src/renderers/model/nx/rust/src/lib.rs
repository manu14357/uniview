//! Siemens NX parts and assemblies (`.prt`) for the 3D viewer.
//!
//! What is shown is the mesh NX keeps of every body for its own display; the
//! exact shape is not read. An assembly names the files of its parts.

mod assembly;
mod bodies;
mod bytes;
mod compound;
mod container;
mod corners;
mod display;

use uniview_model::{Node, PackedModel, Scene};
use wasm_bindgen::prelude::*;

use assembly::References;
use bodies::Body;
use container::Container;
use display::{Display, Shape};

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(&'static str);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ReadError {}

const NOT_NX: ReadError = ReadError("This file is not a Siemens NX part, or it is damaged.");
const NO_BODY: ReadError = ReadError("This NX file has no bodies to show, only things like sketches, a drawing or settings.");
const NO_MESH: ReadError = ReadError(
    "This NX part has no display mesh to show. An old NX version has saved it without one, or it only has sketches or a drawing. \
     If it has bodies, open it in a newer NX and save it again.",
);

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let file = Container::open(bytes).ok_or(NOT_NX)?;
    let references = file.stream("UG_PART/ExternalReferences").and_then(|stream| References::read(&stream));

    let mut scene = Scene { version: "Siemens NX".into(), ..Scene::default() };
    scene.pack_early();
    let name = references.as_ref().map_or("", |r| stem(&r.own_name));
    let root = scene.add_node(Node::new(if name.is_empty() { "Part" } else { name }, None));

    let objects = file.stream("UG_PART/UG_PART").unwrap_or_default();
    let bodies = match file.stream("FastLoad/RMFastLoad") {
        Some(list) => bodies::read(&list, &objects),
        None => bodies::read(&objects, &objects),
    };
    add_bodies(&mut scene, root, display::read(&file, &objects, &bodies), &bodies);

    // The idealized part of a simulation holds the bodies of the part it is
    // for, as it needs them, in place of that part.
    let is_idealized = scene.mesh_count() > 0 && name_ends(references.as_ref().map_or("", |r| &r.own_name), b"_i.prt");
    if let Some(references) = references.filter(|r| !r.parts.is_empty() && !is_idealized) {
        add_parts(&mut scene, root, &objects, &references);
    }
    if scene.mesh_count() == 0 && scene.nodes.len() == 1 {
        let is_new = matches!(file, Container::Streams(_));
        return Err(if is_new && bodies.is_empty() { NO_BODY } else { NO_MESH });
    }
    Ok(scene)
}

fn add_bodies(scene: &mut Scene, root: u32, display: Display, bodies: &[Body]) {
    let body = |shape: &Shape| shape.body.map(|body| &bodies[body]);
    let is_hidden = |shape: &Shape| body(shape).is_some_and(|body| body.is_hidden);
    // A part with all of them hidden would be an empty picture.
    let all_hidden = display.shapes.iter().all(is_hidden);
    let single = display.shapes.len() == 1;
    for (i, mut shape) in display.shapes.into_iter().enumerate() {
        let index = if single { root } else { scene.add_node(Node::new(format!("Body {}", i + 1), Some(root))) };
        let node = &mut scene.nodes[index as usize];
        node.color = body(&shape).and_then(|body| shape.paint(body));
        node.visible = all_hidden || !is_hidden(&shape);
        for mesh in shape.meshes {
            let mesh = scene.add_mesh(mesh);
            scene.nodes[index as usize].meshes.push(mesh);
        }
        scene.look();
    }
    match display.damaged {
        0 => {}
        1 => scene.notes.push("1 body could not be read and is not shown.".into()),
        n => scene.notes.push(format!("{n} bodies could not be read and are not shown.")),
    }
}

fn add_parts(scene: &mut Scene, root: u32, objects: &[u8], references: &References) {
    let uses = assembly::uses(objects);
    let files = assembly::files(&uses, references);
    for (part, file) in uses.iter().zip(files) {
        let mut node = Node::new(file.map_or("Part", stem), Some(root));
        node.placement = part.placement;
        node.missing = file.map(str::to_owned);
        scene.add_node(node);
    }
}

/// A file name without `.prt`.
fn stem(name: &str) -> &str {
    if name_ends(name, b".prt") {
        &name[..name.len() - 4]
    } else {
        name
    }
}

fn name_ends(name: &str, end: &[u8]) -> bool {
    name.len().checked_sub(end.len()).is_some_and(|start| name.as_bytes()[start..].eq_ignore_ascii_case(end))
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(8).min(1 << 29)));
    Ok(read(bytes)?.pack())
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.prt")).map(uniview_model::Scene::pack));
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn opens_the_warm_up_file() {
        let scene = read(include_bytes!("../assets/warm-up.prt")).unwrap();
        assert!(scene.meshes.iter().any(|mesh| mesh.triangles.len() > 50));
    }
}
