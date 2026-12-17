//! Bodies of newer Solid Edge files.
//!
//! Older versions store the body as a Parasolid partition (`STREAM0.P_B`).
//! Newer ones store a plain Parasolid transmit file (`STREAM0.X_B`), which is
//! the same as a `.x_b` file.

use cadmpeg_codec_xt::XtCodec;
use uniview_model::Scene;

use crate::container::Container;

/// The bodies stored as transmit files, if there are any that can be read.
pub(crate) fn read(container: &Container) -> Option<Scene> {
    let mut scene: Option<Scene> = None;
    for file in container.streams(is_transmit_file) {
        let Ok(bodies) = uniview_model::read(&XtCodec, file, "Solid Edge") else { continue };
        match &mut scene {
            Some(scene) => scene.append(bodies),
            None => scene = Some(bodies),
        }
    }
    scene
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
        assert!(Container::open(b"not a compound file", read).is_none());
        assert!(Container::open(&[], read).is_none());
    }
}
