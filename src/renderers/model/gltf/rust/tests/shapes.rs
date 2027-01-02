//! What the files hold: parts, numbers in all forms, colours.

mod support;

use serde_json::json;
use support::*;

#[test]
fn reads_both_containers() {
    let file = File::square();
    let scene = file.read();
    assert_eq!(corners(&scene), square_at(0, 0, 0));
    assert!(scene.y_up && scene.notes.is_empty());
    assert_eq!(scene.version, "glTF 2.0");
    assert_eq!(scene.nodes[0].name, "Part 1");
    assert_eq!(corners(&uniview_gltf::read(&file.gltf()).unwrap()), square_at(0, 0, 0));
    let mut marked = b"\xef\xbb\xbf".to_vec();
    marked.extend(file.gltf());
    assert_eq!(uniview_gltf::read(&marked).unwrap().nodes.len(), 1);
}

#[test]
fn places_parts_in_a_tree() {
    let mut file = File::square();
    file.json["meshes"][0]["name"] = json!("tile");
    file.json["scenes"] = json!([{ "nodes": [1] }, { "nodes": [0] }]);
    file.json["scene"] = json!(1);
    let half = std::f64::consts::FRAC_1_SQRT_2;
    file.json["nodes"] = json!([
        { "name": "top", "children": [2, 3, 4], "translation": [1, 0, 0] },
        { "name": "other scene", "mesh": 0 },
        { "mesh": 0, "matrix": [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 5, 1] },
        // A quarter turn about Z and twice the size.
        { "name": "turned", "mesh": 0, "rotation": [0, 0, half, half], "scale": [2, 2, 2] },
        { "name": "bone", "children": [5] },
        { "name": "end of the bone" },
    ]);
    let scene = file.read();
    let names: Vec<_> = scene.nodes.iter().map(|n| (n.name.as_str(), n.parent)).collect();
    assert_eq!(names, [("top", None), ("tile", Some(0)), ("turned", Some(0))]);
    assert_eq!(scene.meshes.len(), 1, "a mesh is stored once");
    let corners = corners(&scene);
    assert_eq!(corners[..2], square_at(1000, 0, 5000));
    assert_eq!(corners[2], [[1000, 0, 0], [1000, 2000, 0], [-1000, 2000, 0]]);
    assert!(scene.notes[0].contains("several scenes"));
}

#[test]
fn shows_all_parts_without_a_scene() {
    let mut file = File::square();
    file.json["nodes"] = json!([{ "mesh": 0 }, { "children": [0] }]);
    file.json.as_object_mut().unwrap().remove("scenes");
    let scene = file.read();
    assert_eq!(scene.nodes.len(), 2);
    assert_eq!(scene.nodes[1].parent, Some(0));
}

#[test]
fn hides_what_the_file_hides() {
    let mut file = File::square();
    file.json["nodes"][0]["extensions"] = json!({ "KHR_node_visibility": { "visible": false } });
    assert!(!file.read().nodes[0].visible);
}

#[test]
fn copies_an_instanced_part() {
    let mut file = File::square();
    let moved = file.numbers(&floats(&[0.0, 0.0, 0.0, 3.0, 0.0, 0.0]), FLOAT, "VEC3", 2);
    let turned = file.numbers(&[0, 0, 0, 127, 0, 0, 0, 127], BYTE, "VEC4", 2);
    file.json["accessors"][turned]["normalized"] = json!(true);
    file.json["nodes"][0]["name"] = json!("bolt");
    file.json["nodes"][0]["extensions"] =
        json!({ "EXT_mesh_gpu_instancing": { "attributes": { "TRANSLATION": moved, "ROTATION": turned } } });
    let scene = file.read();
    let names: Vec<_> = scene.nodes.iter().map(|n| n.name.as_str()).collect();
    assert_eq!(names, ["bolt", "bolt 1", "bolt 2"]);
    assert_eq!(corners(&scene)[2..], square_at(3000, 0, 0));
    assert_eq!(scene.meshes.len(), 1);
}

