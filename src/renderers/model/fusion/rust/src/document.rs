//! One design file: its archive, what the design in it says, and its shapes.

use std::cell::OnceCell;
use std::collections::HashMap;

use uniview_acis::topology::{self, Model};
use uniview_acis::mesh::{self, Meshing};
use uniview_acis::Stream;
use uniview_brep::Extent;
use uniview_model::{Mesh, Placement, DEFAULT_COLOR};

use crate::design::{self, Design, Look};
use crate::links::{self, Links};
use crate::segment::Segment;
use crate::zip::Entry;
use crate::{paramesh, protein};

/// Centimetres, which the shapes of designs are in.
const UNIT: f64 = 10.0;
/// The attribute that has the name a design gives to a face.
const FACE_NAME: &[u8] = b"NEUTRON_Material_attrib_def";

pub struct Document<'a> {
    entries: Vec<Entry<'a>>,
    pub design: Design,
    pub links: Links,
    /// The shape files that are used, by name.
    shapes: HashMap<String, Option<Shapes>>,
    colors: OnceCell<HashMap<String, [u8; 4]>>,
    meshes: OnceCell<HashMap<String, paramesh::ParaMesh>>,
}

struct Shapes {
    model: Model,
    unit: f64,
    /// For the number that the design gives a body its place in the file.
    numbers: HashMap<u64, usize>,
    /// The names of the faces, if the design names any of them.
    faces: Vec<Option<String>>,
}

impl<'a> Document<'a> {
    pub fn open(entries: Vec<Entry<'a>>) -> Option<Self> {
        let is_list = |entry: &&Entry| {
            let folder = entry.folder().unwrap_or_default();
            entry.file() == "MetaStream.dat" && (folder.starts_with("Design") || folder.starts_with("FusionDesignSegmentType"))
        };
        // The part of an archive that is the design as it is now is marked.
        let found = entries.iter().filter(is_list).max_by_key(|entry| entry.name.contains("[Active]"))?;
        let records = found.name.strip_suffix("MetaStream.dat").map(|folder| format!("{folder}BulkStream.dat"))?;
        let records = entries.iter().find(|entry| entry.name == records.as_str())?.read()?;
        let list = found.read()?;
        let folder = found.name.split('/').next().unwrap_or_default().to_owned();
        let design = design::read(&Segment::open(&list, &records)?);
        let links = entries.iter().find(|entry| entry.file() == "RedirectionsStream.dat").and_then(Entry::read).map(|data| links::read(&data));
        let mut document = Self {
            entries,
            design,
            links: links.unwrap_or_default(),
            shapes: HashMap::new(),
            colors: OnceCell::new(),
            meshes: OnceCell::new(),
        };
        if !document.design.mapped && document.design.meshes.is_empty() {
            document.take_all_shapes(&folder);
        }
        document.open_shapes();
        Some(document)
    }

    /// Older designs that do not say which shapes are their bodies show all.
    fn take_all_shapes(&mut self, folder: &str) {
        let mut found = Vec::new();
        for entry in &self.entries {
            if (entry.has_extension("smb") || entry.has_extension("smbh")) && entry.name.starts_with(folder) {
                let count = entry.read().and_then(|data| Some(topology::read(&Stream::open(&data)?).bodies.len())).unwrap_or(0);
                found.extend((0..count as u64).map(|place| design::Body { file: entry.file().to_owned(), key: place, counted: true, ..design::Body::default() }));
            }
        }
        let design = &mut self.design;
        for (number, body) in found.into_iter().enumerate() {
            // Numbers that no record has.
            let record = u64::MAX - number as u64;
            design.bodies.insert(record, body);
            design.components.entry(design.root).or_default().bodies.push(record);
        }
    }

