//! The triangles that the program had on the screen when it saved the file,
//! for files in which the exact shape cannot be read.

use uniview_model::Mesh;

use crate::container::Container;
use crate::values::Values;
use crate::vector::{cross, dot};

/// How far the length of a normal may be from 1.
const NEAR: f32 = 1e-3;
/// Three numbers of the normal and three of the place.
const PER_POINT: usize = 6;

/// The triangles, in one colour, and how many faces could not be read.
pub fn read(file: &Container, color: [u8; 4]) -> (Mesh, usize) {
    let mut mesh = Mesh::default();
    let mut missing = 0;
    let Some(data) = file.section("SolidPrimdata") else { return (mesh, 0) };
    let mut last = Counts::default();
    let mut at = 0;
    while let Some(start) = data.get(at..).and_then(|rest| rest.iter().position(|b| *b == STRIPS)).map(|next| at + next) {
        at = start + 1;
        let mut values = Values::new(&data, at);
        let Some(count) = head(&mut values, &mut last) else { continue };
        match points(&mut values, count, &last.ends) {
            Some(strips) => {
                strips.add_to(&mut mesh, color);
                at = values.at;
            }
            None => missing += 1,
        }
    }
    (mesh, missing)
}

/// The kind of a row with strips of triangles.
const STRIPS: u8 = b'T';

/// What a row has only if it is not as in the one before.
#[derive(Default)]
struct Counts {
    /// Where the strips end, in points.
    ends: Vec<u32>,
    numbers: usize,
}

/// Reads a row up to its points, and gives the count of their numbers. Few
/// other bytes look like such a row, so there is no need to know all that is
/// between them.
fn head(values: &mut Values, last: &mut Counts) -> Option<usize> {
    const LISTS: u32 = 4;
    const PARTS: u32 = 282;
    values.next_int()?; // size
    (values.next_int()? == LISTS).then_some(())?;
    let count = values.count(last.ends.len())?;
    let ends = values.ints(count)?;
    let is_rising = ends.is_sorted_by(|a, b| a < b) && ends.first().is_some_and(|first| *first > 2);
    is_rising.then_some(())?;
    for _ in 0..6 {
        values.next_int()?; // attributes, solid, versions, and how to colour
    }
    (values.next_int()? == PARTS).then_some(())?;
    values.next_int()?;
    (values.next_int()? == PARTS).then_some(())?;
    let numbers = values.count(last.numbers)?;
    (numbers == *ends.last()? as usize * PER_POINT).then_some(())?;
    *last = Counts { ends, numbers };
    Some(numbers)
}

struct Strips<'a> {
    points: Vec<[f64; 3]>,
    normals: Vec<[f32; 3]>,
    ends: &'a [u32],
}

fn points<'a>(values: &mut Values, count: usize, ends: &'a [u32]) -> Option<Strips<'a>> {
    values.skip()?;
    let numbers = values.singles(count)?;
    let (rows, _) = numbers.as_chunks::<PER_POINT>();
    let normals: Vec<[f32; 3]> = rows.iter().map(|[x, y, z, ..]| [*x, *y, *z]).collect();
    let is_unit = |n: &[f32; 3]| (n.iter().map(|v| v * v).sum::<f32>().sqrt() - 1.0).abs() < NEAR;
    let points = rows.iter().map(|[.., x, y, z]| [*x, *y, *z].map(f64::from)).collect();
    normals.iter().all(is_unit).then_some(Strips { points, normals, ends })
}

impl Strips<'_> {
    fn add_to(&self, mesh: &mut Mesh, color: [u8; 4]) {
        let mut triangles = Vec::new();
        let mut start = 0;
        for end in self.ends {
            triangles.extend((start..end.saturating_sub(2)).filter_map(|i| self.triangle([i, i + 1, i + 2])));
            start = *end;
        }
        mesh.add_face(&self.points, &self.normals, &triangles, color);
    }

    /// The triangle with its front where the normals point, or `None` if it
    /// has no area: strips are joined by such.
    fn triangle(&self, corners: [u32; 3]) -> Option<[u32; 3]> {
        let [a, b, c] = corners.map(|i| self.points[i as usize]);
        let side = |p: [f64; 3]| [0, 1, 2].map(|k| p[k] - a[k]);
        let area = cross(side(b), side(c));
        let normals = corners.map(|i| self.normals[i as usize]);
        let front = [0, 1, 2].map(|k| normals.iter().map(|n| f64::from(n[k])).sum());
        let [i, j, k] = corners;
        match dot(area, front) {
            share if share > 0.0 => Some(corners),
            share if share < 0.0 => Some([i, k, j]),
            _ => None,
        }
    }
}
