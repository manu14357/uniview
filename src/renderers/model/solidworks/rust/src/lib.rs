//! SolidWorks parts and assemblies (`.sldprt`, `.sldasm`) for the 3D viewer.
//!
//! What is shown is the mesh SolidWorks keeps of every face for its own display.
//! Assemblies keep the meshes of their parts, too. Parts without that mesh
//! are meshed from their exact shape.

mod assembly;
mod bytes;
mod compound;
mod container;
mod display;
mod exact;
mod faces;
mod inflate;
mod looks;
mod parts;
#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
mod tree;
mod window;

use std::borrow::Cow;

use uniview_model::{Mesh, Node, PackedModel, Scene, DEFAULT_COLOR};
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
const NO_BODY: ReadError = ReadError("This SolidWorks file has no bodies to show. It may hold only sketches.");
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
        Err(NO_MESH | NOT_WHOLE) => exact::read(&file, new_scene(version)),
        scene => scene,
    }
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
    let (looks, color) = looks::read(&data, &bodies, version, &mut looks::Objects::default(), true);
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

/// The display version counts SolidWorks versions: 9000 is SolidWorks 2016.
fn new_scene(version: u32) -> Scene {
    let version = match version {
        5000.. => format!("SolidWorks {}", version / 1000 + 2007),
        4700..5000 => "SolidWorks 2011".into(),
        4400..4700 => "SolidWorks 2010".into(),
        4100..4400 => "SolidWorks 2009".into(),
        _ => "SolidWorks".into(),
    };
    // In its front view, Y goes up.
    Scene { version, y_up: true, ..Scene::default() }
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.sldasm")).map(Scene::pack));
    drop(read(include_bytes!("../assets/warm-up-exact.sldprt")).map(Scene::pack));
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
