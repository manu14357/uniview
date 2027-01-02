//! Files of NX: a table, and then a JT document for every body.

mod support;

use support::*;

/// `wide` is the newer form of the table.
fn table(wide: bool, documents: &[(u64, Vec<u8>)]) -> Vec<u8> {
    let number = |value: u64| value.to_le_bytes()[..if wide { 8 } else { 4 }].to_vec();
    let mut data: Vec<u8> = [if wide { 9u32 } else { 8 }, documents.len() as u32, 0].iter().flat_map(|word| word.to_le_bytes()).collect();
    let mut at = data.len() + documents.len() * if wide { 16 } else { 8 };
    for (body, document) in documents {
        data.extend([number(*body), number(at as u64)].concat());
        at += document.len();
    }
    data.extend(documents.iter().flat_map(|(_, document)| document.clone()));
    data
}

/// A body as NX writes it, moved and scaled. It states no unit.
fn body(by: [f64; 3], scale: f64) -> Vec<u8> {
    let mut file = File::new("9.5");
    let mesh = file.tetrahedron();
    let matrix = [scale, 0.0, 0.0, 0.0, 0.0, scale, 0.0, 0.0, 0.0, 0.0, scale, 0.0, by[0], by[1], by[2], 1.0];
    file.partition(1, &[2], "embedded in PRT file").part(2, &[], &[3]).shape(3, &[10], &mesh).transform(10, matrix);
    file.bytes()
}

#[test]
fn reads_all_bodies_in_metres() {
    for wide in [false, true] {
        let file = table(wide, &[(501, body([0.0; 3], 0.001)), (502, body([0.1, 0.0, 0.0], 0.001))]);
        let scene = uniview_jt::read(&file).unwrap();
        assert_eq!(scene.nodes.iter().map(|node| node.name.as_str()).collect::<Vec<_>>(), ["Body 1", "Body 2"]);
        assert_eq!((scene.version.as_str(), scene.notes.len()), ("JT 9.5", 0));
        for (node, x) in scene.nodes.iter().zip([0.0, 100.0]) {
            let triangles = triangles(&scene, node.meshes[0] as usize);
            assert!((volume(&triangles) - 24.0).abs() < 1e-6);
            assert!((triangles.iter().flatten().map(|p| p[0]).fold(f64::MAX, f64::min) - x).abs() < 1e-6);
        }
    }
    let single = uniview_jt::read(&body([0.0; 3], 0.001)).unwrap();
    assert_eq!(single.nodes[0].name, "Body");
    assert!((volume(&triangles(&single, 0)) - 24.0).abs() < 1e-6);
}

#[test]
fn shows_a_body_once() {
    // The same again, with another number; and another place with the same number.
    let file = table(true, &[(1, body([0.0; 3], 1.0)), (2, body([0.0; 3], 1.0)), (3, body([0.0, 9.0, 0.0], 1.0)), (1, body([1.0; 3], 1.0))]);
    assert_eq!(uniview_jt::read(&file).unwrap().nodes.len(), 2);
    // Inside another, and with a face in common, but not the same.
    let file = table(true, &[(1, body([0.0; 3], 1.0)), (2, body([0.2; 3], 0.5)), (3, body([0.0; 3], 0.5))]);
    assert_eq!(uniview_jt::read(&file).unwrap().nodes.len(), 3);
}

#[test]
fn tells_of_bodies_that_are_damaged() {
    let whole = body([0.0; 3], 1.0);
    let cut = whole[..150].to_vec();
    let scene = uniview_jt::read(&table(false, &[(1, cut.clone()), (2, whole)])).unwrap();
    assert_eq!((scene.nodes.len(), scene.notes), (1, vec!["1 body could not be read and is not shown.".to_owned()]));
    let error = uniview_jt::read(&table(false, &[(1, cut)])).unwrap_err().to_string();
    assert_eq!(error, "This JT file holds no triangles to show. 1 body could not be read and is not shown.");
}

#[test]
fn has_no_outline() {
    let file = table(false, &[(1, body([0.0; 3], 1.0))]);
    assert!(uniview_jt::outline(&file, file.len()).unwrap().is_none());
}

#[test]
fn survives_any_wrong_byte() {
    let file = table(false, &[(1, body([0.0; 3], 1.0)), (2, body([0.0; 3], 1.0))]);
    for at in 0..file.len() {
        for value in [0, 0x80, 0xff] {
            let mut broken = file.clone();
            broken[at] = value;
            let _ = uniview_jt::read(&broken);
        }
        let _ = uniview_jt::read(&file[..at]);
    }
}
