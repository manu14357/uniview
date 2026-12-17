//! Onshape bundles (`.onshape-bundle`) for the 3D viewer.

use cadmpeg_codec_onshape::OnshapeCodec;
use cadmpeg_codec_step::StepCodec;
use cadmpeg_ir::codec::CodecBackend;
use uniview_model::{PackedModel, ReadError, Scene};
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    // A bundle holds its shapes as a STEP file.
    let codec = OnshapeCodec::new(|ctx, view| StepCodec::default().decode_impl(ctx, view));
    uniview_model::read(&codec, bytes, "Onshape")
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    Ok(read(bytes)?.pack())
}
