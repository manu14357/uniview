//! glTF 2.0 files (`.glb`, `.gltf`) for the 3D viewer.

mod accessor;
mod draco;
mod error;
mod file;
mod matrix;
mod mesh;
mod meshopt;
mod schema;
mod surface;
mod tree;

pub use error::ReadError;

use uniview_model::{PackedModel, Scene};
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let parts = file::split(bytes)?;
    let json = String::from_utf8_lossy(parts.json);
    let document = file::parse(&json)?;
    tree::build(&document, &accessor::Data::new(&document, parts.binary))
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
