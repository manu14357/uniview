//! Solid Edge parts, sheet metal and assemblies (`.par`, `.psm`, `.asm`) for the 3D viewer.

mod assembly;
mod bytes;
mod container;
mod display;
mod newer;

use cadmpeg_codec_solidedge::SolidEdgeCodec;
use uniview_model::{PackedModel, ReadError, Scene};
use wasm_bindgen::prelude::*;

use container::Container;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    if let Some(assembly) = Container::open(bytes, assembly::read) {
        return Ok(assembly);
    }
    match uniview_model::read(&SolidEdgeCodec, bytes, "Solid Edge") {
        Err(error) => Container::open(bytes, newer::read).ok_or(error),
        scene => scene,
    }
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
