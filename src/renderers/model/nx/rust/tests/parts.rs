//! Parts: their bodies, colours and what is said when there is none.

mod support;

use support::*;

/// The streams of a part with one body, whose four faces have these colours.
fn part(style: Style, colors: [Option<u32>; 4]) -> Streams {
    let numbers = [11, 12, 13, 14];
    let mut objects = [palette(style), body(style, 5, Some(60), EXTENT, false)].concat();
    for (number, color) in numbers.into_iter().zip(colors) {
        objects.extend(face(style, 5, number, color));
    }
    // An earlier state of the shape comes first, and is not asked.
    let early = [b"PS\0\0\0?: TRANSMIT FILE (deltas)".to_vec(), parasolid([14, 13, 12, 11])].concat();
    objects.extend(shapes(&[early, parasolid(numbers)], style == Style::Packed));
    vec![("UG_PART/UG_PART", objects), ("UG_PART/JT", meshes(9, &[tetrahedron(0.0)]))]
}

/// A part with bodies that each have four faces, and the JT files given.
fn bodies(listed: &[Vec<u8>], documents: &[Vec<u8>]) -> Streams {
    let mut objects = palette(Style::Packed);
    for (i, body) in listed.iter().enumerate() {
        objects.extend(body);
        (0..4).for_each(|k| objects.extend(face(Style::Packed, i as u32 + 1, 10 * i as u32 + k, Some(20 + i as u32))));
    }
    vec![("UG_PART/UG_PART", objects), ("UG_PART/JT", meshes(8, documents))]
}

fn moved(shift: f64) -> [f64; 6] {
    [shift, 0.0, 0.0, shift + 3.0, 2.0, 4.0]
}

#[test]
fn reads_both_containers() {
    let mut streams = part(Style::Packed, [Some(60); 4]);
    streams.push(("UG_PART/ExternalReferences", references("Bracket.PRT", &[])));
    let files = [
        compound(&streams, 512, false),
        compound(&streams, 512, true),
        compound(&streams, 4096, false),
        compound(&streams, 4096, true),
        newer(&streams),
    ];
    for file in files {
        let scene = read(&file);
        assert_eq!(scene.nodes.len(), 1);
        let node = &scene.nodes[0];
        assert_eq!((node.name.as_str(), &node.meshes[..], node.color, node.visible), ("Bracket", &[0][..], Some(color(60)), true));
        let triangles = jt::triangles(&scene, 0);
        assert!(triangles.len() == 4 && jt::is_closed(&triangles));
        assert!((jt::volume(&triangles) - 24e9).abs() < 1.0, "lengths are kept in metres");
        assert!(scene.notes.is_empty());
    }
}

#[test]
fn reads_all_versions_of_the_index() {
    for version in [6, 7, 8, 9] {
        let streams = vec![("UG_PART/UG_PART", vec![0; 10]), ("UG_PART/JT", meshes(version, &[tetrahedron(0.0), tetrahedron(5.0)]))];
        let scene = read(&compound(&streams, 512, false));
        let names: Vec<_> = scene.nodes.iter().map(|node| node.name.as_str()).collect();
        assert_eq!(names, ["Part", "Body 1", "Body 2"]);
        assert_eq!(scene.meshes[1].positions.iter().map(|p| p[0] as i32).min(), Some(5000));
    }
}

#[test]
fn gives_faces_their_own_colors() {
    for style in STYLES {
        let scene = read(&compound(&part(style, [Some(70), None, Some(90), Some(70)]), 512, false));
        assert_eq!(scene.nodes[0].color, None);
        // A face without a colour has that of the body.
        let expected = FACES.into_iter().zip([70, 60, 90, 70].map(color));
        assert_eq!(colors(&scene.meshes[0]), expected.collect::<Vec<_>>());
    }
}

#[test]
fn uses_the_main_color_without_exact_shapes() {
    for style in STYLES {
        let mut streams = part(style, [Some(70), Some(60), Some(90), Some(70)]);
        let end = streams[0].1.windows(13).position(|bytes| bytes == b"END_OF_HEADER").unwrap();
        streams[0].1.truncate(end);
        let scene = read(&compound(&streams, 512, false));
        assert_eq!(scene.nodes[0].color, Some(color(70)));
        assert!(scene.meshes[0].colors.is_empty());
    }
}

#[test]
fn shows_only_bodies_that_are_left() {
    let mut listed = [0.0, 10.0, 20.0].map(|shift| body(Style::Packed, 1 + shift as u32 / 10, Some(60), moved(shift), shift == 10.0));
    // A body without faces is used up by a feature.
    listed[2].extend(body(Style::Packed, 9, Some(60), moved(30.0), false));
    let documents = [30.0, 20.0, 10.0, 0.0, 40.0].map(tetrahedron);
    let scene = read(&compound(&bodies(&listed, &documents), 512, false));
    let shown: Vec<_> = scene.nodes[1..]
        .iter()
        .map(|node| {
            let start = scene.meshes[node.meshes[0] as usize].positions.iter().map(|p| p[0] as i32).min().unwrap();
            (start, node.color, node.visible)
        })
        .collect();
    let mut sorted = shown.clone();
    sorted.sort_unstable();
    assert_eq!(sorted, [(0, Some(color(20)), true), (10_000, Some(color(21)), false), (20_000, Some(color(22)), true)]);
}

#[test]
fn shows_hidden_bodies_when_there_are_no_others() {
    let listed = [body(Style::Packed, 1, None, EXTENT, true)];
    assert!(read(&compound(&bodies(&listed, &[tetrahedron(0.0)]), 512, false)).nodes[0].visible);
}