    fn open_shapes(&mut self) {
        let mut files: HashMap<&str, Vec<&design::Body>> = HashMap::new();
        for body in self.design.bodies.values() {
            files.entry(&body.file).or_default().push(body);
        }
        for (file, bodies) in files {
            let data = self.entries.iter().find(|entry| entry.file() == file).and_then(Entry::read);
            self.shapes.insert(file.to_owned(), data.and_then(|data| Shapes::open(&data, &bodies)));
        }
    }

    /// The colour of a material of this design.
    pub fn color(&self, look: Option<&Look>) -> Option<[u8; 4]> {
        let look = look?;
        let colors = self.colors.get_or_init(|| {
            let packages = self.entries.iter().filter(|entry| entry.has_extension("protein")).filter_map(Entry::read);
            packages.fold(HashMap::new(), |mut all, package| {
                all.extend(protein::colors(&package));
                all
            })
        });
        colors.get(&look.asset).or_else(|| colors.get(&look.preset)).copied().or(look.color)
    }

    /// The shape file of a body and the number of the body in that.
    fn find(&self, body: u64) -> Option<(&Shapes, usize)> {
        let body = self.design.bodies.get(&body)?;
        let shapes = self.shapes.get(&body.file)?.as_ref()?;
        shapes.numbers.get(&body.key).map(|number| (shapes, *number))
    }

    /// The ends of a box around a body, in millimetres.
    pub fn ends(&self, body: u64) -> Option<[[f64; 3]; 2]> {
        let (shapes, number) = self.find(body)?;
        let found = mesh::extent(&shapes.model, number);
        (found.size() > 0.0).then(|| [found.low.map(|p| p * shapes.unit), found.high.map(|p| p * shapes.unit)])
    }

    /// The files with the bodies that `wanted` lists, for a model of the size
    /// `whole`.
    pub fn files(&self, wanted: &[u64], whole: f64) -> Vec<Bodies<'_>> {
        let mut places: Vec<(&str, usize, u64)> = Vec::new();
        for body in wanted {
            if let Some((_, number)) = self.find(*body) {
                places.push((self.design.bodies[body].file.as_str(), number, *body));
            }
        }
        places.sort_unstable();
        let mut files = Vec::new();
        for group in places.chunk_by(|a, b| a.0 == b.0) {
            let Some(Some(shapes)) = self.shapes.get(group[0].0) else { continue };
            let mut all = Extent::NONE;
            let mut bodies = Vec::new();
            for same in group.chunk_by(|a, b| a.1 == b.1) {
                let extent = mesh::extent(&shapes.model, same[0].1);
                all.join(&extent);
                bodies.push((same[0].1, extent.size(), same.iter().map(|one| one.2).collect()));
            }
            let meshing = Meshing::new(&shapes.model, shapes.unit, (whole / shapes.unit).max(all.size()));
            files.push(Bodies { meshing, unit: shapes.unit, bodies });
        }
        files
    }

    /// The mesh of a body that is one by itself.
    pub fn mesh_body(&self, record: u64) -> Option<Mesh> {
        let body = self.design.meshes.get(&record)?;
        let meshes = self.meshes.get_or_init(|| {
            let files = self.entries.iter().filter(|entry| entry.has_extension("paramesh")).filter_map(Entry::read);
            files.filter_map(|data| paramesh::read(&data)).map(|mesh| (mesh.id.clone(), mesh)).collect()
        });
        Some(meshes.get(&body.file)?.mesh(&body.placement, self.color(body.look.as_ref()).unwrap_or(DEFAULT_COLOR)))
    }

    /// Gives the faces of the shapes the colours that the design says.
    pub fn paint(&mut self) {
        let mut plans = Vec::new();
        for (record, body) in &self.design.bodies {
            let Some((shapes, number)) = self.find(*record) else { continue };
            let color = self.color(body.look.as_ref()).unwrap_or(DEFAULT_COLOR);
            let own: HashMap<&str, [u8; 4]> = body.faces.iter().filter_map(|(face, look)| Some((face.as_str(), self.color(Some(look))?))).collect();
            for face in shapes.model.shape.faces_of(number as u32) {
                let name = shapes.faces.get(face as usize).and_then(Option::as_deref);
                let color = name.and_then(|name| own.get(name)).copied().unwrap_or(color);
                plans.push((body.file.clone(), face, color));
            }
        }
        for (file, face, color) in plans {
            if let Some(Some(shapes)) = self.shapes.get_mut(&file) {
                shapes.model.shape.faces[face as usize].color = color;
            }
        }
    }
}

