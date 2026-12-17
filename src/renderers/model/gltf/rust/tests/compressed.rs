//! Geometry compressed with meshopt and Draco.

mod support;

use draco_core::{
    DataType, EncoderBuffer, EncoderOptions, FaceIndex, GeometryAttributeType, Mesh, MeshEncoder, PointAttribute, PointIndex,
};
use serde_json::{json, Value};
use support::*;

/// Puts a stream in the place of a view, whose own buffer is not in the file.
fn pack(file: &mut File, view: usize, extension: &str, stream: &[u8], mut about: Value) {
    let stored = file.view(stream);
    for key in ["byteOffset", "byteLength"] {
        about[key] = file.json["bufferViews"][stored][key].clone();
    }
    about["buffer"] = json!(0);
    let length = about["count"].as_u64().unwrap() * about["byteStride"].as_u64().unwrap();
    file.json["bufferViews"][view] = json!({ "buffer": 1, "byteLength": length, "extensions": { extension: about } });
    file.json["buffers"] = json!([{ "byteLength": file.data.len() }, { "byteLength": 1000 }]);
    file.json["extensionsRequired"] = json!([extension]);
}

#[test]
fn reads_meshopt_version_0() {
    let mut file = File::square();
    // Per byte of an element: one header byte, then 16 differences in full.
    let mut stream = vec![0xa0];
    let vertices = floats(&SQUARE);
    for k in 0..12 {
        stream.push(3);
        let mut last = 0u8;
        for i in 0..16 {
            let value = vertices.get(i * 12 + k).copied().unwrap_or(last);
            let difference = value.wrapping_sub(last) as i8;
            stream.push(((difference << 1) ^ (difference >> 7)) as u8);
            last = value;
        }
    }
    stream.extend([0; 32]);
    let about = json!({ "mode": "ATTRIBUTES", "count": 4, "byteStride": 12 });
    pack(&mut file, 0, "EXT_meshopt_compression", &stream, about);
    // A triangle of three new corners, then one on its last side and a new corner.
    let mut stream = vec![0xe1, 0xf0, 0x00];
    stream.extend([0; 16]);
    let about = json!({ "mode": "TRIANGLES", "count": 6, "byteStride": 2 });
    pack(&mut file, 1, "EXT_meshopt_compression", &stream, about);
    assert_eq!(corners(&file.read()), square_at(0, 0, 0));
    // Not one byte may be missing.
    let view = &mut file.json["bufferViews"][1]["extensions"]["EXT_meshopt_compression"];
    view["byteLength"] = json!(view["byteLength"].as_u64().unwrap() - 1);
    assert_eq!(file.error(), "This glTF file is damaged: its compressed geometry cannot be decoded.");
}

#[test]
fn reads_meshopt_version_1() {
    // Twenty points (i / 2, i % 2, 0) and a fourth number, as the encoder of
    // the meshoptimizer project writes them at its highest level.
    let mut stream = vec![161, 104, 234, 170, 170, 1, 18, 0, 7, 15, 2, 15, 248, 244, 196, 242, 98, 226, 98, 224];
    stream.extend([16, 248, 28, 15, 0, 62, 1, 3, 1, 0]);
    stream.extend([127; 19]);
    stream.extend([0; 20]);
    stream.extend([82, 18, 0, 0]);
    let mut file = File::new();
    let position = file.numbers(&[0; 320], FLOAT, "VEC3", 20);
    file.primitive(json!({ "attributes": { "POSITION": position }, "mode": 5 }));
    let about = json!({ "mode": "ATTRIBUTES", "count": 20, "byteStride": 16 });
    pack(&mut file, 0, "KHR_meshopt_compression", &stream, about);
    file.json["bufferViews"][0]["byteStride"] = json!(16);
    let corners = corners(&file.read());
    assert_eq!(corners.len(), 18);
    assert_eq!(corners[16], [[8000, 0, 0], [8500, 1000, 0], [9000, 0, 0]]);
}

fn attribute(kind: GeometryAttributeType, number: DataType, components: u8, bytes: &[u8]) -> PointAttribute {
    let mut attribute = PointAttribute::new();
    attribute.init(kind, components, number, false, 4);
    attribute.buffer_mut().write(0, bytes);
    attribute
}

#[test]
fn reads_draco() {
    let mut mesh = Mesh::new();
    mesh.set_num_points(4);
    let position = mesh.add_attribute(attribute(GeometryAttributeType::Position, DataType::Float32, 3, &floats(&SQUARE)));
    let red = [255, 0, 0, 255].repeat(4);
    let color = mesh.add_attribute(attribute(GeometryAttributeType::Color, DataType::Uint8, 4, &red));
    mesh.set_num_faces(2);
    for (i, face) in [[0, 1, 2], [0, 2, 3]].into_iter().enumerate() {
        mesh.set_face(FaceIndex(i as u32), face.map(PointIndex));
    }
    let mut encoder = MeshEncoder::new();
    encoder.set_mesh(mesh);
    let mut stream = EncoderBuffer::new();
    encoder.encode(&EncoderOptions::new(), &mut stream).unwrap();

    let mut file = File::new();
    file.push("accessors", json!({ "componentType": FLOAT, "type": "VEC3", "count": 4 }));
    file.push("accessors", json!({ "componentType": UBYTE, "type": "VEC4", "count": 4, "normalized": true }));
    file.push("accessors", json!({ "componentType": USHORT, "type": "SCALAR", "count": 6 }));
    let view = file.view(stream.data());
    let draco = json!({ "bufferView": view, "attributes": { "POSITION": position, "COLOR_0": color } });
    file.primitive(json!({
        "attributes": { "POSITION": 0, "COLOR_0": 1 },
        "indices": 2,
        "extensions": { "KHR_draco_mesh_compression": draco },
    }));
    file.json["extensionsRequired"] = json!(["KHR_draco_mesh_compression"]);
    let scene = file.read();
    let mut found: Vec<_> = corners(&scene).into_iter().flatten().collect();
    found.sort_unstable();
    found.dedup();
    assert_eq!(found, [[0, 0, 0], [0, 1000, 0], [1000, 0, 0], [1000, 1000, 0]]);
    assert_eq!(scene.meshes[0].colors, [[255, 0, 0, 255]; 4]);

    for cut in 0..stream.data().len() {
        file.json["bufferViews"][view]["byteLength"] = json!(cut);
        let error = file.error();
        assert!(error.contains("Draco geometry cannot be decoded"), "{cut}: {error}");
    }
}
