//! Files that hold nothing but triangles, as 3D printers and modelling programs
//! exchange them: STL, OBJ and 3MF, for the 3D viewer.

mod corners;
mod obj;
mod polygon;
mod stl;
mod tags;
mod threemf;
#[path = "../../../freecad/rust/src/zip.rs"]
mod zip;

use uniview_model::{PackedModel, Scene};
use wasm_bindgen::prelude::*;

/// Why a file cannot be shown, as a sentence for the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReadError(&'static str);

impl std::fmt::Display for ReadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.0)
    }
}

impl std::error::Error for ReadError {}

const UNKNOWN: ReadError = ReadError("This is not an STL, OBJ or 3MF file, or it is damaged.");
/// A model with more triangles is shown without the edges between them: most
/// often it is a scan, where they would cover all of it.
const MANY_TRIANGLES: usize = 1_000_000;

/// The endings of these files are often wrong, so the content decides.
pub fn read(bytes: &[u8]) -> Result<Scene, ReadError> {
    if bytes.starts_with(b"PK") {
        return threemf::read(bytes);
    }
    if stl::is_binary(bytes) {
        return stl::read_binary(bytes);
    }
    if stl::is_text(bytes) {
        return stl::read_text(bytes);
    }
    if obj::is_obj(bytes) {
        return obj::read(bytes);
    }
    if stl::is_damaged_binary(bytes) {
        return stl::read_binary(bytes);
    }
    Err(UNKNOWN)
}

/// The first three numbers of a line of text. `None` if one is missing or wrong.
fn numbers(text: &[u8]) -> Option<[f32; 3]> {
    let mut words = text.split(u8::is_ascii_whitespace).filter(|word| !word.is_empty());
    let mut next = || number(words.next()?);
    Some([next()?, next()?, next()?])
}

fn number(word: &[u8]) -> Option<f32> {
    std::str::from_utf8(word).ok()?.parse().ok()
}

#[wasm_bindgen]
pub fn open(bytes: &[u8]) -> Result<PackedModel, JsError> {
    // WebAssembly memory is slow to grow in small steps, so it grows once, to
    // what most files need.
    drop(Vec::<u8>::new().try_reserve_exact(bytes.len().saturating_mul(4).min(1 << 30)));
    Ok(read(bytes)?.pack())
}

/// Reads small built-in files. Browsers compile a function when it first runs;
/// after this the first file opens as fast as later ones.
#[wasm_bindgen(js_name = warmUp)]
pub fn warm_up() {
    drop(read(include_bytes!("../assets/warm-up.stl")).map(Scene::pack));
    drop(read(include_bytes!("../assets/warm-up.obj")).map(Scene::pack));
    drop(read(include_bytes!("../assets/warm-up.3mf")).map(Scene::pack));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_the_warm_up_files() {
        // To make them anew: UPDATE=1 cargo test
        if std::env::var_os("UPDATE").is_some() {
            let write = |name: &str, bytes: &[u8]| std::fs::write(format!("{}/assets/{name}", env!("CARGO_MANIFEST_DIR")), bytes).unwrap();
            write("warm-up.stl", &stl::tests::binary(b"", &stl::tests::cube(), |i| if i < 6 { 0xfc00 } else { 0 }));
            write("warm-up.obj", obj::tests::CUBE.as_bytes());
            write("warm-up.3mf", &threemf::tests::sample());
        }
        let files: [&[u8]; 3] = [include_bytes!("../assets/warm-up.stl"), include_bytes!("../assets/warm-up.obj"), include_bytes!("../assets/warm-up.3mf")];
        for file in files {
            let scene = read(file).unwrap();
            assert_eq!(scene.meshes.iter().map(|mesh| mesh.triangles.len()).sum::<usize>() % 12, 0);
        }
    }

    #[test]
    fn refuses_other_files() {
        for file in [&b""[..], b"solid", b"a text about v and f\n", b"PK\x03\x04", &[0x64; 200], &[0xff; 200]] {
            assert!(read(file).is_err());
        }
        // A program in machine code has the ending .obj as well.
        assert_eq!(read(&[&b"\x64\x86\x02\0"[..], &[0; 300]].concat()).unwrap_err(), UNKNOWN);
    }
}
