//! Files that break the rules end in a sentence or a smaller scene, not in a
//! panic.

mod support;

use support::*;

fn file(style: Style, container: impl Fn(&Streams) -> Vec<u8>) -> Vec<u8> {
    let mut objects = [palette(style), body(style, 1, Some(60), EXTENT, false)].concat();
    (0..4).for_each(|i| objects.extend(face(style, 1, 10 + i, Some(60 + i))));
    objects.extend(placed(style, 4, [1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0]));
    objects.extend(shapes(&[parasolid([10, 11, 12, 13])], style == Style::Packed));
    container(&vec![
        ("UG_PART/ExternalReferences", references("Top.prt", &["Bolt.prt"])),
        ("UG_PART/UG_PART", objects),
        ("UG_PART/JT", meshes(9, &[tetrahedron(0.0)])),
    ])
}

fn files() -> [Vec<u8>; 3] {
    [file(Style::Packed, newer), file(Style::Packed, |s| compound(s, 512, true)), file(Style::Plain, |s| compound(s, 4096, false))]
}

#[test]
fn survives_files_that_are_cut_short() {
    for file in files() {
        for end in (0..file.len()).step_by(7) {
            let _ = uniview_nx::read(&file[..end]);
        }
    }
}

#[test]
fn survives_wrong_bytes() {
    for (n, file) in files().into_iter().enumerate() {
        for at in (0..file.len()).step_by(3 + 2 * n) {
            for value in [0, 1, 0x80, 0xff] {
                let mut broken = file.clone();
                broken[at] = value;
                let _ = uniview_nx::read(&broken);
            }
        }
    }
}

#[test]
fn survives_chains_without_an_end() {
    let good = file(Style::Packed, |s| compound(s, 512, false));
    // The table of sectors is at the end; every sector then leads to the first.
    let table = u32::from_le_bytes(good[76..80].try_into().unwrap()) as usize * 512 + 512;
    let mut looped = good.clone();
    looped[table..].fill(0);
    assert!(uniview_nx::read(&looped).is_err());
    // The same for the entries of the directory, which then all lie beside
    // each other in a ring.
    let directory = u32::from_le_bytes(good[48..52].try_into().unwrap()) as usize * 512 + 512;
    let mut looped = good;
    for entry in 1..4 {
        let at = directory + entry * 128 + 72;
        looped[at..at + 4].copy_from_slice(&[1, 0, 0, 0]);
    }
    let _ = uniview_nx::read(&looped);
}
