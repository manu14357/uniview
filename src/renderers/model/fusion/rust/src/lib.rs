//! Autodesk Fusion designs (`.f3d`) and designs with the files they link to
//! (`.f3z`), for the 3D viewer.
//!
//! A file is an archive. The shapes are ASM files in it; which of them are the
//! present ones, whose they are, where they are and how they look is in the
//! records of the design.

mod design;
mod document;
mod links;
mod lzma;
mod paramesh;
mod protein;
mod scene;
mod segment;
mod zip;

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
    scene::read(bytes).map_err(|why| ReadError(why.to_owned()))
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in the many small steps the
    // allocator takes, so it grows once, to what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(8).min(1 << 29)));
    Ok(read(bytes)?.pack())
}

/// Reads a small built-in design. Browsers compile a function when it first
/// runs; after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.f3d")).map(Scene::pack));
}

#[cfg(test)]
mod tests {
    use super::read;

    const WARM_UP: &[u8] = include_bytes!("../assets/warm-up.f3d");

    #[test]
    fn opens_the_warm_up_file() {
        let scene = read(WARM_UP).unwrap();
        let names: Vec<&str> = scene.nodes.iter().map(|node| node.name.as_str()).collect();
        assert_eq!(names, ["Warm-up", "Block", "Part"]);
        // The occurrence moves its part by 15 cm.
        assert_eq!(scene.nodes[2].placement[0][3], 150.0);
        assert_eq!(scene.meshes.len(), 2);
        assert!(scene.meshes.iter().all(|mesh| mesh.triangles.len() > 100 && mesh.colors.first() == Some(&[204, 26, 26, 255])));
        assert!(scene.notes.is_empty() && !scene.y_up);
    }

    #[test]
    fn survives_damage() {
        assert!(read(b"").is_err() && read(b"PK\x05\x06").is_err());
        for cut in (0..WARM_UP.len()).step_by(7) {
            drop(read(&WARM_UP[..cut]));
        }
        // Changes inside the packed parts are found by their sums; the list of
        // parts and their names are not packed.
        let tail = WARM_UP.len().saturating_sub(400);
        for at in (tail..WARM_UP.len()).chain((0..WARM_UP.len()).step_by(13)) {
            for change in [0x01, 0x80, 0xff] {
                let mut broken = WARM_UP.to_vec();
                broken[at] ^= change;
                drop(read(&broken));
            }
        }
    }
}
