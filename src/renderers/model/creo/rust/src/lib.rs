//! PTC Creo and Pro/ENGINEER parts and assemblies (`.prt`, `.asm`) for the 3D
//! viewer.
//!
//! Read are the exact surface under every face and its edges as rows of points.
//! From these the triangles are made here. An old version scrambles them, and
//! then the triangles it had on the screen are shown. An assembly names the
//! files of its parts.

mod assembly;
mod colors;
mod container;
mod display;
mod index;
mod mesh;
mod outline;
mod part;
mod spline;
mod surface;
mod table;
mod unit;
mod values;
mod vector;
#[cfg(test)]
mod tests;

use uniview_model::{Mesh, Node, PackedModel, Scene};
use wasm_bindgen::prelude::*;

use colors::Colors;
use container::Container;

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(&'static str);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ReadError {}

const NOT_CREO: ReadError = ReadError("This file is not a Creo part or assembly, or it is damaged.");
const NO_SHAPE: ReadError = ReadError("This Creo file has no solids or surfaces to show, only things like sketches, planes or settings.");
const UNREADABLE: ReadError = ReadError("The shape in this Creo file could not be read.");
const SCRAMBLED: ReadError = ReadError("This file was saved by an old Pro/ENGINEER, which stores the shape scrambled. Open it in a newer Creo and save it again.");

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let file = Container::open(bytes).ok_or(NOT_CREO)?;
    let mut scene = Scene { version: file.version(), ..Scene::default() };
    scene.pack_early();
    let unit = unit::read(&file);
    if unit.is_none() {
        scene.notes.push("The file does not tell its unit of length; millimetres are assumed.".into());
    }
    let unit = unit.unwrap_or(1.0);
    let kind = if file.is_assembly { "Assembly" } else { "Part" };
    let root = scene.add_node(Node::new(file.model_name().unwrap_or_else(|| kind.into()), None));

    let part = part::read(&file, &Colors::read(&file)).unwrap_or_default();
    let has_solid = !part.solid.triangles.is_empty();
    if has_solid {
        add_mesh(&mut scene, root, part.solid, unit);
    }
    if !part.surfaces.triangles.is_empty() {
        let mut node = root;
        if has_solid {
            node = scene.add_node(Node { visible: false, ..Node::new("Surfaces", Some(root)) });
            scene.notes.push("Surfaces that are not part of the solid are hidden. They can be shown in the parts list.".into());
        }
        add_mesh(&mut scene, node, part.surfaces, unit);
    }
    let mut missing = 0;
    if file.is_assembly {
        add_components(&mut scene, &mut missing, &file, root, unit);
    }
    if scene.mesh_count() == 0 && scene.nodes.len() == 1 {
        return Err(match part {
            part::Part { is_scrambled: true, .. } => SCRAMBLED,
            _ if part.missing + missing > 0 => UNREADABLE,
            _ => NO_SHAPE,
        });
    }
    scene.notes.extend(count(part.missing, "face", "could not be read and is not shown.", "could not be read and are not shown."));
    scene.notes.extend(count(part.doubtful, "face", "may have a wrong shape.", "may have a wrong shape."));
    scene.notes.extend(count(missing, "part", "of the assembly could not be read and is not shown.", "of the assembly could not be read and are not shown."));
    Ok(scene)
}

fn count(number: usize, what: &str, one: &str, many: &str) -> Option<String> {
    match number {
        0 => None,
        1 => Some(format!("1 {what} {one}")),
        _ => Some(format!("{number} {what}s {many}")),
    }
}

fn add_mesh(scene: &mut Scene, node: u32, mut mesh: Mesh, unit: f64) {
    if unit != 1.0 {
        let edges = mesh.edges.iter_mut().flatten().flatten();
        mesh.positions.iter_mut().chain(edges).flatten().for_each(|c| *c *= unit);
    }
    let mesh = scene.add_mesh(mesh);
    scene.nodes[node as usize].meshes.push(mesh);
    scene.look();
}

fn add_components(scene: &mut Scene, missing: &mut usize, file: &Container, root: u32, unit: f64) {
    let Some((components, unread)) = assembly::read(file, root, unit) else { return };
    *missing = unread;
    if components.iter().any(|component| component.is_variant) {
        scene.notes.push("Some parts are variants from a family table; the basic part of the family is shown for them.".into());
    }
    for component in components {
        scene.add_node(component.node);
    }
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
    // The second, faster compilation only starts after some use.
    for _ in 0..3 {
        drop(read(include_bytes!("../assets/warm-up.prt")).map(Scene::pack));
    }
}
