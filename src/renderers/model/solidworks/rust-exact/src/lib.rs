//! SolidWorks parts and assemblies (`.sldprt`, `.sldasm`) for the 3D viewer.

use cadmpeg_codec_sldprt::SldprtCodec;
use uniview_model::{PackedModel, ReadError, Scene};
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    uniview_model::read(&SldprtCodec, bytes, "SolidWorks")
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
