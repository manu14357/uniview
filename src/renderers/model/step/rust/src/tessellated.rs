//! Triangles that AP242 files store, for parts without an exact shape.

use uniview_brep::QuickMap;
use uniview_model::Mesh;

use crate::file::{Args, Entity, File};
use crate::kind::Kind;
use crate::style::{Color, Styles};

/// Reads the triangles of an item and of the items in it.
pub struct Reader<'a> {
    file: &'a File<'a>,
    styles: &'a Styles,
    /// Length of the file's unit in millimetres.
    unit: f64,
    points: QuickMap<Entity, Vec<[f64; 3]>>,
    pub mesh: Mesh,
}

impl<'a> Reader<'a> {
    pub fn new(file: &'a File<'a>, styles: &'a Styles, unit: f64) -> Self {
        Self { file, styles, unit, points: QuickMap::default(), mesh: Mesh::default() }
    }

    pub fn read(&mut self, entity: Entity, color: Option<Color>, depth: usize) {
        if depth > 8 || self.styles.is_hidden(entity) {
            return;
        }
        let color = self.styles.color(entity).or(color);
        let mut args = self.file.args(entity);
        args.skip();
        match self.file.kind(entity) {
            Kind::TessellatedSolid | Kind::TessellatedShell | Kind::TessellatedSet => {
                args.list().into_iter().for_each(|item| self.read(item, color, depth + 1));
            }
            kind @ (Kind::TriangulatedFace | Kind::ComplexTriangulatedFace | Kind::TriangulatedSet | Kind::ComplexTriangulatedSet) => {
                let Some(points) = args.entity() else { return };
                let mut normals = Vec::new();
                args.skip_many(1).numbers(&mut normals);
                if matches!(kind, Kind::TriangulatedFace | Kind::ComplexTriangulatedFace) {
                    args.skip(); // the exact face
                }
                let mut numbers = Vec::new();
                args.numbers(&mut numbers);
                let triangles = match kind {
                    Kind::TriangulatedFace | Kind::TriangulatedSet => triples(&mut args),
                    _ => {
                        let mut triangles = strips(&mut args, true);
                        triangles.extend(strips(&mut args, false));
                        triangles
                    }
                };
                self.add(points, &numbers, &normals, &triangles, color);
            }
            _ => {}
        }
    }

    /// `numbers` are those of the points in their list, and `triangles` those
    /// of `numbers`; both count from 1.
    fn add(&mut self, points: Entity, numbers: &[f64], normals: &[f64], triangles: &[[usize; 3]], color: Option<Color>) {
        let (file, unit) = (self.file, self.unit);
        let points = self.points.entry(points).or_insert_with(|| {
            let mut values = Vec::new();
            file.args(points).skip_many(2).numbers(&mut values);
            values.chunks_exact(3).map(|p| [p[0] * unit, p[1] * unit, p[2] * unit]).collect()
        });
        let count = if numbers.is_empty() { points.len() } else { numbers.len() };
        let place = |i: usize| if numbers.is_empty() { Some(i) } else { (numbers[i] as usize).checked_sub(1) };
        let Some(positions) = (0..count).map(|i| points.get(place(i)?).copied()).collect::<Option<Vec<_>>>() else { return };
        // One normal per point, one for all of a flat face, or none.
        let normals: Vec<[f32; 3]> = match normals.len() / 3 {
            0 => Vec::new(),
            n => (0..count).map(|i| if n == count { i } else { 0 }).map(|i| [0, 1, 2].map(|k| normals[3 * i + k] as f32)).collect(),
        };
        // Parts with and without normals do not go together.
        if normals.is_empty() && !self.mesh.normals.is_empty() || !normals.is_empty() && self.mesh.normals.len() != self.mesh.positions.len() {
            self.mesh.normals.clear();
        }
        let keep = self.mesh.normals.len() == self.mesh.positions.len();
        let triangles: Vec<[u32; 3]> = triangles
            .iter()
            .filter(|t| t.iter().all(|i| (1..=count).contains(i)))
            .map(|t| t.map(|i| i as u32 - 1))
            .collect();
        self.mesh.add_face(&positions, if keep { &normals } else { &[] }, &triangles, color.unwrap_or_default());
    }
}

fn triples(args: &mut Args) -> Vec<[usize; 3]> {
    let mut numbers = Vec::new();
    args.numbers(&mut numbers);
    numbers.chunks_exact(3).map(|t| [t[0] as usize, t[1] as usize, t[2] as usize]).collect()
}

/// Rows of points in which each point makes a triangle with the two before, or
/// with the one before and the first.
fn strips(args: &mut Args, zigzag: bool) -> Vec<[usize; 3]> {
    let mut triangles = Vec::new();
    if !args.open() {
        return triangles;
    }
    let mut row = Vec::new();
    while !args.is_done() {
        row.clear();
        args.numbers(&mut row);
        for i in 2..row.len() {
            let [a, b, c] = if !zigzag {
                [0, i - 1, i]
            } else if i % 2 == 0 {
                [i - 2, i - 1, i]
            } else {
                [i - 1, i - 2, i]
            };
            let t = [a, b, c].map(|i| row[i] as usize);
            if t[0] != t[1] && t[1] != t[2] && t[2] != t[0] {
                triangles.push(t);
            }
        }
    }
    args.close();
    triangles
}
