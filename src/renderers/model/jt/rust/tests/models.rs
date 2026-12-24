//! What is in a JT file comes out as the parts of a scene.

mod support;

use support::*;
use uniview_model::DEFAULT_COLOR;

#[track_caller]
fn check_tetrahedron(file: &File) {
    let triangles = triangles(&file.read(), 0);
    assert_eq!(triangles.len(), 4, "{}", file.version);
    assert!(is_closed(&triangles), "{}", file.version);
    assert_eq!(volume(&triangles), 24.0, "{}", file.version);
}

#[test]
fn reads_a_solid_of_every_version() {
    for version in VERSIONS {
        let mut file = File::with_shape(version, File::tetrahedron);
        for pack in [Pack::None, Pack::Zlib, Pack::Xz] {
            file.pack = pack;
            check_tetrahedron(&file);
        }
        let scene = file.read();
        assert_eq!(scene.version, format!("JT {version}"));
        assert_eq!(scene.notes, [""; 0]);
        assert_eq!(scene.nodes.len(), 1);
        assert_eq!(scene.nodes[0].name, "Solid");
        assert!(scene.meshes[0].colors.is_empty() && scene.meshes[0].normals.is_empty());
        check_tetrahedron(&File::with_shape(version, File::rounded_tetrahedron));
    }
}

#[test]
fn keeps_the_normals_of_the_points() {
    let normals = [[-0.6, -0.8, 0.0], [0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]];
    for version in ["9.5", "10.5"] {
        let file = File::with_shape(version, |file| file.mesh(&normals));
        check_tetrahedron(&file);
        let mesh = &file.read().meshes[0];
        assert_eq!(mesh.normals.len(), 4);
        for (position, normal) in mesh.positions.iter().zip(&mesh.normals) {
            let corner = CORNERS.iter().position(|c| c.map(f64::from) == *position).unwrap();
            assert_eq!(*normal, normals[corner]);
        }
    }
}

#[test]
fn keeps_the_colours_of_the_vertices() {
    let colors = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0], [0.5; 3]];
    let mesh = &File::with_shape("8.1", |file| file.strip(&colors)).read().meshes[0];
    assert_eq!(mesh.colors.len(), mesh.positions.len());
    for (position, color) in mesh.positions.iter().zip(&mesh.colors) {
        let corner = CORNERS.iter().position(|c| c.map(f64::from) == *position).unwrap();
        assert_eq!(*color, [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [128, 128, 128, 255]][corner]);
    }
}

#[test]
fn places_a_part_many_times() {
    for version in VERSIONS {
        let mut file = File::new(version);
        let mesh = file.tetrahedron();
        // A quarter turn about z: x becomes y, and y becomes -x.
        let turned = [0.0, 1.0, 0.0, 0.0, -1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 5.0, 6.0, 7.0, 1.0];
        file.partition(1, &[2], "Top.jt").part(2, &[], &[3, 4]).instance(3, &[10], 5).instance(4, &[11], 5);
        file.part(5, &[], &[6]).shape(6, &[], &mesh).shift(10, [1.0, 2.0, 3.0]).transform(11, turned);
        file.property(2, "JT_PROP_NAME", "Frame.asm;0;0:").property(5, "JT_PROP_NAME", "Bolt.part;2;1:");
        file.property(2, "JT_PROP_MEASUREMENT_UNITS", "Inches");
        let scene = file.read();
        assert_eq!(scene.meshes.len(), 1);
        let nodes: Vec<_> = scene.nodes.iter().map(|n| (n.name.as_str(), n.parent, n.meshes.as_slice())).collect();
        assert_eq!(nodes, [("Frame", None, &[][..]), ("Bolt", Some(0), &[0]), ("Bolt", Some(0), &[0])]);
        assert_eq!(scene.nodes[1].placement.map(|row| row[3]), [25.4, 2.0 * 25.4, 3.0 * 25.4]);
        let expected = [[0.0, -1.0, 0.0, 5.0 * 25.4], [1.0, 0.0, 0.0, 6.0 * 25.4], [0.0, 0.0, 1.0, 7.0 * 25.4]];
        assert_eq!(scene.nodes[2].placement, expected);
        assert_eq!(scene.meshes[0].positions.iter().map(|p| p[2]).fold(0.0, f64::max), 4.0 * 25.4);
    }
}

#[test]
fn shows_the_finest_level() {
    for version in VERSIONS {
        let mut file = File::new(version);
        let mesh = file.tetrahedron();
        // Here the first level has nothing to show.
        file.partition(1, &[2], "").part(2, &[], &[3]).levels(3, &[4, 5, 6]);
        file.group(4, &[], false).group(5, &[7], false).group(6, &[8], false).shape(7, &[], &mesh).shape(8, &[], &mesh);
        assert_eq!(file.read().meshes[0].triangles.len(), 4);
    }
}