#[test]
fn takes_the_finest_mesh_of_each_body() {
    let listed = [0.0, 10.0].map(|shift| body(Style::Packed, 1 + shift as u32 / 10, None, moved(shift), false));
    let mut streams = bodies(&listed, &[tetrahedron(0.1), tetrahedron(10.1)]);
    // The other stream has only one of them.
    streams.push(("UG_PART/DisplayJT", meshes(9, &[tetrahedron(10.0)])));
    let starts = |streams: &Streams| {
        let scene = read(&newer(streams));
        let mut starts: Vec<i32> = scene.meshes.iter().map(|mesh| mesh.positions.iter().map(|p| p[0].round() as i32).min().unwrap()).collect();
        starts.sort_unstable();
        starts
    };
    assert_eq!(starts(&streams), [100, 10_000]);
    // A very large one is left out when the others are enough.
    streams[2].1.resize(600_000, 0);
    assert_eq!(starts(&streams), [100, 10_100]);
}

#[test]
fn tells_why_there_is_nothing_to_show() {
    let empty: Streams = vec![("UG_PART/UG_PART", vec![1; 5000])];
    for file in [compound(&empty, 512, false), newer(&empty)] {
        assert_eq!(error(&file), "This NX file has no bodies to show, only things like curves, sketches, a drawing or settings.");
    }
    let mut listed = empty.clone();
    listed[0].1.extend(body(Style::Packed, 1, None, EXTENT, false));
    assert!(error(&newer(&listed)).starts_with("NEEDS_EXACT:The shape in this NX part could not be read."));

    let not_nx = "This file is not a Siemens NX part, or it is damaged.";
    assert_eq!(error(b""), not_nx);
    assert_eq!(error(b"#UGC:2 PART 1234"), not_nx);
    // Other programs use the same container.
    assert_eq!(error(&compound(&vec![("Contents/Config", vec![0; 10])], 512, false)), not_nx);
}

#[test]
fn says_when_a_body_is_damaged() {
    let streams = vec![("UG_PART/UG_PART", vec![0; 10]), ("UG_PART/JT", meshes(9, &[tetrahedron(0.0), vec![b' '; 200]]))];
    let scene = read(&compound(&streams, 512, false));
    assert_eq!(scene.meshes.len(), 1);
    assert_eq!(scene.notes, ["1 body could not be read and is not shown."]);
}

const UNTURNED: [f64; 16] = [1.0, 0.0, 0.0, 1.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];

/// Two bodies of four faces each, the second hidden, with exact shapes.
fn exact_bodies(rows: [Vec<u8>; 2], is_packed: bool) -> Streams {
    let objects = [palette(Style::Packed), rows.concat()].concat();
    // The first is a body that is used up, and has the same faces.
    let files = [exact(3, [1, 2, 3, 4]), exact(7, [1, 2, 3, 4]), b"PS\0\0\0?: TRANSMIT FILE (deltas)".to_vec(), exact(8, [5, 6, 7, 8])];
    vec![("UG_PART/UG_PART", [objects, shapes(&files, is_packed)].concat())]
}

#[test]
fn draws_the_exact_shapes_without_meshes() {
    let colors_of = |k: u32| [Some(70), None, Some(90), Some(70)][k as usize];
    let plain = |number: u32, is_hidden: bool| {
        let faces = (0..4).flat_map(|k| face(Style::Plain, number, k + 1 + 4 * (number - 7), colors_of(k)));
        [body(Style::Plain, number, Some(60), EXTENT, is_hidden), faces.collect()].concat()
    };
    let early = |number: u32, is_hidden: bool| {
        let faces = (0..4).flat_map(|k| early_row(false, [number, k + 1 + 4 * (number - 7)], colors_of(k), false));
        [early_row(true, [number, 1], Some(60), is_hidden), faces.collect()].concat()
    };
    for (rows, is_packed) in [([plain(7, false), plain(8, true)], false), ([early(7, false), early(8, true)], true)] {
        let scene = read_exact(&compound(&exact_bodies(rows, is_packed), 512, false));
        assert!(scene.notes.is_empty(), "{:?}", scene.notes);
        let shown: Vec<_> = scene.nodes.iter().map(|node| (node.name.as_str(), node.visible, node.meshes.len())).collect();
        assert_eq!(shown, [("Part", true, 0), ("Body 1", true, 1), ("Body 2", false, 1)]);
        let triangles = jt::triangles(&scene, 0);
        assert!(triangles.len() == 4 && jt::is_closed(&triangles));
        assert!((jt::volume(&triangles) - 24e9).abs() < 1.0);
        let expected = FACES.into_iter().zip([70, 60, 90, 70].map(color));
        assert_eq!(colors(&scene.meshes[0]), expected.collect::<Vec<_>>());
    }
}

#[test]
fn draws_the_exact_shape_when_the_mesh_is_damaged() {
    let rows = [body(Style::Packed, 7, None, EXTENT, false), (1..=4).flat_map(|k| face(Style::Packed, 7, k, None)).collect()];
    let mut streams = exact_bodies(rows, true);
    streams.push(("UG_PART/JT", meshes(9, &[vec![b' '; 200]])));
    let scene = read_exact(&compound(&streams, 512, false));
    assert_eq!((scene.mesh_count(), scene.notes.len()), (1, 0));
    // Its uses of other files come along.
    streams[0].1.splice(..0, [early_names(false, &["Top.prt", "Bolt.prt"]), early_placed(false, None, "pc1", UNTURNED)].concat());
    let scene = read_exact(&compound(&streams, 512, false));
    let names: Vec<_> = scene.nodes.iter().map(|node| (node.name.as_str(), node.missing.as_deref())).collect();
    assert_eq!(names, [("Top", None), ("Bolt", Some("Bolt.prt"))]);
}
