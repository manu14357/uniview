//! Lines that belong to no body: those of sketches, and lines and curves of
//! their own. The edges of bodies in older files are written the same way.

use uniview_model::Mesh;

use crate::bytes::Reader;

pub type Line = Vec<[f64; 3]>;

/// The mark of a line in a list of several things.
pub const LINE: u8 = 0x52;

/// What follows the sphere of an element with the lines of a sketch. `None`
/// if it holds something else, such as a plane or a point.
pub fn read_drawn(data: &[u8], at: usize) -> Option<Mesh> {
    let mut reader = Reader::new(data, at);
    let [0xff, _, _, 0] = reader.bytes()? else { return None };
    let count = reader.count()?;
    read_lines(&mut reader, count, true).map(mesh)
}

/// What follows the sphere of a line or curve of its own.
pub fn read_curve(data: &[u8], at: usize) -> Option<Mesh> {
    let mut reader = Reader::new(data, at);
    let [0xff, 0xff, _, 0] = reader.bytes()? else { return None };
    let _deviations = reader.take(12)?;
    let count = reader.count()?;
    read_lines(&mut reader, count, false).map(mesh)
}

fn mesh(lines: Vec<Line>) -> Mesh {
    Mesh { edges: Some(lines), ..Mesh::default() }
}

pub fn read_lines(reader: &mut Reader, count: usize, are_marked: bool) -> Option<Vec<Line>> {
    let mut lines = Vec::new();
    for _ in 0..count {
        if are_marked && reader.byte()? != LINE {
            return None;
        }
        lines.push(read_line(reader)?);
    }
    Some(lines)
}

fn read_line(reader: &mut Reader) -> Option<Line> {
    skip_form(reader)?;
    let count = reader.count()?;
    // Other values for lines that share points with a body are not known.
    let 1 = reader.byte()? else { return None };
    let points = reader.list(count, 12)?.chunks_exact(12).filter_map(|point| Reader::new(point, 0).point());
    let line: Line = points.map(|point| point.map(f64::from)).collect();
    line.iter().flatten().all(|number| number.is_finite()).then_some(line)
}

/// The number of a face or an edge in the exact shape, and what is known of
/// its form, such as the radius of a circle.
pub fn skip_form(reader: &mut Reader) -> Option<()> {
    let _number = reader.take(4)?;
    let length = u16::from_le_bytes(reader.bytes()?);
    reader.take(usize::from(length)).map(drop)
}
