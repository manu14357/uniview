//! Assemblies: which files they are made of and where the parts are.

mod support;

use support::*;

/// A quarter turn around z, and a shift.
const TURNED: [f64; 16] = [0.0, -1.0, 0.0, 10.0, 1.0, 0.0, 0.0, 20.0, 0.0, 0.0, 1.0, 30.0, 0.0, 0.0, 0.0, 1.0];
const SHIFTED: [f64; 16] = [1.0, 0.0, 0.0, 0.5, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// Two files, of which the first is used twice.
fn assembly(style: Style, objects: &[u8]) -> Streams {
    let uses = [placed(style, 4, TURNED), placed(style, 9, SHIFTED), placed(style, 4, SHIFTED)].concat();
    vec![("UG_PART/UG_PART", [objects, &uses].concat()), ("UG_PART/ExternalReferences", references("Top.prt", &["Bolt.prt", "Frame \u{e9}.PRT"]))]
}

#[test]
fn places_the_parts() {
    for style in [Style::Packed, Style::Plain] {
        let streams = assembly(style, &[]);
        for file in [compound(&streams, 512, false), newer(&streams)] {
            let scene = read(&file);
            let nodes: Vec<_> = scene.nodes.iter().map(|node| (node.name.as_str(), node.parent, node.missing.as_deref())).collect();
            let bolt = ("Bolt", Some(0), Some("Bolt.prt"));
            assert_eq!(nodes, [("Top", None, None), bolt, ("Frame \u{e9}", Some(0), Some("Frame \u{e9}.PRT")), bolt]);
            assert_eq!(scene.nodes[1].placement, [[0.0, -1.0, 0.0, 10.0], [1.0, 0.0, 0.0, 20.0], [0.0, 0.0, 1.0, 30.0]]);
            assert_eq!(scene.nodes[3].placement[0], [1.0, 0.0, 0.0, 0.5]);
        }
    }
}

#[test]
fn converts_inches() {
    let grid: Vec<u8> = [10.0_f32, 0.25, 0.25].iter().flat_map(|v| v.to_le_bytes()).collect();
    let scene = read(&compound(&assembly(Style::Packed, &grid), 512, false));
    assert_eq!(scene.nodes[1].placement.map(|row| row[3]), [254.0, 508.0, 762.0]);
}

#[test]
fn keeps_parts_whose_file_is_not_known() {
    let mut streams = assembly(Style::Packed, &[]);
    streams[1].1 = references("Top.prt", &["Bolt.prt"]);
    let scene = read(&compound(&streams, 512, false));
    let missing: Vec<_> = scene.nodes.iter().map(|node| node.missing.as_deref()).collect();
    assert_eq!(missing, [None, Some("Bolt.prt"), None, Some("Bolt.prt")]);
}

#[test]
fn skips_what_is_not_a_placement() {
    let mut scaled = SHIFTED;
    scaled[0] = 2.0;
    let mut streams = assembly(Style::Plain, &[]);
    streams[0].1 = [placed(Style::Plain, 3, scaled), placed(Style::Plain, 4, TURNED)].concat();
    assert_eq!(read(&compound(&streams, 512, false)).nodes.len(), 2);
}

#[test]
fn shows_own_bodies_next_to_the_parts() {
    let mut streams = assembly(Style::Packed, &[]);
    streams.push(("UG_PART/JT", meshes(9, &[tetrahedron(0.0)])));
    let scene = read(&compound(&streams, 512, false));
    assert_eq!((scene.nodes[0].meshes.len(), scene.nodes.len()), (1, 4));
    // The idealized part of a simulation has its bodies from the other file.
    streams[1].1 = references("Frame_fem1_i.prt", &["Frame.prt"]);
    let scene = read(&compound(&streams, 512, false));
    assert_eq!((scene.nodes[0].meshes.len(), scene.nodes.len()), (1, 1));
}

#[test]
fn reads_assemblies_without_a_stream_of_references() {
    let names = ["Top.prt", "Bolt.prt", "Frame.prt", "Nut.prt"];
    for is_packed in [false, true] {
        // Without numbers, parts are told by where they were made.
        for numbers in [[Some(40), Some(41)], [None, None]] {
            let place = |k: usize, matrix| early_placed(is_packed, numbers[k], ["pc1.1000.0", "pc1.2000.0"][k], matrix);
            let uses = [place(0, TURNED), place(1, SHIFTED), place(0, SHIFTED)].concat();
            let streams = vec![("UG_PART/UG_PART", [early_names(is_packed, &names), vec![0; 9], uses].concat())];
            let scene = read(&compound(&streams, 512, false));
            let nodes: Vec<_> = scene.nodes.iter().map(|node| (node.name.as_str(), node.missing.as_deref())).collect();
            assert_eq!(nodes, [("Top", None), ("Bolt", Some("Bolt.prt")), ("Frame", Some("Frame.prt")), ("Bolt", Some("Bolt.prt"))]);
            assert_eq!(scene.nodes[1].placement, [[0.0, -1.0, 0.0, 10.0], [1.0, 0.0, 0.0, 20.0], [0.0, 0.0, 1.0, 30.0]]);
        }
    }
}
