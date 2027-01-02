//! JT files (`.jt`, ISO 14306), versions 8 to 10, for the 3D viewer.
//!
//! What is shown is the mesh the file holds for every part, at its finest
//! level of detail.

mod bytes;
mod file;
mod graph;
mod outline;
mod packet;
mod primitive;
mod shape;
mod table;
mod topology;
mod tree;

#[cfg(feature = "engine")]
use uniview_model::PackedModel;
use uniview_model::Scene;
#[cfg(feature = "engine")]
use wasm_bindgen::prelude::*;

pub use table::{documents, entries, Entry};

/// NX keeps lengths in metres, and its JT documents state no unit.
const METRE: f64 = 1000.0;
const UNNAMED_BODY: &str = "Body";

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(String);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ReadError {}

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let mut scene = if file::version(bytes).is_none() && table::is_at_start(bytes) {
        table::read(bytes)
    } else {
        read_document(bytes, Options { early: true, ..Options::default() })?.0
    };
    hide_lines(&mut scene);
    if scene.nodes.iter().any(|node| !node.meshes.is_empty() || node.missing.is_some()) {
        return Ok(scene);
    }
    let reason = if scene.notes.is_empty() { "This JT file holds no 3D shape that can be shown." } else { "This JT file holds no triangles to show." };
    Err(ReadError(std::iter::once(reason).chain(scene.notes.iter().map(String::as_str)).collect::<Vec<_>>().join(" ")))
}

/// Hides parts of lines only in a model that has solid ones. They are sketches,
/// axes and the trace lines of an exploded view, often far outside the model.
fn hide_lines(scene: &mut Scene) {
    let solid: Vec<bool> = (0..scene.mesh_count() as u32).map(|mesh| scene.triangles(mesh) > 0).collect();
    if solid.contains(&true) {
        for node in scene.nodes.iter_mut().filter(|node| !node.meshes.is_empty()) {
            node.visible &= node.meshes.iter().any(|mesh| solid[*mesh as usize]);
        }
    }
}

/// What a small picture needs of a file.
pub struct Outline {
    /// The segments of the shapes, from the start of the file: offset and length.
    pub segments: Vec<(usize, usize)>,
    /// The start of a small JT file, which the segments complete.
    pub start: Vec<u8>,
}

/// Finds the coarsest level of detail of all shapes that a small picture can
/// show. `start` has the header, the table of contents and the scene graph of
/// a file; only these two places have to be within it. `None` if the picture
/// needs more than `most` bytes, or there is nothing on it.
pub fn outline(start: &[u8], most: usize) -> Result<Option<Outline>, ReadError> {
    if file::version(start).is_none() && table::is_at_start(start) {
        return Ok(None); // these have only one level
    }
    outline::of(start, most).map_err(|fault| ReadError(format!("This JT file could not be read: {fault}.")))
}

/// Reads a JT document that starts at the first of `bytes` and may be followed
/// by other data, as it is inside files of other formats. `unit` is its unit
/// in millimetres, for when the document does not state one. The scene may
/// have no meshes.
pub fn read_embedded(bytes: &[u8], unit: f64) -> Result<Scene, ReadError> {
    read_document(bytes, Options { unit, ..Options::default() }).map(|(scene, _)| scene)
}

/// Like [`read_embedded`], and for every mesh of the scene tells which face
/// each triangle is part of. Such a list is empty if the file does not say.
pub fn read_with_faces(bytes: &[u8], unit: f64) -> Result<(Scene, Vec<Vec<u32>>), ReadError> {
    read_document(bytes, Options { unit, with_faces: true, early: false })
}

/// How to read a document.
#[derive(Clone, Copy)]
struct Options {
    /// Millimetres per unit, where the document does not say.
    unit: f64,
    /// Whether the faces of the triangles are wanted.
    with_faces: bool,
    /// Whether the scene is shown while it grows.
    early: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { unit: 1.0, with_faces: false, early: false }
    }
}

fn read_document(bytes: &[u8], options: Options) -> Result<(Scene, Vec<Vec<u32>>), ReadError> {
    let read = || {
        let document = file::Document::open(bytes)?;
        let graph = graph::Graph::read(&document.graph()?, document.generation)?;
        tree::build(&document, &graph, options)
    };
    read().map_err(|fault| ReadError(format!("This JT file could not be read: {fault}.")))
}

// Only once in a program, and so not in the readers that use this one.
#[cfg(feature = "engine")]
#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(8).min(1 << 29)));
    Ok(read(bytes)?.pack())
}

/// See [`outline`]. First how many segments to take, then for each where it
/// starts and its length, and then the start of the small file. Nothing if a
/// picture needs more than `most` bytes.
#[cfg(feature = "engine")]
#[wasm_bindgen(js_name = outline)]
pub fn outline_for_page(start: &[u8], most: f64) -> Result<Vec<u8>, JsError> {
    let Some(outline) = outline(start, most as usize)? else { return Ok(Vec::new()) };
    let numbers = std::iter::once(outline.segments.len()).chain(outline.segments.into_iter().flat_map(|(offset, length)| [offset, length]));
    let mut out: Vec<u8> = numbers.flat_map(|number| (number as f64).to_le_bytes()).collect();
    out.extend(outline.start);
    Ok(out)
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[cfg(feature = "engine")]
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.jt")).map(uniview_model::Scene::pack));
}

#[cfg(test)]
mod tests {
    use super::*;
    use uniview_model::{Mesh, Node};

    #[test]
    fn hides_loose_lines_next_to_solids() {
        let lines = Mesh { edges: Some(vec![vec![[0.0; 3], [9.0, 0.0, 0.0]]]), ..Mesh::default() };
        let mut scene = Scene { meshes: vec![lines, Mesh::default()], ..Scene::default() };
        for mesh in 0..2 {
            scene.add_node(Node { meshes: vec![mesh], ..Node::new("Part", None) });
        }
        hide_lines(&mut scene);
        assert!(scene.nodes[0].visible, "a model of lines only stays as it is");
        scene.meshes[1].triangles.push([0, 1, 2]);
        hide_lines(&mut scene);
        assert_eq!([scene.nodes[0].visible, scene.nodes[1].visible], [false, true]);
    }

    #[test]
    fn opens_the_warm_up_file() {
        let scene = read(include_bytes!("../assets/warm-up.jt")).unwrap();
        assert!(scene.meshes.iter().any(|mesh| mesh.triangles.len() > 50));
    }
}
