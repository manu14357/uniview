//! Parts: their bodies, colours and edges, and what is said without any.

mod support;

use support::*;
use uniview_model::{Mesh, Scene};

fn area(mesh: &Mesh) -> f64 {
    let half = |[a, b, c]: [[f64; 3]; 3]| {
        let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
        let cross = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        cross.iter().map(|v| v * v).sum::<f64>().sqrt() / 2.0
    };
    mesh.triangles.iter().map(|triangle| half(triangle.map(|i| mesh.positions[i as usize]))).sum()
}

fn read(segment: &Segment) -> Scene {
    uniview_inventor::read(&single(segment)).unwrap()
}

#[test]
fn reads_a_box_of_every_layout() {
    for version in [12, 15, 18, 25, 30] {
        for zstd in [false, true] {
            let mut segment = Segment::new("PmGraphicsSegment", version);
            add_cuboid(&mut segment, [1.0, 2.0, 3.0], true);
            let streams = segment.streams(["Ma", "Ba"], zstd);
            let name = document("C:\\Parts\\Box 1.2.ipt", "Main", &[], &[]);
            let scene = uniview_inventor::read(&file(&[streams], name)).unwrap();
            assert_eq!(scene.version, format!("Autodesk Inventor {}", 1996 + u32::from(version)));
            assert_eq!((scene.nodes.len(), scene.nodes[0].name.as_str()), (1, "Box 1.2"));
            assert!(scene.notes.is_empty());

            let mesh = &scene.meshes[0];
            assert_eq!((mesh.positions.len(), mesh.triangles.len()), (24, 12));
            // Centimetres become millimetres.
            assert!((area(mesh) - 2200.0).abs() < 1e-6, "{}", area(mesh));
            assert_eq!(mesh.normals[0], [0.0, 0.0, -1.0]);
            // One face has a colour of its own, the others that of the body.
            assert_eq!((mesh.colors[0], mesh.colors[4], mesh.colors[8]), ([255, 0, 0, 255], [0, 0, 255, 255], [255, 0, 0, 255]));
            let edges = mesh.edges.as_ref().unwrap();
            assert_eq!(edges.len(), 2);
            assert_eq!(edges[0][1], [0.0, 20.0, 0.0]);
        }
    }
}

#[test]
fn names_several_bodies() {
    let mut segment = Segment::new("PmGraphicsSegment", 25);
    add_cuboid(&mut segment, [1.0; 3], true);
    add_cuboid(&mut segment, [2.0; 3], true);
    add_cuboid(&mut segment, [3.0; 3], false);
    let scene = read(&segment);
    let names: Vec<&str> = scene.nodes.iter().map(|node| node.name.as_str()).collect();
    assert_eq!(names, ["Part", "Solid 1", "Solid 2", "Surface 1"]);
}

#[test]
fn leaves_out_documents_within_the_file() {
    let [mut part, mut print] = [(); 2].map(|_| Segment::new("PmGraphicsSegment", 25));
    add_cuboid(&mut print, [9.0; 3], true);
    add_cuboid(&mut part, [1.0; 3], true);
    let segments = [print.streams(["Other/Ma", "Other/Ba"], false), part.streams(["Ma", "Ba"], false)];
    let name = document("C:\\Box.ipt*LocalDocs*1*Box_3DPrint", "Main", &[], &[]);
    let scene = uniview_inventor::read(&file(&segments, name)).unwrap();
    assert_eq!((scene.nodes.len(), scene.nodes[0].name.as_str()), (1, "Box"));
    assert!((area(&scene.meshes[0]) - 600.0).abs() < 1e-6);
}

#[test]
fn makes_normals_that_are_missing() {
    let mut segment = Segment::new("PmGraphicsSegment", 25);
    let style = segment.style(BODY_COLOR, RED, None);
    let face = segment.face(0, &[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], &[0, 1, 2], &[]);
    segment.body(style, &[face], &[]);
    let scene = read(&segment);
    assert_eq!(scene.meshes[0].normals, [[0.0, 0.0, 1.0]; 3]);
    assert_eq!(scene.nodes[0].color, Some([255, 0, 0, 255]));
}

#[test]
fn says_that_faces_are_missing() {
    let mut segment = Segment::new("PmGraphicsSegment", 25);
    let triangle = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
    let good = segment.face(0, &triangle, &[0, 1, 2], &[]);
    let wrong = segment.face(0, &triangle, &[0, 1, 3], &[]);
    segment.body(0, &[good, wrong], &[]);
    assert_eq!(read(&segment).notes, ["1 face has no display mesh and is not shown."]);
}

fn tetrahedron(segment: &mut Segment) {
    let points = [[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
    let normals = [[0.0, 0.0, -1.0], [0.0, -1.0, 0.0], [-1.0, 0.0, 0.0], [0.6, 0.6, 0.6]];
    let style = segment.style(BODY_COLOR, BLUE, None);
    segment.imported(style, &points, &[0, 2, 1, 0, 1, 3, 0, 3, 2, 1, 2, 3], &normals, &[0, 0, 0, 1, 1, 1, 2, 2, 2, 3, 3, 3]);
}

#[test]
fn reads_imported_meshes_but_no_notes() {
    for version in [13, 27] {
        let mut segment = Segment::new("PmGraphicsSegment", version);
        tetrahedron(&mut segment);
        // The letters of a note are flat.
        segment.imported(0, &[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]], &[0, 1, 2], &[[0.0, 0.0, 1.0]], &[0, 0, 0]);
        let scene = read(&segment);
        assert_eq!((scene.nodes.len(), scene.meshes.len()), (1, 1));
        assert_eq!(scene.meshes[0].triangles.len(), 4);
        assert!((area(&scene.meshes[0]) - (150.0 + 50.0 * 3f64.sqrt())).abs() < 1e-3);
        assert_eq!(scene.nodes[0].color, Some([0, 0, 255, 255]));
    }
}

#[test]
fn hides_a_mesh_inside_the_solid_made_of_it() {
    let mut segment = Segment::new("PmGraphicsSegment", 25);
    add_cuboid(&mut segment, [1.0; 3], true);
    tetrahedron(&mut segment);
    let scene = read(&segment);
    let shown: Vec<_> = scene.nodes.iter().map(|node| (node.name.as_str(), node.visible)).collect();
    assert_eq!(shown, [("Part", true), ("Solid 1", true), ("Mesh 1", false)]);
}

#[test]
fn says_why_nothing_is_shown() {
    let error = |segments: &[Streams]| uniview_inventor::read(&file(segments, Vec::new())).unwrap_err().to_string();
    let empty = Segment::new("PmGraphicsSegment", 25).streams(["Ma", "Ba"], false);
    assert!(error(&[empty.clone()]).contains("no bodies"));

    let mut model = Segment::new("PmBRepSegment", 25);
    model.add(MODEL, vec![0; 400]);
    let model_streams = |model: &Segment| model.streams(["Mb", "Bb"], false);
    assert!(error(&[empty.clone(), model_streams(&model)]).contains("no bodies"));
    model.add(MODEL, vec![0; 4000]);
    assert!(error(&[empty.clone(), model_streams(&model)]).starts_with("NEEDS_EXACT:This Inventor part"));

    let drawing = Segment::new("DlSheetSegment", 25).streams(["Ma", "Ba"], false);
    assert!(error(&[drawing]).contains("drawing"));
    let mut damaged = empty;
    damaged[1].1.truncate(10);
    assert!(error(&[damaged]).contains("damaged"));
    assert!(error(&[]).contains("not an Autodesk Inventor"));
    assert!(uniview_inventor::read(b"ISO-10303-21;").is_err());
}
