//! Files that break the rules end in a sentence, not in a panic.

mod support;

use support::*;

/// A file with a bit of everything.
fn assembly(version: &'static str, pack: Pack) -> Vec<u8> {
    let mut file = File::new(version);
    let mesh = file.tetrahedron();
    file.partition(1, &[2], "Top.jt").part(2, &[12], &[3, 4, 9]).instance(3, &[10], 5).instance(4, &[11], 5);
    file.part(5, &[], &[6]).levels(6, &[7]).shape(7, &[], &mesh).partition(9, &[], "Other.jt");
    file.shift(10, [1.0, 2.0, 3.0]).shift(11, [4.0, 5.0, 6.0]).material(12, [1.0, 0.5, 0.0, 1.0], -1);
    file.property(2, "JT_PROP_NAME", "Frame").property(2, "JT_PROP_MEASUREMENT_UNITS", "Meters");
    file.pack = pack;
    file.bytes()
}

#[test]
fn says_what_it_cannot_read() {
    let error = |data: &[u8]| uniview_jt::read(data).unwrap_err().to_string();
    assert_eq!(error(b""), "This JT file could not be read: its header is not that of a JT file.");
    assert_eq!(error(&[b' '; 200]), "This JT file could not be read: its header is not that of a JT file.");
    let mut file = assembly("8.1", Pack::None);
    file[8] = b'7';
    assert_eq!(error(&file), "This JT file could not be read: its version is older than JT 8, which is not supported.");
    let mut file = assembly("10.5", Pack::None);
    file[80] = 1;
    assert_eq!(error(&file), "This JT file could not be read: it is stored in big-endian order, which is not supported.");
}

#[test]
fn survives_files_that_are_cut_short() {
    for version in VERSIONS {
        let file = assembly(version, Pack::Xz);
        assert_eq!(uniview_jt::read(&file).unwrap().notes, [""; 0]);
        for end in 0..file.len() {
            match uniview_jt::read(&file[..end]) {
                Ok(scene) => assert!(!scene.notes.is_empty(), "{version} cut at {end}"),
                Err(error) => assert!(error.to_string().starts_with("This JT file"), "{error}"),
            }
        }
    }
}

#[test]
fn survives_any_wrong_byte() {
    for version in VERSIONS {
        let file = assembly(version, Pack::Xz);
        for at in 0..file.len() {
            for value in [0, 1, 0x80, 0xff] {
                let mut broken = file.clone();
                broken[at] = value;
                let _ = uniview_jt::read(&broken);
            }
        }
    }
}

#[test]
fn survives_any_huge_number() {
    for version in VERSIONS {
        let file = assembly(version, Pack::None);
        for at in 0..file.len() - 4 {
            for value in [u32::MAX, i32::MAX as u32, 0x1000_0000, 0x10_0000] {
                let mut broken = file.clone();
                broken[at..at + 4].copy_from_slice(&value.to_le_bytes());
                let _ = uniview_jt::read(&broken);
            }
        }
    }
}

#[test]
fn counts_shapes_that_are_damaged() {
    for version in VERSIONS {
        let mut file = File::new(version);
        let mesh = file.tetrahedron();
        file.partition(1, &[2], "").part(2, &[], &[3, 4]).shape(3, &[], &mesh).shape(4, &[], &mesh[..mesh.len() / 2]);
        let scene = file.read();
        assert_eq!(scene.meshes[0].triangles.len(), 4);
        assert_eq!(scene.notes, ["1 shape could not be read and is not shown."]);
    }
}

#[test]
fn refuses_parts_that_hold_each_other() {
    let mut circle = File::new("10.5");
    circle.partition(1, &[2], "").part(2, &[], &[3]).instance(3, &[], 2);
    assert_eq!(circle.error(), "This JT file could not be read: its scene graph has no end.");
    // Twice as many in every level are more than any file has.
    let mut doubled = File::new("10.5");
    doubled.partition(1, &[2], "");
    for id in 2..60 {
        doubled.group(id, &[id + 1, id + 1], false);
    }
    assert_eq!(doubled.error(), "This JT file could not be read: its scene graph has no end.");
}
