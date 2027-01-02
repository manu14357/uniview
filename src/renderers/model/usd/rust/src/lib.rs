//! OpenUSD scenes (`.usd`, `.usda`, `.usdc`, `.usdz`) for the 3D viewer.

mod binary;
mod bytes;
mod curves;
mod error;
mod ground;
mod layer;
mod material;
mod matrix;
mod mesh;
mod package;
mod place;
mod points;
mod polygon;
mod pressed;
mod shapes;
mod skin;
mod stage;
mod subdivide;
mod text;
mod tree;

pub use error::ReadError;

use uniview_model::{PackedModel, Scene};
use wasm_bindgen::prelude::*;

pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    let unpacked = package::unpack(bytes)?;
    let package = package::Package::open(bytes, &unpacked)?;
    let build = |lenient| tree::build(stage::Stage::open(&package, lenient));
    let strict = build(false);
    let mut scene = match strict {
        Ok(built) if !built.nothing => built.scene,
        // Rather what it adds to other files, or a variant, than nothing.
        strict => match build(true) {
            Ok(mut built) if !built.nothing => {
                built.scene.notes.push("The file shows nothing by itself: its variants, or what it adds to other files, are shown.".into());
                built.scene
            }
            _ => strict?.scene,
        },
    };
    let broken = package.broken();
    if !broken.is_empty() {
        scene.notes.push(format!("Some files in the package cannot be read: {}.", broken.iter().take(4).cloned().collect::<Vec<_>>().join(", ")));
    }
    Ok(scene)
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need. Packages
    // are mostly textures.
    let share = if bytes.starts_with(b"PK") { bytes.len() / 2 } else { bytes.len().saturating_mul(4) };
    drop(Vec::<u8>::new().try_reserve_exact(share.min(1 << 26)));
    Ok(read(bytes)?.pack())
}

/// Reads a small built-in file. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.usdz")).map(Scene::pack));
}

#[cfg(test)]
mod tests {
    use super::read;

    #[test]
    fn opens_the_warm_up_file() {
        let scene = read(include_bytes!("../assets/warm-up.usdz")).unwrap();
        assert!(scene.meshes.iter().any(|mesh| mesh.triangles.len() > 50));
        assert!(scene.notes.is_empty(), "{:?}", scene.notes);
    }
}