/// The bodies of a file that a design shows.
pub struct Bodies<'a> {
    pub meshing: Meshing<'a>,
    /// In millimetres.
    pub unit: f64,
    /// Of each the number in the file, the size in its unit, and the records.
    pub bodies: Vec<(usize, f64, Vec<u64>)>,
}

impl Shapes {
    fn open(data: &[u8], wanted: &[&design::Body]) -> Option<Self> {
        let stream = Stream::open(data)?;
        let model = topology::read(&stream);
        let mut numbers: HashMap<u64, usize> = HashMap::new();
        for (place, body) in model.bodies.iter().enumerate() {
            if let Some(key) = body.key.and_then(|key| u64::try_from(key).ok()) {
                numbers.entry(key).or_insert(place);
            }
        }
        // Some designs do not use the numbers in the file but count its bodies.
        if wanted.iter().any(|body| !numbers.contains_key(&body.key) || body.counted) {
            numbers = (0..model.bodies.len()).map(|place| (place as u64, place)).collect();
        }
        let named = wanted.iter().any(|body| !body.faces.is_empty());
        let faces = if named { model.face_texts(&stream, FACE_NAME) } else { Vec::new() };
        // The text begins with a mark.
        let name = |text: &[u8]| std::str::from_utf8(text).ok().map(|text| text.trim_start_matches('@').to_owned());
        let faces = faces.into_iter().map(|text| text.and_then(name)).collect();
        Some(Self { unit: stream.unit.unwrap_or(UNIT), model, numbers, faces })
    }
}

/// `outer` after `inner`.
pub fn compose(outer: &Placement, inner: &Placement) -> Placement {
    outer.map(|row| {
        let part = |k: usize| row[0] * inner[0][k] + row[1] * inner[1][k] + row[2] * inner[2][k];
        [part(0), part(1), part(2), part(3) + row[3]]
    })
}

/// What undoes a placement, if anything does.
pub fn inverse(m: &Placement) -> Option<Placement> {
    let minor = |r: usize, c: usize| {
        let ([r0, r1], [c0, c1]) = ([(r + 1) % 3, (r + 2) % 3], [(c + 1) % 3, (c + 2) % 3]);
        m[r0][c0] * m[r1][c1] - m[r0][c1] * m[r1][c0]
    };
    let size = m[0][0] * minor(0, 0) + m[0][1] * minor(0, 1) + m[0][2] * minor(0, 2);
    (size.abs() > 1e-12).then(|| {
        [0, 1, 2].map(|r| {
            let row = [0, 1, 2].map(|c| minor(c, r) / size);
            let shift = row[0] * m[0][3] + row[1] * m[1][3] + row[2] * m[2][3];
            [row[0], row[1], row[2], 0.0 - shift]
        })
    })
}

#[cfg(test)]
mod tests {
    use super::{compose, inverse};

    #[test]
    fn undoes_a_placement() {
        let place = [[0.0, -2.0, 0.0, 5.0], [2.0, 0.0, 0.0, -1.0], [0.0, 0.0, -2.0, 7.0]];
        let same = compose(&inverse(&place).unwrap(), &place);
        for (r, row) in same.iter().enumerate() {
            for (c, value) in row.iter().enumerate() {
                assert!((value - f64::from(u8::from(r == c))).abs() < 1e-12);
            }
        }
        assert_eq!(inverse(&[[0.0; 4]; 3]), None);
    }
}
