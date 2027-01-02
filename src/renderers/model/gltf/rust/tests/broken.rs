//! Files that break the rules end in a sentence, not in a panic.

mod support;

use serde_json::{json, Value};
use support::*;

fn error_of(change: impl Fn(&mut Value)) -> String {
    let mut file = File::square();
    change(&mut file.json);
    file.error()
}

#[test]
fn names_the_files_that_are_missing() {
    let mut file = File::square();
    file.json["buffers"] = json!([{ "uri": "parts/big%20part.bin" }, { "uri": "data:;base64,AAAA" }, { "uri": "./b.bin" }]);
    let scene = file.read();
    let missing: Vec<_> = scene.nodes.iter().map(|node| (&*node.name, node.missing.as_deref().unwrap())).collect();
    assert_eq!(missing, [("big part.bin", "parts/big part.bin"), ("b.bin", "b.bin")]);
    assert!(scene.meshes.is_empty() && scene.notes[0].contains("other files"));
}

#[test]
fn takes_named_files_from_behind_its_own_chunks() {
    let mut file = File::square();
    let data = std::mem::take(&mut file.data);
    file.json["buffers"] = json!([{ "uri": "a.bin" }, { "uri": "data:;base64,AAAA" }, { "uri": "b.bin" }]);
    let (first, second) = data.split_at(48);
    file.json["bufferViews"][1]["buffer"] = json!(2);
    file.json["bufferViews"][1]["byteOffset"] = json!(0);
    let mut glb = file.glb();
    for bytes in [first, second] {
        glb.extend((bytes.len() as u32).to_le_bytes());
        glb.extend(b"FILE");
        glb.extend(bytes);
    }
    let scene = uniview_gltf::read(&glb).unwrap();
    assert_eq!(corners(&scene), corners(&File::square().read()));
    // One of them is not enough.
    glb.truncate(glb.len() - second.len() - 8);
    assert_eq!(uniview_gltf::read(&glb).unwrap().nodes.len(), 2);
}

#[test]
fn says_which_extension_is_missing() {
    let error = error_of(|json| json["extensionsRequired"] = json!(["KHR_texture_basisu", "ACME_shapes"]));
    assert_eq!(error, "This glTF file needs the extension ACME_shapes, and UniView cannot read it.");
    // What only changes the looks is no reason to refuse a file.
    let mut file = File::square();
    file.json["extensionsRequired"] = json!(["KHR_texture_basisu", "KHR_materials_unlit", "KHR_lights_punctual"]);
    assert_eq!(corners(&file.read()).len(), 2);
}

#[test]
fn refuses_other_versions() {
    let old = r#"{"asset":{"version":"1.0"},"scenes":{"main":{"nodes":["a"]}},"nodes":{"a":{}}}"#;
    let error = uniview_gltf::read(old.as_bytes()).unwrap_err().to_string();
    assert_eq!(error, "This is a glTF 1.0 file. Only glTF 2.0 can be shown.");
    let mut glb = File::square().glb();
    glb[4] = 1;
    assert_eq!(uniview_gltf::read(&glb).unwrap_err().to_string(), "This is a glTF 1 file. Only glTF 2.0 can be shown.");
    assert!(error_of(|json| json["asset"] = Value::Null).contains("not a glTF file"));
    assert!(error_of(|json| json["asset"] = json!({ "version": "2.0", "minVersion": "3.0" })).contains("glTF 3.0"));
}

#[test]
fn refuses_parts_that_hold_each_other() {
    let circle = json!([{ "children": [1] }, { "children": [2], "mesh": 0 }, { "children": [1] }]);
    assert!(error_of(|json| json["nodes"] = circle.clone()).contains("in its tree twice"));
    assert!(error_of(|json| json["nodes"] = json!([{ "children": [0], "mesh": 0 }])).contains("in its tree twice"));
}

#[test]
fn survives_a_very_deep_tree() {
    const DEPTH: usize = 100_000;
    let mut file = File::square();
    let mut nodes: Vec<_> = (1..DEPTH).map(|i| json!({ "children": [i] })).collect();
    nodes.push(json!({ "mesh": 0 }));
    file.json["nodes"] = json!(nodes);
    assert_eq!(file.read().nodes.len(), DEPTH);
}

#[test]
fn refuses_data_that_is_not_there() {
    let outside = "This glTF file is damaged: its geometry lies outside the data it holds.";
    for (pointer, value) in [
        ("/accessors/0/count", 2),
        ("/accessors/1/count", 7),
        ("/accessors/1/count", 80_000_000),
        ("/accessors/0/byteOffset", 4_000_000_000u32),
        ("/bufferViews/0/byteLength", 4_000_000_000),
        ("/bufferViews/0/byteOffset", 4_000_000_000),
        ("/bufferViews/0/byteStride", 4),
    ] {
        let mut file = File::square();
        let (object, key) = pointer.rsplit_once('/').unwrap();
        file.json.pointer_mut(object).unwrap()[key] = json!(value);
        // Fewer points than the faces use only cost the faces.
        let expected = if value == 2 { "This glTF file holds no 3D shape that can be shown." } else { outside };
        assert_eq!(file.error(), expected, "{pointer} {value}");
    }
    for (pointer, what) in [
        ("/nodes/0/mesh", "mesh"),
        ("/scenes/0/nodes/0", "part"),
        ("/meshes/0/primitives/0/indices", "list of numbers"),
        ("/accessors/0/bufferView", "block of data"),
        ("/bufferViews/0/buffer", "buffer"),
    ] {
        let mut file = File::square();
        *file.json.pointer_mut(pointer).unwrap() = json!(99);
        assert_eq!(file.error(), format!("This glTF file is damaged: it refers to a missing {what}."));
    }
}

#[test]
fn refuses_huge_counts_without_data() {
    // An accessor without data stands for zeros, and nothing limits its count.
    for list in [0, 1] {
        let error = error_of(|json| {
            json["accessors"][list].as_object_mut().unwrap().remove("bufferView");
            json["accessors"][list]["count"] = json!(4_000_000_000u32);
            if list == 0 {
                json["meshes"][0]["primitives"][0].as_object_mut().unwrap().remove("indices");
            }
        });
        assert_eq!(error, "This glTF model is too large to show in a browser.");
    }
}

#[test]
fn leaves_out_faces_without_points() {
    let mut file = File::square();
    let indices = file.numbers(&[0, 1, 2, 0, 2, 200], UBYTE, "SCALAR", 6);
    file.json["meshes"][0]["primitives"][0]["indices"] = json!(indices);
    let scene = file.read();
    assert_eq!(corners(&scene).len(), 1);
    assert!(scene.notes[0].contains("missing points"));
}

#[test]
fn says_when_there_is_nothing_to_show() {
    assert!(error_of(|json| json["nodes"] = json!([{}])).contains("no 3D shape"));
    assert!(error_of(|json| json["meshes"][0]["primitives"] = json!([])).contains("no 3D shape"));
}

#[test]
fn reads_or_refuses_any_part_of_a_file() {
    let file = File::square();
    for bytes in [file.glb(), file.gltf()] {
        for end in 0..bytes.len() {
            assert!(uniview_gltf::read(&bytes[..end]).is_err(), "{end} of {} bytes", bytes.len());
        }
        // Any byte may be wrong.
        for i in 0..bytes.len() {
            for value in [0, b'9', b'-', 0xff, bytes[i] ^ 1] {
                let mut bytes = bytes.clone();
                bytes[i] = value;
                let _ = uniview_gltf::read(&bytes);
            }
        }
    }
}