#[test]
fn reads_every_kind_of_number() {
    // The same square in quantized numbers, scaled back by its node.
    let square = [0i8, 0, 0, 1, 0, 0, 1, 1, 0, 0, 1, 0];
    let cases: [(u32, bool, f64, Vec<u8>); 8] = [
        (BYTE, false, 0.01, square.iter().flat_map(|v| (v * 100).to_le_bytes()).collect()),
        (BYTE, true, 1.0, square.iter().flat_map(|v| (v * 127).to_le_bytes()).collect()),
        (UBYTE, false, 0.005, square.iter().map(|v| *v as u8 * 200).collect()),
        (UBYTE, true, 1.0, square.iter().map(|v| *v as u8 * 255).collect()),
        (SHORT, false, 0.001, square.iter().flat_map(|v| (i16::from(*v) * 1000).to_le_bytes()).collect()),
        (SHORT, true, 1.0, square.iter().flat_map(|v| (i16::from(*v) * 32767).to_le_bytes()).collect()),
        (USHORT, true, 1.0, square.iter().flat_map(|v| (*v as u16 * 65535).to_le_bytes()).collect()),
        (UINT, false, 0.1, square.iter().flat_map(|v| (*v as u32 * 10).to_le_bytes()).collect()),
    ];
    for (component, normalized, scale, bytes) in cases {
        let mut file = File::new();
        file.json["extensionsRequired"] = json!(["KHR_mesh_quantization"]);
        let position = file.numbers(&bytes, component, "VEC3", 4);
        file.json["accessors"][position]["normalized"] = json!(normalized);
        let indices = file.numbers(&[0, 1, 2, 0, 2, 3], UBYTE, "SCALAR", 6);
        file.json["nodes"][0]["scale"] = json!([scale, scale, scale]);
        file.primitive(json!({ "attributes": { "POSITION": position }, "indices": indices }));
        assert_eq!(corners(&file.read()), square_at(0, 0, 0), "{component} {normalized}");
    }
}

#[test]
fn reads_interleaved_and_shared_vertices() {
    // Position and normal side by side, two squares in one list.
    let mut vertices = Vec::new();
    for z in [0.0, 2.0] {
        for p in SQUARE.chunks(3) {
            vertices.extend([p[0], p[1], z, 0.0, 0.0, 1.0]);
        }
    }
    let mut file = File::new();
    let view = file.view(&floats(&vertices));
    file.json["bufferViews"][view]["byteStride"] = json!(24);
    let [position, normal] = [0, 12].map(|offset| {
        let accessor = json!({ "bufferView": view, "byteOffset": offset, "componentType": FLOAT, "type": "VEC3", "count": 8 });
        file.push("accessors", accessor)
    });
    let wide: Vec<_> = [4u32, 5, 6, 4, 6, 7].iter().flat_map(|i| i.to_le_bytes()).collect();
    let indices = file.numbers(&wide, UINT, "SCALAR", 6);
    file.primitive(json!({ "attributes": { "POSITION": position, "NORMAL": normal }, "indices": indices }));
    let scene = file.read();
    assert_eq!(corners(&scene), square_at(0, 0, 2000));
    assert_eq!(scene.meshes[0].positions.len(), 4, "only the vertices in use are read");
    assert_eq!(scene.meshes[0].normals, [[0.0, 0.0, 1.0]; 4]);
}

#[test]
fn reads_sparse_numbers() {
    let mut file = File::square();
    let places = file.view(&[2, 3]);
    let values = file.view(&floats(&[1.0, 3.0, 0.0, 0.0, 3.0, 0.0]));
    file.json["accessors"][0]["sparse"] = json!({
        "count": 2,
        "indices": { "bufferView": places, "componentType": UBYTE },
        "values": { "bufferView": values },
    });
    assert_eq!(corners(&file.read())[0], [[0, 0, 0], [1000, 0, 0], [1000, 3000, 0]]);
    // Without a base the others are zero.
    file.json["accessors"][0].as_object_mut().unwrap().remove("bufferView");
    assert_eq!(corners(&file.read())[0], [[0, 0, 0], [0, 0, 0], [1000, 3000, 0]]);
}

fn square_with(mode: u32, indices: &[u8]) -> File {
    let mut file = File::square();
    let indices = file.numbers(indices, UBYTE, "SCALAR", indices.len());
    file.json["meshes"][0]["primitives"][0]["mode"] = json!(mode);
    file.json["meshes"][0]["primitives"][0]["indices"] = json!(indices);
    file
}

#[test]
fn reads_strips_and_fans() {
    assert_eq!(corners(&square_with(6, &[0, 1, 2, 3]).read()), square_at(0, 0, 0));
    let strip = corners(&square_with(5, &[0, 1, 3, 2]).read());
    assert_eq!(strip, [[[0, 0, 0], [1000, 0, 0], [0, 1000, 0]], [[1000, 0, 0], [1000, 1000, 0], [0, 1000, 0]]]);
}

