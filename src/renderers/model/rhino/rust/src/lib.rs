//! Rhino models (`.3dm`) for the 3D viewer.
//!
//! Rhino stores triangles with most shapes. This reader takes them from the
//! file, and builds extrusions and subdivision surfaces itself. Files with
//! solids that have no triangles are for the larger reader in `rust-exact`,
//! which uses this one for everything else.

pub mod archive;
mod brep;
mod cap;
mod curve;
pub mod document;
mod extrusion;
mod mesh;
mod model;
mod subd;
#[cfg(any(test, feature = "testing"))]
pub mod testing;

use uniview_model::Scene;
#[cfg(feature = "engine")]
use uniview_model::PackedModel;
#[cfg(feature = "engine")]
use wasm_bindgen::prelude::*;

use archive::MAGIC;
use document::Document;
pub use model::{build, Solids, Solver};

/// Why a file cannot be shown; displayed, a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReadError {
    NotRhino,
    Empty,
    /// The file is one for the exact reader.
    NeedsExact,
}

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotRhino => "This is not a Rhino file, or it is damaged.",
            Self::Empty => {
                "No 3D shape was found in this Rhino file. It may hold only curves and text, or a kind of shape that cannot be read yet."
            }
            Self::NeedsExact => {
                "NEEDS_EXACT:This Rhino file has shapes without triangles to show. Open it in Rhino, switch to a shaded view and save it again."
            }
        })
    }
}

impl std::error::Error for ReadError {}

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    match Document::read(bytes) {
        Some(document) => build(&document, None),
        // Files of Rhino 1 are built in another way.
        None if bytes.starts_with(MAGIC) => Err(ReadError::NeedsExact),
        None => Err(ReadError::NotRhino),
    }
}

#[cfg(feature = "engine")]
#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in small steps, so it grows once, to
    // what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(4).min(1 << 29)));
    Ok(read(bytes)?.pack())
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[cfg(feature = "engine")]
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(WARM_UP).map(Scene::pack));
}

#[cfg(any(test, feature = "engine"))]
const WARM_UP: &[u8] = include_bytes!("../assets/warm-up.3dm");

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_the_warm_up_file() {
        let file = testing::one_of_each();
        if std::env::var_os("WRITE_WARM_UP").is_some() {
            std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/warm-up.3dm"), &file).expect("written");
        }
        for file in [&file, WARM_UP] {
            let scene = read(file).expect("a model");
            assert_eq!(scene.meshes.len(), 4);
            assert_eq!(scene.nodes.len(), 8);
            assert!(scene.notes.is_empty());
        }
    }

    #[test]
    fn tells_other_files_from_old_ones() {
        assert_eq!(read(b"solid cube").err(), Some(ReadError::NotRhino));
        assert_eq!(read(b"3D Geometry File Format        1").err(), Some(ReadError::NeedsExact));
    }
}