#[test]
fn hides_what_the_file_hides() {
    for version in VERSIONS {
        for (chosen, shown) in [(-1, 4), (1, 8)] {
            let mut file = File::new(version);
            let mesh = file.tetrahedron();
            file.partition(1, &[2], "").part(2, &[], &[3, 4, 5]).group(3, &[6], true).group(4, &[7], false);
            file.switch(5, &[8, 9], chosen).shape(6, &[], &mesh).shape(7, &[], &mesh).shape(8, &[], &mesh).shape(9, &[], &mesh);
            assert_eq!(file.read().meshes[0].triangles.len(), shown);
        }
    }
}

#[test]
fn paints_parts_and_faces() {
    const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
    const GLASS: [f32; 4] = [0.0, 0.0, 1.0, 0.5];
    for version in VERSIONS {
        let mut file = File::new(version);
        let mesh = file.tetrahedron();
        // The material nearest to the shape counts.
        file.partition(1, &[2], "").part(2, &[10], &[3, 4]).shape(3, &[], &mesh).shape(4, &[11], &mesh);
        file.material(10, RED, -1).material(11, GLASS, -1);
        let mesh = &file.read().meshes[0];
        let (first, second) = mesh.colors.split_at(mesh.colors.len() / 2);
        assert!(first.iter().all(|c| *c == [255, 0, 0, 255]) && second.iter().all(|c| *c == [0, 0, 255, 128]));
    }
    let mut file = File::new("10.5");
    let mesh = file.tetrahedron();
    file.partition(1, &[2], "").part(2, &[10, 11, 12], &[3]).shape(3, &[], &mesh);
    file.material(10, RED, 4).material(11, GLASS, 7).palette_map(12, &[4, 7, -1, 4]);
    let scene = file.read();
    let mesh = &scene.meshes[0];
    let faces: Vec<_> = mesh.triangles.iter().map(|t| t.map(|i| mesh.colors[i as usize])).collect();
    assert_eq!(faces, [[[255, 0, 0, 255]; 3], [[0, 0, 255, 128]; 3], [DEFAULT_COLOR; 3], [[255, 0, 0, 255]; 3]]);
    assert!(is_closed(&triangles(&scene, 0)));
}

#[test]
fn keeps_the_outside_of_a_mirrored_shape() {
    for version in VERSIONS {
        let mut file = File::new(version);
        let mirror = [-1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0];
        let mesh = file.tetrahedron();
        file.partition(1, &[2], "").part(2, &[], &[3]).shape(3, &[10], &mesh).transform(10, mirror);
        check_tetrahedron(&file);
        assert!(file.read().meshes[0].positions.iter().all(|p| p[0] <= 0.0));
    }
}

#[test]
fn reads_boxes() {
    for version in ["9.0", "10.0"] {
        let scene = File::with_shape(version, |file| file.solid_box([1.0, 2.0, 3.0], [2.0, 3.0, 4.0])).read();
        let triangles = triangles(&scene, 0);
        assert!(is_closed(&triangles));
        assert_eq!((triangles.len(), volume(&triangles)), (12, 6.0 * 24.0));
        let mesh = &scene.meshes[0];
        assert!(mesh.positions.iter().all(|p| (p[0] == 1.0 || p[0] == 3.0) && (p[1] == 2.0 || p[1] == 5.0) && (p[2] == 3.0 || p[2] == 7.0)));
        // Every normal points away from the middle, along its own face.
        for (corners, [a, ..]) in mesh.triangles.iter().zip(&triangles) {
            let normal = mesh.normals[corners[0] as usize].map(f64::from);
            let outward: f64 = [2.0, 3.5, 5.0].iter().zip(a).zip(normal).map(|((middle, a), n)| (a - middle) * n).sum();
            assert!(outward > 0.0);
        }
    }
}

#[test]
fn names_the_files_of_an_assembly() {
    for version in VERSIONS {
        let mut file = File::new(version);
        file.partition(1, &[2], "Top.jt").part(2, &[], &[3]).instance(3, &[10], 4).shift(10, [5.0, 0.0, 0.0]);
        file.partition(4, &[], "parts\\Bolt M8.jt");
        let part = &file.read().nodes[1];
        assert_eq!((part.name.as_str(), part.missing.as_deref()), ("Bolt M8", Some("Bolt M8.jt")));
        assert_eq!(part.placement[0][3], 5.0);
    }
}

#[test]
fn tells_of_parts_without_triangles() {
    for version in VERSIONS {
        let mut file = File::new(version);
        let mesh = file.tetrahedron();
        file.partition(1, &[2], "").part(2, &[], &[]).property(2, "JT_LLPROP_XTBREP", "");
        assert_eq!(file.error(), "This JT file holds no triangles to show. 1 part is stored as an exact shape only and is not shown.");

        let mut file = File::new(version);
        file.partition(1, &[2], "").part(2, &[], &[3, 4]).part(3, &[], &[5]).part(4, &[], &[]).shape(5, &[], &mesh);
        file.property(3, "JT_LLPROP_XTBREP", "").property(4, "JT_LLPROP_XTBREP", "");
        assert_eq!(file.read().notes, ["1 part is stored as an exact shape only and is not shown."]);

        let mut file = File::new(version);
        file.partition(1, &[2], "").part(2, &[], &[]);
        assert_eq!(file.error(), "This JT file holds no 3D shape that can be shown.");
    }
}