#[test]
fn reads_lines_as_edges() {
    let cases: [(u32, &[u8], &[usize]); 4] =
        [(1, &[0, 1, 1, 2], &[3]), (1, &[0, 1, 2, 3], &[2, 2]), (2, &[0, 1, 2], &[4]), (3, &[0, 1, 2], &[3])];
    for (mode, indices, points) in cases {
        let scene = square_with(mode, indices).read();
        assert!(scene.meshes[0].triangles.is_empty());
        let edges = scene.meshes[0].edges.as_ref().unwrap();
        assert_eq!(edges.iter().map(Vec::len).collect::<Vec<_>>(), points);
        assert_eq!(edges[0][1], [1000.0, 0.0, 0.0]);
    }
    // Next to faces, lines do not take the place of the faces' own edges.
    let mut file = File::square();
    file.primitive(json!({ "attributes": { "POSITION": 0 }, "mode": 3 }));
    let scene = file.read();
    assert_eq!(scene.nodes[0].meshes, [0, 1]);
    assert!(scene.meshes[0].edges.is_none() && scene.meshes[1].edges.is_some());
}

#[test]
fn reads_triangles_without_indices() {
    let mut file = File::new();
    let position = file.numbers(&floats(&SQUARE[..9]), FLOAT, "VEC3", 3);
    file.primitive(json!({ "attributes": { "POSITION": position } }));
    assert_eq!(corners(&file.read()), square_at(0, 0, 0)[..1]);
}

#[test]
fn points_are_small_solids() {
    let mut file = File::new();
    let position = file.numbers(&floats(&SQUARE), FLOAT, "VEC3", 4);
    let color = file.numbers(&floats(&[1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0]), FLOAT, "VEC3", 4);
    let indices = file.numbers(&shorts(&[1, 2]), USHORT, "SCALAR", 2);
    file.primitive(json!({ "attributes": { "POSITION": position, "COLOR_0": color }, "indices": indices, "mode": 0 }));
    let scene = file.read();
    let mesh = &scene.meshes[0];
    assert_eq!((mesh.triangles.len(), mesh.colors[0], mesh.colors[6]), (16, [0, 255, 0, 255], [0, 0, 255, 255]));
    assert!(mesh.positions.iter().all(|p| p[0] > 900.0 && p[0] < 1100.0), "the point that is not used is not drawn");
    assert!(mesh.edges.as_ref().is_some_and(Vec::is_empty) && scene.notes.is_empty());
}

#[test]
fn turns_materials_into_flat_colours() {
    let color = |material: serde_json::Value| {
        let mut file = File::square();
        file.push("materials", material);
        file.json["meshes"][0]["primitives"][0]["material"] = json!(0);
        let scene = file.read();
        (scene.meshes[0].colors.first().copied().unwrap_or_default(), scene.notes)
    };
    let base = |factor: [f32; 4]| json!({ "pbrMetallicRoughness": { "baseColorFactor": factor } });
    assert_eq!(color(json!({})).0, [255; 4]);
    assert_eq!(color(base([1.0, 0.5, 0.0, 0.5])).0, [255, 188, 0, 255]);
    let mut glass = base([1.0, 0.5, 0.0, 0.5]);
    glass["alphaMode"] = json!("BLEND");
    assert_eq!(color(glass).0, [255, 188, 0, 128]);
    let transmission = json!({ "extensions": { "KHR_materials_transmission": { "transmissionFactor": 1 } } });
    assert_eq!(color(transmission).0, [255, 255, 255, 77]);
    let (plain, notes) = color(json!({ "pbrMetallicRoughness": { "baseColorTexture": { "index": 0 } } }));
    assert_eq!((plain, notes.len()), ([0; 4], 1));
    assert!(notes[0].starts_with("Textures are not shown"));
    let old = |value| json!({ "extensions": { "KHR_materials_pbrSpecularGlossiness": value } });
    assert_eq!(color(old(json!({ "diffuseFactor": [0.5, 0, 0, 1] }))).0, [188, 0, 0, 255]);
    assert_eq!(color(old(json!({ "diffuseFactor": [0, 0, 0, 1], "specularFactor": [1, 0.5, 0] }))).0, [255, 188, 0, 255]);
}

