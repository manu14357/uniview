//! JT files (`.jt`, ISO 14306), versions 8 to 10, for the 3D viewer.
//!
//! What is shown is the mesh the file holds for every part, at its finest
//! level of detail.

mod bytes;
mod file;
mod graph;
mod packet;
mod primitive;
mod shape;
mod topology;
mod tree;

use uniview_model::{PackedModel, Scene};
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

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let scene = read_embedded(bytes, 1.0)?;
    if scene.nodes.iter().any(|node| !node.meshes.is_empty() || node.missing.is_some()) {
        return Ok(scene);
    }
    let reason = if scene.notes.is_empty() { "This JT file holds no 3D shape that can be shown." } else { "This JT file holds no triangles to show." };
    Err(ReadError(std::iter::once(reason).chain(scene.notes.iter().map(String::as_str)).collect::<Vec<_>>().join(" ")))
}

/// Reads a JT document that starts at the first of `bytes` and may be followed
/// by other data, as it is inside files of other formats. `unit` is its unit
/// in millimetres, for when the document does not state one. The scene may
/// have no meshes.
pub fn read_embedded(bytes: &[u8], unit: f64) -> Result<Scene, ReadError> {
    let read = || {
        let document = file::Document::open(bytes)?;
        let graph = graph::Graph::read(&document.graph()?, document.generation)?;
        tree::build(&document, &graph, unit)
    };
    read().map_err(|fault| ReadError(format!("This JT file could not be read: {fault}.")))
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(8).min(1 << 29)));
    Ok(read(bytes)?.pack())
}
