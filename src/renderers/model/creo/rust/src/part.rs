//! Puts the faces of a part together.

use uniview_model::Mesh;

use crate::colors::Colors;
use crate::container::Container;
use crate::display;
use crate::index::Index;
use crate::mesh::{fill, Corner, Surface};
use crate::outline::{Fineness, Line};
use crate::table::{self, Edge, Face, Kind, Role, Tables};

#[derive(Default)]
pub struct Part {
    pub solid: Mesh,
    /// Surfaces that do not belong to the solid.
    pub surfaces: Mesh,
    /// Faces that could not be read.
    pub missing: usize,
    /// The exact shape is stored in a way that only the program itself reads,
    /// and what is here are the triangles it had on the screen.
    pub is_scrambled: bool,
    /// Faces that reach out of the space the file states for them.
    pub doubtful: usize,
}

/// Distance a triangle may lie off its surface, as a share of the size of the
/// part. With the whole part on screen this is less than a pixel.
const CHORD: f64 = 1.0 / 2000.0;
const ANGLE: f64 = 0.3;

/// Without a face the section has about 500 bytes, and with one over 1000.
const EMPTY: usize = 700;

pub fn read(file: &Container, colors: &Colors) -> Option<Part> {
    let data = file.section("VisibGeom")?;
    if !data.starts_with(b"\xe0\0Sld_VisGeom\0") {
        let (solid, missing) = display::read(file, colors.of_part());
        return Some(Part { solid, missing, is_scrambled: data.len() > EMPTY, ..Part::default() });
    }
    let Tables { mut faces, edges, unread } = table::read(&data);
    // Some faces, often those of holes, are kept elsewhere.
    let others = file.section("ActDatums").map(|data| table::read(&data)).unwrap_or_default();
    let known = Index::new(faces.iter().map(|face| face.id));
    faces.extend(others.faces.into_iter().filter(|face| known.find(face.id).is_none()));
    let index = Index::new(faces.iter().map(|face| face.id));
    let mut absent: Vec<u32> = edges.iter().flat_map(|edge| edge.faces).filter(|id| *id != 0 && index.find(*id).is_none()).collect();
    if !absent.is_empty() {
        // Faces that the file hides are not missed.
        let hidden = file.section("NovisGeom").map(|data| table::read(&data)).unwrap_or_default();
        let hidden = Index::new(hidden.faces.iter().map(|face| face.id));
        absent.retain(|id| hidden.find(*id).is_none());
        absent.sort_unstable();
        absent.dedup();
    }
    let mut part = Builder::new(&faces, &index, &edges).build(colors);
    part.missing += unread + absent.len();
    Some(part)
}

struct Builder<'a> {
    faces: &'a [Face],
    edges: &'a [Edge],
    edge_index: Index,
    /// Places in `faces` of the two faces of every edge.
    sides: Vec<[Option<usize>; 2]>,
    /// What each face is part of.
    roles: Vec<Role>,
}

impl<'a> Builder<'a> {
    fn new(faces: &'a [Face], index: &Index, edges: &'a [Edge]) -> Self {
        let sides: Vec<_> = edges.iter().map(|edge| edge.faces.map(|id| index.find(id))).collect();
        let mut used = vec![false; faces.len()];
        sides.iter().flatten().flatten().for_each(|i| used[*i] = true);
        let roles = faces.iter().zip(used).map(|(face, used)| if used { face.role } else { Role::Hidden }).collect();
        let mut builder = Self { faces, edges, edge_index: Index::new(edges.iter().map(|edge| edge.id)), sides, roles };
        builder.settle_roles();
        builder
    }

    /// Finds out what the faces are part of for which the file does not tell.
    /// Those of a solid close it all around, those of a surface end somewhere.
    fn settle_roles(&mut self) {
        let is_unclear: Vec<bool> = self.roles.iter().map(|role| *role == Role::Unclear).collect();
        if !is_unclear.contains(&true) {
            return;
        }
        // Neighbours are put in groups, each named by one of them.
        let mut groups: Vec<usize> = (0..self.faces.len()).collect();
        fn group(groups: &mut [usize], mut i: usize) -> usize {
            while groups[i] != i {
                groups[i] = groups[groups[i]];
                i = groups[i];
            }
            i
        }
        let mut ends = Vec::new();
        for (edge, sides) in self.edges.iter().zip(&self.sides) {
            match sides.map(|i| i.filter(|i| is_unclear[*i])) {
                [Some(a), Some(b)] => {
                    let (a, b) = (group(&mut groups, a), group(&mut groups, b));
                    groups[a] = b;
                }
                [Some(i), None] | [None, Some(i)] if edge.faces.contains(&0) => ends.push(i),
                _ => {}
            }
        }
        let mut is_open = vec![false; self.faces.len()];
        ends.into_iter().for_each(|i| is_open[group(&mut groups, i)] = true);
        for i in (0..self.faces.len()).filter(|i| is_unclear[*i]) {
            self.roles[i] = if is_open[group(&mut groups, i)] { Role::Surface } else { Role::Solid };
        }
    }

