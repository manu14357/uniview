//! CATIA V5 parts, assemblies and display files (`.CATPart`, `.CATProduct`,
//! `.cgr`) for the 3D viewer.
//!
//! What is shown is the mesh CATIA keeps of every body for its own display;
//! the exact shape is not read. Of a part without bodies its sketches are shown.
//! An assembly names the files of its parts.

mod archive;
mod assembly;
mod bytes;
mod container;
mod display;
mod graph;
mod inline;
mod named;
mod older;
mod part;
#[cfg(test)]
mod tests;
mod tree;
mod wire;

use uniview_model::{Node, PackedModel, Scene};
use wasm_bindgen::prelude::*;

use assembly::{Assembly, Files};
use container::Container;
use graph::Graph;
use part::Names;
use tree::Tree;

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(&'static str);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ReadError {}

const NOT_CATIA: ReadError = ReadError("This file is not a CATIA V5 part or assembly, or it is damaged.");
const NO_BODY: ReadError = ReadError("This CATIA file has no bodies to show. It may hold only planes, points or hidden bodies.");
const NOTHING: ReadError =
    ReadError("This CATIA file holds no shape and no components that can be read. It may be empty, or saved by an old CATIA version.");
const NO_COMPONENTS: ReadError = ReadError("This CATIA assembly is empty: it has no components.");
/// The viewer knows the mark at the front and opens the file with the slower
/// engine, which reads the exact shape.
const NO_MESH: ReadError =
    ReadError("NEEDS_EXACT:This CATIA file has no display mesh that can be read. Open it in a newer CATIA V5 and save it again.");

/// The name of what every part starts with.
const PART: &str = "MechanicalPart";
const VERSION: &str = "CATIA V5";
/// How display data that is in no container begins, in old releases.
const OLD_START: &[u8] = b"\x01\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0";

pub fn read(data: &[u8]) -> Result<Scene, ReadError> {
    let Some(outer) = Container::open(data) else { return read_display_file(data) };
    let mut scene = Scene { version: VERSION.into(), ..Scene::default() };

    // A display file has no container inside.
    let tree = outer.inner().find_map(|inner| read_tree(&inner)).or_else(|| read_tree(&outer)).or_else(|| read_old_tree(&outer));
    let damaged = tree.as_ref().map_or(0, |tree| tree.damaged);
    let has_tree = tree.is_some();
    let Some(tree) = tree.filter(|tree| !tree.bodies.is_empty()) else {
        return match add_assembly(&mut scene, &outer) {
            Found::Components => Ok(scene),
            _ if has_tree && damaged == 0 => Err(NO_BODY),
            _ if bytes::find_all(data, PART.as_bytes()).next().is_some() => Err(NO_MESH),
            Found::Empty => Err(NO_COMPONENTS),
            Found::Nothing => Err(NOTHING),
        };
    };
    let names = read_names(&outer, &tree);
    let root = scene.add_node(Node::new(names.part.as_deref().filter(|name| !name.is_empty()).unwrap_or("Part"), None));
    add_tree(&mut scene, root, tree, &names);
    Ok(scene)
}

/// The old display files that are not in a container.
fn read_display_file(data: &[u8]) -> Result<Scene, ReadError> {
    let tree = if archive::starts(data) {
        archive::read(data)
    } else if data.starts_with(OLD_START) {
        named::read(data).or_else(|| tree::read(data))
    } else {
        return Err(NOT_CATIA);
    };
    let mut tree = tree.ok_or(NOT_CATIA)?;
    tree.join_pieces();
    if tree.bodies.is_empty() {
        return Err(if tree.damaged > 0 { NO_MESH } else { NO_BODY });
    }
    let mut scene = Scene { version: VERSION.into(), ..Scene::default() };
    let root = scene.add_node(Node::new("Part", None));
    add_tree(&mut scene, root, tree, &Names::default());
    Ok(scene)
}

fn read_tree(container: &Container) -> Option<Tree> {
    tree::read(&container.stream("MainDataStream")?)
}

/// What a part shows was first a stream of its own, and not a container.
fn read_old_tree(outer: &Container) -> Option<Tree> {
    let named = outer.stream("SceneGraph").and_then(|stream| tree::read(&stream));
    named.or_else(|| outer.all_streams().filter(|stream| stream.starts_with(OLD_START)).find_map(|stream| tree::read(&stream)))
}

fn add_tree(scene: &mut Scene, root: u32, tree: Tree, names: &Names) {
    let damaged = tree.damaged;
    part::add_bodies(scene, root, tree, names);
    match damaged {
        0 => {}
        1 => scene.notes.push("1 body could not be read and is not shown.".into()),
        count => scene.notes.push(format!("{count} bodies could not be read and are not shown.")),
    }
}

fn read_names(outer: &Container, tree: &Tree) -> Names {
    let mut names = Names::default();
    for stream in outer.all_streams() {
        // Other streams have objects of other kinds.
        if let Some(graph) = Graph::read(&stream).filter(|graph| graph.has_text(PART)) {
            names.add(&graph, tree.groups.iter().map(|group| group.id));
        }
    }
    names
}

/// Whether a file is an assembly, and has something to show.
enum Found {
    Components,
    /// An assembly without any.
    Empty,
    Nothing,
}

fn add_assembly(scene: &mut Scene, outer: &Container) -> Found {
    let Some(data) = outer.stream("Data") else { return Found::Nothing };
    let files = Files::read(&outer.stream("CATDocumentProperty").unwrap_or_default());
    let Some(graph) = Graph::read(&data) else {
        return match inline::read(&data) {
            Some(objects) if !objects.components.is_empty() => {
                let unknown = assembly::add_inline(scene, &objects, &files);
                note_unknown(scene, unknown);
                Found::Components
            }
            _ => Found::Nothing,
        };
    };
    let mut assembly = Assembly::new(&graph, files);
    let Some(root) = assembly.root() else { return Found::Nothing };

    let name = assembly.name(root).unwrap_or("Assembly");
    let node = scene.add_node(Node::new(name, None));
    assembly.add_components(scene, node, root, 0);
    if scene.nodes.len() == 1 {
        // An assembly can have a shape of its own, in a display file.
        scene.nodes[0].missing = assembly.own_shape(name);
        if scene.nodes[0].missing.is_none() {
            scene.nodes.clear();
            return Found::Empty;
        }
    }
    note_unknown(scene, assembly.unknown);
    if assembly.is_cut {
        scene.notes.push("This assembly has too many components; not all are shown.".into());
    }
    Found::Components
}

fn note_unknown(scene: &mut Scene, unknown: usize) {
    match unknown {
        0 => {}
        1 => scene.notes.push("The file of 1 component is not known; the component is not shown.".into()),
        count => scene.notes.push(format!("The files of {count} components are not known; the components are not shown.")),
    }
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(4).min(1 << 29)));
    Ok(read(bytes)?.pack())
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.CATPart")).map(Scene::pack));
}
