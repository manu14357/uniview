//! SolidWorks parts and assemblies (`.sldprt`, `.sldasm`) for the 3D viewer.
//!
//! What is shown is the mesh SolidWorks keeps of every face for its own display.
//! Assemblies keep the meshes of their parts, too. Parts without that mesh
//! are meshed from their exact shape.

mod assembly;
pub mod bytes;
pub mod commands;
pub mod compound;
pub mod container;
pub mod curves;
mod display;
mod exact;
mod explode;
mod faces;
mod inflate;
mod looks;
mod parts;
pub mod shaded;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
mod sketches;
mod tree;
mod window;

use std::borrow::Cow;

#[cfg(feature = "engine")]
use uniview_model::PackedModel;
use uniview_model::{Mesh, Node, Scene, DEFAULT_COLOR};
#[cfg(feature = "engine")]
use wasm_bindgen::prelude::*;

use container::Container;
use faces::Face;
use looks::{Color, Looks};
use window::Window;

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(&'static str);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ReadError {}

const NOT_SOLIDWORKS: ReadError = ReadError("This file is not a SolidWorks part or assembly, or it is damaged.");
const DRAWING: ReadError = ReadError("This is a SolidWorks drawing. Rename it to .slddrw to open it.");
const NO_BODY: ReadError = ReadError("This SolidWorks part has no bodies to show, and no sketches that are on display.");
const NO_PARTS: ReadError = ReadError("This SolidWorks assembly holds no parts.");
const UNKNOWN_PARTS: ReadError =
    ReadError("This SolidWorks assembly has neither a display mesh nor a list of its parts that can be read. Open it in SolidWorks and save it again.");
/// The exact shape is read instead.
const NO_MESH: ReadError = ReadError("This SolidWorks file has no display mesh to show.");
const NOT_WHOLE: ReadError = ReadError("The display mesh in this SolidWorks file is not complete.");
/// The version of files that do not say it.
const ANY_VERSION: u32 = 5000;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let file = Container::open(bytes).ok_or(NOT_SOLIDWORKS)?;
    if file.is_drawing() {
        return Err(DRAWING);
    }
    let version = file.display_version().unwrap_or(ANY_VERSION);
    match shown(&file, version) {
        // Nothing may be on display because all bodies are hidden, or because the
        // mesh was left out when the file was saved.
        Err(NO_MESH | NOT_WHOLE | NO_BODY) => match exact::read(&file, new_scene(version)) {
            Err(NO_BODY) => without_bodies(&file, version),
            scene => scene,
        },
        scene => scene,
    }
}

/// What a file without any shape has to show: the sketches of a part.
fn without_bodies(file: &Container, version: u32) -> Result<Scene, ReadError> {
    // The data of a configuration starts with its class, such as moRouteAssembly_c.
    // Each part that an assembly uses is a reference in it.
    let data = file.stream("Contents", "Config-0").unwrap_or_default();
    let has = |class: &[u8], end: usize| bytes::find(&data, class, 0, end.min(data.len())).is_some();
    if has(b"Assembly_c", 32) {
        return Err(if has(b"moReference_c", data.len()) { UNKNOWN_PARTS } else { NO_PARTS });
    }
    let lines = sketches::lines(&file.stream("Contents", "DisplayLists").ok_or(NO_BODY)?, version);
    if lines.is_empty() {
        return Err(NO_BODY);
    }
    let mut scene = new_scene(version);
    let mesh = scene.add_mesh(Mesh { edges: Some(lines), ..Mesh::default() });
    scene.add_node(Node { meshes: vec![mesh], ..Node::new("Sketches", None) });
    scene.notes.push("This part has no bodies. Its sketches are shown.".into());
    Ok(scene)
}

/// The scene from the display mesh.
fn shown(file: &Container, version: u32) -> Result<Scene, ReadError> {
    const DATA: (&str, &str) = ("Contents", "DisplayLists");
    if let Some(tree) = assembly::tree(file) {
        // That of a large assembly does not fit into the memory as a whole.
        let data = file.packed(DATA.0, DATA.1).map_or_else(|| Window::whole(Cow::default()), Window::new);
        return assembly::read(file, Some(tree), data, version);
    }
    // Growing the memory in one go is a lot faster than bit by bit.
    drop(Vec::<u8>::new().try_reserve_exact(file.size().saturating_mul(8).min(1 << 29)));
    let data = file.stream(DATA.0, DATA.1);
    if data.as_deref().is_some_and(assembly::is_assembly) {
        return assembly::read(file, None, Window::whole(data.unwrap_or_default()), version);
    }
    let Some(data) = data else {
        let tree = file.stream("Contents", "Config-0").and_then(|list| parts::read(&list)).ok_or(NO_MESH)?;
        return assembly::read(file, Some(tree), Window::whole(Cow::default()), version);
    };
    let at = faces::first_bodies(&data).ok_or(NO_BODY)?;
    let bodies = faces::read(&data, at).ok_or(NOT_WHOLE)?;
    let (looks, color) = looks::read(&data, at, &bodies, version, &mut looks::Objects::default(), true);
    let mut scene = new_scene(version);
    let root = scene.add_node(Node::new("Part", None));
    let hidden = bodies.iter().filter(|faces| faces.is_empty()).count();
    match hidden {
        0 => {}
        1 => scene.notes.push("1 body has no display mesh and is not shown.".into()),
        count => scene.notes.push(format!("{count} bodies have no display mesh and are not shown.")),
    }
    if hidden == bodies.len() {
        return Err(NO_MESH);
    }
    scene.pack_early();
    for (i, (faces, looks)) in bodies.iter().zip(looks).enumerate().filter(|(_, (faces, _))| !faces.is_empty()) {
        let (mesh, own) = mesh(faces, &looks, color).ok_or(NOT_WHOLE)?;
        let node = match bodies.len() {
            1 => root,
            _ => scene.add_node(Node::new(looks.name.unwrap_or_else(|| format!("Body {}", i + 1)), Some(root))),
        };
        let mesh = scene.add_mesh(mesh);
        let node = &mut scene.nodes[node as usize];
        node.color = own;
        node.meshes.push(mesh);
        scene.look();
    }
    Ok(scene)
}

/// The mesh of a body, and its colour if that is the same everywhere.
fn mesh(faces: &[Face], looks: &Looks, part: Option<Color>) -> Option<(Mesh, Option<Color>)> {
    let (mut mesh, counts) = faces::mesh(faces)?;
    let own = looks.color.or(part);
    if looks.faces.iter().all(|color| color.is_none() || *color == own) {
        return Some((mesh, own));
    }
    mesh.colors.reserve_exact(mesh.positions.len());
    for (color, count) in looks.faces.iter().zip(counts) {
        mesh.colors.resize(mesh.colors.len() + count, color.or(own).unwrap_or(DEFAULT_COLOR));
    }
    Some((mesh, None))
}

fn new_scene(version: u32) -> Scene {
    // In its front view, Y goes up.
    Scene { version: container::version_name(version), y_up: true, ..Scene::default() }
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[cfg(feature = "engine")]
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.sldasm")).map(Scene::pack));
    drop(read(include_bytes!("../assets/warm-up-exact.sldprt")).map(Scene::pack));
}

#[cfg(feature = "engine")]
#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
