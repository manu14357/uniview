//! eDrawings parts and assemblies (`.eprt`, `.easm`) for the 3D viewer.
//!
//! What is shown are the triangles the file holds for every face. An eDrawings
//! file has no exact shape in it.

mod container;
mod options;
mod outline;
mod place;
mod shell;
mod stream;
mod tree;

use uniview_model::{PackedModel, Scene};
use wasm_bindgen::prelude::*;

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(String);

impl ReadError {
    fn new(reason: &str) -> Self {
        Self(reason.to_owned())
    }
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ReadError {}

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let stream = stream::Stream::read(container::model(bytes)?)?;
    let tree = tree::Tree::read(&stream.parsed.data, stream.mount.as_deref())?;
    let mut scene = place::build(&stream.parsed.data, &tree);
    let is_whole = stream.parsed.unparsed.is_empty();
    if scene.mesh_count() == 0 {
        return Err(ReadError::new(if !is_whole {
            "This eDrawings file uses records that are not supported yet, so it cannot be shown."
        } else if tree.has_drawing {
            "This eDrawings file holds a drawing and no 3D model."
        } else {
            "This eDrawings file holds no 3D shape that can be shown."
        }));
    }
    if !is_whole {
        scene.notes.insert(0, "The file could not be read to its end, so parts may be missing.".into());
    }
    scene.version = format!("eDrawings (HSF {})", stream.version);
    Ok(scene)
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(20).min(1 << 30)));
    Ok(read(bytes)?.pack())
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.easm")).map(Scene::pack));
}
