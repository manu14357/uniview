//! Display files of the first releases of CATIA V5. Every element has the
//! name of its kind in front.

use uniview_model::Mesh;

use crate::bytes::{find_all, Reader};
use crate::display::{plain_points, Builder, Face, Table, STYLE};
use crate::tree::Tree;

const SHAPE: &[u8] = b"\x0e\0\0\0CATSurfacicRep";
/// From the name of a shape to what is in it.
const HEAD: usize = 45;
const FACE: u8 = 0x50;

/// `None` if the file is not one of these.
pub fn read(data: &[u8]) -> Option<Tree> {
    let mut tree = Tree::default();
    for at in find_all(data, SHAPE) {
        tree.add_body(read_shape(data, at + SHAPE.len() + HEAD), None);
    }
    (!tree.bodies.is_empty() || tree.damaged > 0).then_some(tree)
}

fn read_shape(data: &[u8], at: usize) -> Option<Mesh> {
    let mut reader = Reader::new(data, at);
    let (length, faces) = (reader.u32()? as usize, reader.u32()?);
    let _deviation = reader.take(8)?;
    let points = plain_points(&mut reader, length / 3)?;
    let 0 = reader.byte()? else { return None };
    let length = reader.u32()? as usize;
    let part = |bytes: &[u8]| f32::from(i16::from_le_bytes([bytes[0], bytes[1]])) / 32767.0;
    let normals = reader.list(length, 2)?.chunks_exact(6).map(|normal| [0, 2, 4].map(|k| part(&normal[k..]))).collect();
    if points.iter().flatten().any(|number| !number.is_finite()) {
        return None;
    }

    let table = Table { points, normals };
    let mut builder = Builder::new(&table);
    for _ in 0..faces {
        let FACE = reader.byte()? else { return None };
        let _number_box_and_sphere = reader.take(44)?;
        let (0, 0) = (reader.u32()?, reader.u32()?) else { return None };
        let triangles = reader.u32()? as usize;
        // No file with flat faces, strips or fans is known.
        let (0, 0, 0) = (reader.u32()?, reader.u32()?, reader.byte()?) else { return None };
        // Places in the list of numbers, which has three for a point.
        let places = reader.list(triangles, 6)?.chunks_exact(2);
        let points = places.flat_map(|place| (u16::from_be_bytes([place[0], place[1]]) / 3).to_be_bytes()).collect::<Vec<_>>();
        let face = Face { normal: None, triangles, strips: 0, lengths: Vec::new(), points: points.into(), size: 2 };
        reader.byte()?;
        builder.add_faces(&[face], reader.take(STYLE)?)?;
    }
    Some(builder.finish())
}
