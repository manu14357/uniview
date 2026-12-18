//! Boxes that are stored as a place and a size instead of triangles.

use crate::bytes::{Reader, Result};
use crate::graph::level;
use crate::packet::Generation;
use crate::shape::Shape;

/// Sets with more are compressed. No such file is known.
const MAX_PLAIN: usize = 4;
const BOX: u32 = 0;

/// The corners of the faces of a unit box, as bits of x, y and z.
const FACES: [([u8; 4], [f32; 3]); 6] = [
    ([0, 4, 6, 2], [-1.0, 0.0, 0.0]),
    ([1, 3, 7, 5], [1.0, 0.0, 0.0]),
    ([0, 1, 5, 4], [0.0, -1.0, 0.0]),
    ([2, 6, 7, 3], [0.0, 1.0, 0.0]),
    ([0, 2, 3, 1], [0.0, 0.0, -1.0]),
    ([4, 5, 7, 6], [0.0, 0.0, 1.0]),
];

pub fn read(reader: &mut Reader, generation: Generation) -> Result<Shape> {
    const UNKNOWN: Result<Shape> = Err("a set of simple solids is of an unknown kind");
    let mut shape = Shape::default();
    let version = if generation == Generation::V10 { 1 } else { 2 };
    reader.take(4 + 2 * version + 4)?;
    let colored = reader.u32()? != 0;
    reader.take(4 + version)?;
    let bits = reader.u32()?;
    let count = reader.u32()? as usize;
    if bits == 0 || count > MAX_PLAIN {
        return UNKNOWN;
    }
    for _ in 0..count {
        let turn = reader.floats::<4>()?;
        let corner = reader.floats::<3>()?;
        let size = reader.floats::<3>()?;
        if colored {
            let [r, g, b] = reader.floats()?;
            shape.colors.resize(shape.colors.len() + 4 * FACES.len(), [r, g, b, 1.0].map(level));
        }
        if reader.u32()? != BOX {
            return UNKNOWN;
        }
        for (corners, normal) in FACES {
            let base = shape.positions.len() as u32;
            for bits in corners {
                let local = [0, 1, 2].map(|k| if bits >> k & 1 == 1 { size[k] } else { 0.0 });
                let moved = rotate(turn, local);
                shape.positions.push([0, 1, 2].map(|k| corner[k] + moved[k]));
                shape.normals.push(rotate(turn, normal));
            }
            shape.triangles.extend([[base, base + 1, base + 2], [base, base + 2, base + 3]]);
        }
    }
    Ok(shape)
}

/// Turns a vector by a quaternion, whose real part comes first.
fn rotate([w, x, y, z]: [f32; 4], v: [f32; 3]) -> [f32; 3] {
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let axis = [x, y, z];
    let once = cross(axis, v).map(|c| 2.0 * c);
    let twice = cross(axis, once);
    [0, 1, 2].map(|k| v[k] + w * once[k] + twice[k])
}