#[test]
fn multiplies_colours_of_vertices() {
    let mut file = File::square();
    let colors = [255, 0, 0, 255, 255, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255];
    let colors = file.numbers(&colors, UBYTE, "VEC4", 4);
    file.json["accessors"][colors]["normalized"] = json!(true);
    file.push("materials", json!({ "pbrMetallicRoughness": { "baseColorFactor": [0.5, 1, 1, 1] } }));
    file.json["meshes"][0]["primitives"][0]["material"] = json!(0);
    file.json["meshes"][0]["primitives"][0]["attributes"]["COLOR_0"] = json!(colors);
    // A second primitive without colours of its own goes into the same mesh.
    file.primitive(json!({ "attributes": { "POSITION": 0 }, "indices": 1 }));
    let scene = file.read();
    assert_eq!(scene.meshes.len(), 1);
    let colors = &scene.meshes[0].colors;
    assert_eq!(colors[..4], [[188, 0, 0, 255], [188, 255, 0, 255], [0, 0, 255, 255], [188, 255, 255, 255]]);
    assert_eq!(colors[4..], [[0; 4]; 4]);
    assert_eq!(corners(&scene).len(), 4);
}

#[test]
fn applies_default_morph_weights() {
    let mut file = File::square();
    let up = file.numbers(&floats(&[0.0, 0.0, 2.0].repeat(4)), FLOAT, "VEC3", 4);
    file.json["meshes"][0]["primitives"][0]["targets"] = json!([{ "POSITION": up }]);
    assert_eq!(corners(&file.read()), square_at(0, 0, 0));
    file.json["meshes"][0]["weights"] = json!([0.5]);
    file.json["nodes"] = json!([{ "mesh": 0 }, { "mesh": 0, "weights": [1.0] }]);
    file.json["scenes"][0]["nodes"] = json!([0, 1]);
    let corners = corners(&file.read());
    assert_eq!(corners[..2], square_at(0, 0, 1000));
    assert_eq!(corners[2..], square_at(0, 0, 2000));
}

#[test]
fn shows_a_skinned_mesh_at_rest() {
    let mut file = File::square();
    let normals = file.numbers(&floats(&[0.0, 0.0, 1.0].repeat(4)), FLOAT, "VEC3", 4);
    let joints = file.numbers(&[0, 1, 0, 0].repeat(4), UBYTE, "VEC4", 4);
    let weights = file.numbers(&floats(&[0.5, 0.5, 0.0, 0.0].repeat(4)), FLOAT, "VEC4", 4);
    let primitive = &mut file.json["meshes"][0]["primitives"][0];
    primitive["attributes"] = json!({ "POSITION": 0, "NORMAL": normals, "JOINTS_0": joints, "WEIGHTS_0": weights });
    let mut binds = [0.0; 32];
    for i in [0, 5, 10, 15, 16, 21, 26, 31] {
        binds[i] = 1.0;
    }
    let binds = file.numbers(&floats(&binds), FLOAT, "MAT4", 2);
    file.push("skins", json!({ "joints": [2, 3], "inverseBindMatrices": binds }));
    // The node that shows a skinned mesh has no say in where it is.
    file.json["nodes"] = json!([
        { "children": [1, 2] },
        { "mesh": 0, "skin": 0, "translation": [9, 9, 9], "scale": [3, 3, 3] },
        { "name": "bone", "translation": [2, 0, 0], "children": [3] },
        { "name": "second bone", "translation": [2, 0, 0] },
    ]);
    file.push("animations", json!({ "channels": [], "samplers": [] }));
    let scene = file.read();
    assert_eq!(corners(&scene), square_at(3000, 0, 0));
    assert!((scene.meshes[0].normals[0][2] - 1.0).abs() < 1e-6);
    assert_eq!(scene.nodes.len(), 2);
    assert!(scene.notes[0].contains("at rest"));
}

#[test]
fn leaves_edges_out_of_huge_models() {
    const TRIANGLES: usize = 1_000_001;
    let mut file = File::square();
    assert!(file.read().meshes[0].edges.is_none());
    let indices = file.numbers(&[0, 1, 2].repeat(TRIANGLES), UBYTE, "SCALAR", TRIANGLES * 3);
    file.json["meshes"][0]["primitives"][0]["indices"] = json!(indices);
    let scene = file.read();
    assert!(scene.meshes[0].edges.as_ref().unwrap().is_empty());
    assert!(scene.notes[0].starts_with("Edges are not drawn"));
}