#[test]
fn reads_a_document_inside_another_file() {
    for version in VERSIONS {
        let data = [File::with_shape(version, File::tetrahedron).bytes(), vec![0xab; 100]].concat();
        let scene = uniview_jt::read_embedded(&data, 1000.0).unwrap();
        assert_eq!(volume(&triangles(&scene, 0)), 24e9);
    }
}

/// The small file that an outline of `file` makes, with what it takes from the file.
fn outlined(file: &[u8], most: usize) -> Option<(Vec<u8>, usize)> {
    let outline = uniview_jt::outline(file, most).unwrap()?;
    let mut small = outline.start;
    for (offset, length) in &outline.segments {
        small.extend_from_slice(&file[*offset..offset + length]);
    }
    Some((small, outline.segments.len()))
}

#[test]
fn outlines_a_large_file_with_its_coarse_shapes() {
    let large = [0.0, 0.0, 0.0, 3000.0, 4000.0, 0.0, 9.0];
    let tiny = [0.0, 0.0, 0.0, 3.0, 4.0, 5.0, 9.0];
    for version in VERSIONS {
        for pack in [Pack::None, Pack::Xz] {
            let mut file = File::new(version);
            let (fine, coarse) = (file.rounded_tetrahedron(), file.tetrahedron());
            file.partition(1, &[2], "Top.jt").part(2, &[], &[3, 4, 9]).instance(3, &[], 5).instance(4, &[], 6);
            file.part(5, &[], &[10]).levels(10, &[11, 12]).shape_in(11, &[], &fine, &large).shape_in(12, &[], &coarse, &large);
            file.part(6, &[], &[13]).shape_in(13, &[], &fine, &tiny).group(9, &[14], true).shape_in(14, &[], &fine, &large);
            file.property(5, "JT_PROP_NAME", "Plate");
            file.pack = pack;
            let whole = file.bytes();
            // Neither the fine shape nor the tiny and the hidden one.
            let (small, count) = outlined(&whole, whole.len()).unwrap();
            assert_eq!(count, 1, "{version}");
            let scene = uniview_jt::read(&small).unwrap();
            assert_eq!(scene.nodes.iter().map(|node| &node.name).collect::<Vec<_>>(), file.read().nodes.iter().map(|node| &node.name).collect::<Vec<_>>());
            assert_eq!((scene.meshes.len(), scene.meshes[0].triangles.len()), (1, 4));
            // The large shape does not fit.
            assert!(outlined(&whole, 40).is_none());
        }
    }
}

#[test]
fn outlines_take_no_level_that_leaves_out_parts() {
    let extent = |x: f32, area: f32| [0.0, 0.0, 0.0, x, 10.0, 10.0, area];
    for version in VERSIONS {
        // The coarsest level has less area, and the one before it less extent, though each looks complete by the other.
        for (levels, taken) in [([(100.0, 50.0), (99.0, 48.0), (98.0, 47.0)], 5), ([(100.0, 50.0), (99.0, 48.0), (99.0, 20.0)], 4), ([(100.0, 50.0), (60.0, 48.0), (99.0, 20.0)], 3)] {
            let mut file = File::new(version);
            let mesh = file.tetrahedron();
            file.partition(1, &[2], "").part(2, &[], &[9]).levels(9, &[3, 4, 5]);
            for (id, (x, area)) in (3..).zip(levels) {
                file.shape_in(id, &[], &mesh, &extent(x, area));
            }
            let whole = file.bytes();
            let outline = uniview_jt::outline(&whole, whole.len()).unwrap().unwrap();
            assert_eq!(outline.segments.len(), 1);
            assert_eq!(whole[outline.segments[0].0], taken | 0x80, "{version}");
        }
    }
}

#[test]
fn outlines_survive_any_wrong_byte() {
    let mut file = File::new("10.5");
    let mesh = file.tetrahedron();
    file.partition(1, &[2], "").part(2, &[], &[3]).levels(3, &[4, 5]).shape_in(4, &[], &mesh, &[0.0; 7]).shape(5, &[], &mesh);
    let file = file.bytes();
    assert!(outlined(&file, 10_000).is_some());
    for at in 0..file.len() {
        for value in [0, 1, 0x80, 0xff] {
            let mut broken = file.clone();
            broken[at] = value;
            let _ = uniview_jt::outline(&broken, 10_000);
        }
        let _ = uniview_jt::outline(&file[..at], 10_000);
    }
}
