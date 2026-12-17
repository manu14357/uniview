//! Writes the glTF files the tests read.

#![allow(dead_code)] // each test file uses its own share of this

use serde_json::{json, Value};
use uniview_model::{Placement, Scene, IDENTITY};

pub const BYTE: u32 = 5120;
pub const UBYTE: u32 = 5121;
pub const SHORT: u32 = 5122;
pub const USHORT: u32 = 5123;
pub const UINT: u32 = 5125;
pub const FLOAT: u32 = 5126;

pub struct File {
    pub json: Value,
    pub data: Vec<u8>,
}

pub fn floats(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

pub fn shorts(values: &[u16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

/// A square of one metre in the XY plane.
pub const SQUARE: [f32; 12] = [0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0];

impl File {
    pub fn new() -> Self {
        let json = json!({
            "asset": { "version": "2.0" },
            "scenes": [{ "nodes": [0] }],
            "nodes": [{ "mesh": 0 }],
            "meshes": [{ "primitives": [] }],
        });
        Self { json, data: Vec::new() }
    }

    /// One square as two triangles.
    pub fn square() -> Self {
        let mut file = Self::new();
        let position = file.numbers(&floats(&SQUARE), FLOAT, "VEC3", 4);
        let indices = file.numbers(&shorts(&[0, 1, 2, 0, 2, 3]), USHORT, "SCALAR", 6);
        file.primitive(json!({ "attributes": { "POSITION": position }, "indices": indices }));
        file
    }

    pub fn push(&mut self, list: &str, value: Value) -> usize {
        if self.json[list].is_null() {
            self.json[list] = json!([]);
        }
        let list = self.json[list].as_array_mut().unwrap();
        list.push(value);
        list.len() - 1
    }

    pub fn primitive(&mut self, value: Value) {
        self.json["meshes"][0]["primitives"].as_array_mut().unwrap().push(value);
    }

    pub fn view(&mut self, bytes: &[u8]) -> usize {
        self.data.resize(self.data.len().next_multiple_of(4), 0);
        let view = json!({ "buffer": 0, "byteOffset": self.data.len(), "byteLength": bytes.len() });
        self.data.extend_from_slice(bytes);
        self.push("bufferViews", view)
    }

    pub fn numbers(&mut self, bytes: &[u8], component: u32, shape: &str, count: usize) -> usize {
        let view = self.view(bytes);
        self.push("accessors", json!({ "bufferView": view, "componentType": component, "type": shape, "count": count }))
    }

    pub fn glb(&self) -> Vec<u8> {
        let mut json = self.json.clone();
        if json["buffers"].is_null() {
            json["buffers"] = json!([{ "byteLength": self.data.len() }]);
        }
        glb(json.to_string().as_bytes(), &self.data)
    }

    pub fn gltf(&self) -> Vec<u8> {
        let mut json = self.json.clone();
        let uri = format!("data:application/octet-stream;base64,{}", base64(&self.data));
        json["buffers"] = json!([{ "byteLength": self.data.len(), "uri": uri }]);
        json.to_string().into_bytes()
    }

    pub fn read(&self) -> Scene {
        uniview_gltf::read(&self.glb()).unwrap()
    }

    pub fn error(&self) -> String {
        uniview_gltf::read(&self.glb()).unwrap_err().to_string()
    }
}

fn glb(json: &[u8], data: &[u8]) -> Vec<u8> {
    let mut out = b"glTF\x02\0\0\0\0\0\0\0".to_vec();
    for (kind, bytes, padding) in [(b"JSON", json, b' '), (b"BIN\0", data, 0)] {
        let length = bytes.len().next_multiple_of(4);
        out.extend((length as u32).to_le_bytes());
        out.extend(kind);
        out.extend(bytes);
        out.resize(out.len() + length - bytes.len(), padding);
    }
    let length = out.len() as u32;
    out[8..12].copy_from_slice(&length.to_le_bytes());
    out
}

fn base64(bytes: &[u8]) -> String {
    let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for group in bytes.chunks(3) {
        let word = group.iter().fold(0, |w, b| w << 8 | u32::from(*b)) << (8 * (3 - group.len()));
        for i in 0..4 {
            out.push(if i <= group.len() { letters[(word >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}

/// The corners of every triangle shown, in millimetres, rounded.
pub fn corners(scene: &Scene) -> Vec<[[i64; 3]; 3]> {
    let mut worlds: Vec<Placement> = Vec::new();
    let mut out = Vec::new();
    for node in &scene.nodes {
        let outer = node.parent.map_or(IDENTITY, |p| worlds[p as usize]);
        let inner = node.placement;
        let world = outer.map(|row| {
            let mut result = [0, 1, 2, 3].map(|k| (0..3).map(|j| row[j] * inner[j][k]).sum::<f64>());
            result[3] += row[3];
            result
        });
        worlds.push(world);
        for mesh in node.meshes.iter().map(|m| &scene.meshes[*m as usize]) {
            out.extend(mesh.triangles.iter().map(|t| {
                t.map(|i| {
                    let p = mesh.positions[i as usize];
                    world.map(|row| (row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3]).round() as i64)
                })
            }));
        }
    }
    out
}

/// The triangles of a square whose lower left corner is at `x`, `y`, `z`.
pub fn square_at(x: i64, y: i64, z: i64) -> [[[i64; 3]; 3]; 2] {
    let [a, b, c, d] = [[0, 0], [1000, 0], [1000, 1000], [0, 1000]].map(|[dx, dy]| [x + dx, y + dy, z]);
    [[a, b, c], [a, c, d]]
}
