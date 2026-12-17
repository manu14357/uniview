//! Autodesk Fusion designs (`.f3d`) for the 3D viewer.

use cadmpeg_codec_f3d::F3dCodec;
use uniview_model::{PackedModel, ReadError, Scene};
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    uniview_model::read(&F3dCodec, bytes, "Fusion 360")
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