    fn shown(&self) -> impl Iterator<Item = (usize, &'a Face)> + '_ {
        self.faces.iter().enumerate().filter(|(i, _)| self.roles[*i] != Role::Hidden)
    }

    fn build(&self, colors: &Colors) -> Part {
        let mut part = Part::default();
        let mut low = [f64::INFINITY; 3];
        let mut high = [f64::NEG_INFINITY; 3];
        for (_, face) in self.shown() {
            for k in 0..3 {
                low[k] = low[k].min(face.extent[k]);
                high[k] = high[k].max(face.extent[k + 3]);
            }
        }
        let size = (0..3).map(|k| (high[k] - low[k]).powi(2)).sum::<f64>().sqrt();
        let size = if size.is_finite() && size > 0.0 { size } else { 1.0 };
        let fineness = Fineness { chord: size * CHORD, angle: ANGLE };

        let shape = |i: usize| (self.roles[i] != Role::Hidden).then(|| &self.faces[i].shape);
        let lines = self.edges.iter().zip(&self.sides).map(|(edge, sides)| Line::new(edge, sides.map(|i| i.and_then(shape)), fineness));
        let lines: Vec<Option<Line>> = lines.collect();
        // Some edges are left over from modelling and are in no border.
        let mut used = vec![false; lines.len()];
        for (i, face) in self.shown() {
            let loops: Option<Vec<_>> = face.loops.iter().map(|first| self.border(i, *first, &lines, &mut used)).collect();
            let surface = loops.and_then(|mut loops| {
                loops.retain(|corners| corners.len() > 2);
                if loops.is_empty() { Some(Surface::default()) } else { fill(&face.shape, &loops, face.flipped, fineness) }
            });
            let Some(surface) = surface else {
                part.missing += 1;
                continue;
            };
            let slack = size * 0.01;
            let fits = |p: &[f64; 3]| (0..3).all(|k| p[k] >= face.extent[k] - slack && p[k] <= face.extent[k + 3] + slack);
            part.doubtful += usize::from(!surface.points.iter().all(fits));
            let mesh = if self.roles[i] == Role::Solid { &mut part.solid } else { &mut part.surfaces };
            mesh.add_face(&surface.points, &surface.normals, &surface.triangles, colors.of(face.id));
        }
        part.solid.edges = Some(Vec::new());
        part.surfaces.edges = Some(Vec::new());
        for (i, line) in lines.into_iter().enumerate() {
            let (edge, sides) = (&self.edges[i], &self.sides[i]);
            let Some(line) = line.filter(|_| used[i] && edge.kind != Kind::Seam) else { continue };
            let is_solid = sides.iter().flatten().any(|i| self.roles[*i] == Role::Solid);
            let mesh = if is_solid { &mut part.solid } else { &mut part.surfaces };
            mesh.edges.get_or_insert_default().push(line.points);
        }
        part
    }

    /// The corners of a loop, or `None` if it is not closed. Marks its edges.
    fn border(&self, face: usize, first: u32, lines: &[Option<Line>], used: &mut [bool]) -> Option<Vec<Corner>> {
        let mut corners: Vec<Corner> = Vec::new();
        let mut visited = Vec::new();
        let mut at = first;
        for _ in 0..self.edges.len() {
            let i = self.edge_index.find(at)?;
            let edge = &self.edges[i];
            let side = self.sides[i].iter().position(|side| *side == Some(face))?;
            let line = lines[i].as_ref()?;
            visited.push(i);
            let corner = |i: usize| Corner { point: line.points[i], place: [line.places[i][2 * side], line.places[i][2 * side + 1]] };
            let last = line.points.len() - 1;
            corners.extend((0..last).map(|i| corner(if edge.forward[side] { i } else { last - i })));
            at = edge.next[side];
            if at == first {
                // Two lines on top of each other enclose nothing.
                if corners.len() > 2 {
                    visited.into_iter().for_each(|i| used[i] = true);
                }
                return Some(corners);
            }
        }
        None
    }
}
