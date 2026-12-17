//! Bodies of newer Solid Edge files.
//!
//! Older versions store the body as a Parasolid partition (`STREAM0.P_B`).
//! Newer ones store a plain Parasolid transmit file (`STREAM0.X_B`), which is
//! the same as a `.x_b` file.

use std::io::Cursor;

use cadmpeg_codec_xt::XtCodec;
use cadmpeg_container::compound::{CompoundEntry, CompoundSnapshot};
use cadmpeg_core::decode::{DecodeArena, DecodeContext, DecodeDemand, DecodeDepth, DecodePolicy};
use uniview_model::Scene;

/// The bodies stored as transmit files, if there are any that can be read.
pub(crate) fn read(bytes: &[u8]) -> Option<Scene> {
    let mut scene: Option<Scene> = None;
    for file in transmit_files(bytes) {
        let Ok(bodies) = uniview_model::read(&XtCodec, &file, "Solid Edge") else { continue };
        match &mut scene {
            Some(scene) => scene.append(bodies),
            None => scene = Some(bodies),
        }
    }
    scene
}

fn transmit_files(bytes: &[u8]) -> Vec<Vec<u8>> {
    let arena = DecodeArena::new();
    let policy = DecodePolicy::default();
    let demand = DecodeDemand::at(DecodeDepth::Geometry);
    let Ok((ctx, root)) = DecodeContext::read_root(&mut Cursor::new(bytes), &arena, &policy, demand) else {
        return Vec::new();
    };
    let Ok(container) = CompoundSnapshot::new(&ctx, root) else { return Vec::new() };
    let streams = container.entries().iter().filter_map(|entry| match entry {
        CompoundEntry::Stream(stream) if is_transmit_file(stream.path()) => Some(stream),
        _ => None,
    });
    streams.filter_map(|stream| Some(container.open(&ctx, stream).ok()?.window().to_vec())).collect()
}

/// `PARASOLID/STREAM<number>.X_B`
fn is_transmit_file(path: &str) -> bool {
    path.strip_prefix("PARASOLID/STREAM")
        .and_then(|name| name.strip_suffix(".X_B"))
        .is_some_and(|number| !number.is_empty() && number.bytes().all(|b| b.is_ascii_digit()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_streams_by_name() {
        assert!(is_transmit_file("PARASOLID/STREAM0.X_B"));
        assert!(is_transmit_file("PARASOLID/STREAM12.X_B"));
        for other in ["PARASOLID/STREAM0.P_B", "PARASOLID/STREAM.X_B", "STREAM0.X_B", "PARASOLID/STREAM0.X_B.bak"] {
            assert!(!is_transmit_file(other), "{other}");
        }
    }

    #[test]
    fn other_bytes_hold_no_bodies() {
        assert!(read(b"not a compound file").is_none());
        assert!(read(&[]).is_none());
    }
}
