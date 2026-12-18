//! Solids whose file stores no triangles are meshed by the shared reader.
//! It gets a file of its own with nothing but these solids in it, as the rest
//! would only cost time.

use std::collections::HashMap;

use cadmpeg_codec_rhino::RhinoCodec;
use cadmpeg_ir::CadIr;
use uniview_model::DEFAULT_COLOR;
use uniview_rhino::archive::MAGIC;
use uniview_rhino::document::{Document, OBJECT, OBJECTS, OBJECT_KIND, PROPERTIES, SETTINGS, UNITS, WRITER};
use uniview_rhino::Solids;

use crate::prepare;

const COMMENT: u32 = 1;
/// The kind of an object with faces.
const SOLID: i64 = 16;
const OBJECT_END: u32 = 0x8200_007f;
const END_OF_TABLE: u32 = 0xffff_ffff;
const END_OF_FILE: u32 = 0x0000_7fff;

pub fn mesh(document: &Document, records: &[usize]) -> Solids {
    if records.is_empty() {
        return Solids::default();
    }
    let file = file_of(document, records);
    let Ok(mut scene) = uniview_model::read_with(&RhinoCodec, &file, "Rhino", number_bodies) else {
        return Solids::default();
    };
    let mut meshes = HashMap::new();
    for node in &scene.nodes {
        let record = node.name.parse().ok().and_then(|n: usize| records.get(n));
        if let (Some(record), [mesh]) = (record, &node.meshes[..]) {
            let mut mesh = std::mem::take(&mut scene.meshes[*mesh as usize]);
            if mesh.colors.iter().all(|c| *c == DEFAULT_COLOR) {
                mesh.colors.clear();
            }
            meshes.insert(*record, mesh);
        }
    }
    Solids { meshes, notes: scene.notes }
}

/// Names every body after the place of its solid in the file. An object
/// without a UUID gets an id that ends in `record-000012-offset-345`.
fn number_bodies(ir: &mut CadIr) {
    prepare(ir);
    ir.model.product_definitions.clear();
    ir.model.occurrences.clear();
    for body in &mut ir.geometry.bodies {
        let number = body.id.as_str().split_once("record-").and_then(|(_, rest)| rest.split('-').next()?.parse::<usize>().ok());
        body.name = number.map(|n| n.to_string());
    }
}

fn file_of(document: &Document, records: &[usize]) -> Vec<u8> {
    let wide = document.archive >= 50;
    let mut units = Vec::new();
    units.extend([102i32, 2].iter().flat_map(|v| v.to_le_bytes())); // version, millimetres
    units.extend([document.tolerance, 0.01, 0.01].iter().flat_map(|v| v.to_le_bytes()));
    units.extend([0i32, 3].iter().flat_map(|v| v.to_le_bytes())); // how to write lengths
    units.extend(0.001f64.to_le_bytes());
    units.extend(0i32.to_le_bytes()); // name of the unit
    units.extend(checksum(&units).to_le_bytes());

    let size: usize = records.iter().map(|r| document.records[*r].chunk.len() + 64).sum();
    let mut objects = Vec::with_capacity(size);
    for record in records {
        let record = &document.records[*record];
        // Chunks inside do not count for the checksum, which is then 0.
        let length = record.chunk.len() + 2 * head(wide) + 4;
        open(&mut objects, OBJECT, length as i64, wide);
        open(&mut objects, OBJECT_KIND, SOLID, wide);
        objects.extend_from_slice(record.chunk);
        open(&mut objects, OBJECT_END, 0, wide);
        objects.extend([0; 4]);
    }

    let mut file = Vec::with_capacity(objects.len() + 512);
    file.extend_from_slice(MAGIC);
    file.extend(format!("{:>8}", document.archive).into_bytes());
    open(&mut file, COMMENT, 0, wide);
    let mut properties = Vec::new();
    open(&mut properties, WRITER, document.writer, wide);
    table(&mut file, PROPERTIES, &properties, wide);
    let mut settings = Vec::new();
    open(&mut settings, UNITS, units.len() as i64, wide);
    settings.extend(units);
    table(&mut file, SETTINGS, &settings, wide);
    table(&mut file, OBJECTS, &objects, wide);
    let length = (file.len() + head(wide) + if wide { 8 } else { 4 }) as u64;
    open(&mut file, END_OF_FILE, if wide { 8 } else { 4 }, wide);
    file.extend(&length.to_le_bytes()[..if wide { 8 } else { 4 }]);
    file
}

/// The CRC-32 of zlib.
fn checksum(data: &[u8]) -> u32 {
    !data.iter().fold(!0, |crc, byte| (0..8).fold(crc ^ u32::from(*byte), |crc, _| (crc >> 1) ^ (0xedb8_8320 & (crc & 1).wrapping_neg())))
}

fn head(wide: bool) -> usize {
    if wide { 12 } else { 8 }
}

fn open(to: &mut Vec<u8>, code: u32, value: i64, wide: bool) {
    to.extend(code.to_le_bytes());
    to.extend(&value.to_le_bytes()[..if wide { 8 } else { 4 }]);
}

fn table(to: &mut Vec<u8>, code: u32, records: &[u8], wide: bool) {
    open(to, code, (records.len() + head(wide)) as i64, wide);
    to.extend_from_slice(records);
    open(to, END_OF_TABLE, 0, wide);
}

#[cfg(test)]
mod tests {
    use super::*;
    use uniview_rhino::testing::{extrusion, file, joined, line, object, record, EXTRUSION};

    #[test]
    fn finds_each_solid_by_the_number_of_its_record() {
        let corners = [[0.0, 0.0], [4.0, 0.0], [4.0, 3.0], [0.0, 3.0], [0.0, 0.0]];
        let sides = joined(&corners.windows(2).map(|s| line(s[0], s[1])).collect::<Vec<_>>());
        let solid = record(0x4000_0000, object(EXTRUSION, &extrusion(&sides, 1, None)), 1, 0, &[]);
        let curve = record(0x4, line([0.0, 0.0], [1.0, 1.0]), 2, 0, &[]);
        let bytes = file(8, &[(OBJECTS, vec![curve, solid])]);
        let document = Document::read(&bytes).expect("a file");
        let solids = mesh(&document, &[1]);
        assert_eq!(solids.meshes.keys().collect::<Vec<_>>(), [&1]);
        // The shape comes back in the units of the file.
        let widest = solids.meshes[&1].positions.iter().map(|p| p[0]).fold(0.0, f64::max);
        assert!((widest - 4.0).abs() < 1e-9);
    }
}
