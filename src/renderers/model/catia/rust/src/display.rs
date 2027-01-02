//! The display mesh of one body: points, faces and edge lines.

use std::borrow::Cow;

use uniview_model::Mesh;

use crate::bytes::Reader;

/// Kinds of the sets that faces, lines and points come in.
const FACES: u8 = 0x0a;
/// Lines where two faces go over into each other smoothly. Other formats do
/// not show such lines either.
const SMOOTH_EDGES: u8 = 2;
/// Bytes of the colour and line style behind a set or a face.
pub const STYLE: usize = 8;
/// In the fourth byte of a style; without it the colour there means nothing.
const HAS_COLOR: u8 = 2;
/// What CATIA gives to new parts.
const USUAL_COLOR: [u8; 4] = [210, 210, 255, 255];

/// Reads what follows the bounding sphere of a body.
pub fn read(data: &[u8], at: usize) -> Option<Mesh> {
    let mut reader = Reader::new(data, at);
    let table = match reader.bytes()? {
        [0xff, 0xff, _, _, 0] => Table::default(),
        [0xff, 0xff, _, _, 1] => Table::read(&mut reader)?,
        _ => return None,
    };
    let _deviation = reader.take(4)?;

    let mut builder = Builder::new(&table);
    for _ in 0..reader.byte()? {
        // Round faces that some versions keep apart, with their radius.
        let _kind = reader.take(2)?;
        let face = builder.read_face(&mut reader)?;
        let _radius = reader.take(4)?;
        builder.add_faces(&[face], reader.take(STYLE)?)?;
    }
    let (mut lines, mut has_lines) = (Vec::new(), false);
    for _ in 0..reader.byte()? {
        let [styles, kind] = reader.bytes()?;
        let count = reader.count()?;
        // One style for each, or one for the whole set.
        let styles = if styles == 1 { 1 } else { count };
        if kind == FACES {
            let mut faces = Vec::new();
            for _ in 0..count {
                let 1 = reader.byte()? else { return None };
                faces.push(builder.read_face(&mut reader)?);
            }
            builder.add_faces(&faces, reader.list(styles, STYLE)?)?;
            continue;
        }
        for _ in 0..count {
            if let Some(line) = table.read_row(&mut reader)? {
                has_lines = true;
                if kind != SMOOTH_EDGES {
                    lines.push(line);
                }
            }
        }
        reader.list(styles, STYLE)?;
    }
    let mut mesh = builder.finish();
    mesh.edges = (has_lines || mesh.triangles.is_empty()).then_some(lines);
    Some(mesh)
}

/// What the faces and lines of a body refer to.
#[derive(Default)]
pub struct Table {
    pub points: Vec<[f32; 3]>,
    /// Those of curved faces; their points come first.
    pub normals: Vec<[f32; 3]>,
}

impl Table {
    fn read(reader: &mut Reader) -> Option<Self> {
        let (points, normals) = (reader.count()?, reader.count()?);
        let [is_textured, _, textures] = reader.bytes()?;
        for _ in 0..textures {
            let dimension = reader.byte()?;
            reader.list(points, usize::from(dimension) * 4)?;
        }
        let table = Self {
            points: match reader.byte()? {
                0 => packed_points(reader, points, false)?,
                1 => plain_points(reader, points)?,
                _ => return None,
            },
            normals: if normals > 0 { packed_normals(reader, normals)? } else { Vec::new() },
        };
        if is_textured != 0 {
            // The directions along the picture.
            reader.list(points, 24)?;
        }
        table.points.iter().flatten().all(|number| number.is_finite()).then_some(table)
    }

    /// Bytes that the number of a point takes.
    pub fn index_size(&self) -> usize {
        match self.points.len() {
            0..=0xff => 1,
            0x100..=0xffff => 2,
            _ => 3,
        }
    }

    fn indices<'a>(&self, reader: &mut Reader<'a>, count: usize) -> Option<impl Iterator<Item = usize> + 'a> {
        let size = self.index_size();
        Some(reader.list(count, size)?.chunks_exact(size).map(number))
    }

    /// A line of a set, or `None` if the row is a point.
    fn read_row(&self, reader: &mut Reader) -> Option<Option<Vec<[f64; 3]>>> {
        let wide = |point: [f32; 3]| point.map(f64::from);
        match reader.byte()? {
            2 => {
                let count = reader.count()?;
                let points = self.indices(reader, count)?.map(|point| self.points.get(point).copied().map(wide));
                points.collect::<Option<_>>().map(Some)
            }
            3 => {
                let count = reader.count()?;
                let _form = reader.byte()?;
                let points = reader.list(count, 12)?.chunks_exact(12);
                Some(Some(points.filter_map(|point| Reader::new(point, 0).point()).map(wide).collect()))
            }
            5 => {
                let _symbol = reader.byte()?;
                let count = reader.count()?;
                reader.list(count, 12).map(|_| None)
            }
            _ => None,
        }
    }
}

pub fn plain_points(reader: &mut Reader, count: usize) -> Option<Vec<[f32; 3]>> {
    Some(reader.list(count, 12)?.chunks_exact(12).map_while(|point| Reader::new(point, 0).point()).collect())
}

/// Two bits per point say which of its coordinates are new; the others are
/// those of the point before.
pub fn packed_points(reader: &mut Reader, count: usize, is_older: bool) -> Option<Vec<[f32; 3]>> {
    let codes = reader.take(count.div_ceil(4))?;
    let length = if is_older { reader.u32()? as usize } else { reader.count()? };
    let values = reader.list(length, 4)?;
    let mut values = values.chunks_exact(4).map(|value| f32::from_le_bytes([value[0], value[1], value[2], value[3]]));
    let mut point = [0.0; 3];
    (0..count)
        .map(|i| {
            let first_new = match codes[i / 4] >> (i % 4 * 2) & 3 {
                0 => 0,
                1 => 3,
                2 => 2,
                _ => 1,
            };
            for value in &mut point[first_new..] {
                *value = values.next()?;
            }
            Some(point)
        })
        .collect()
}

/// Two parts of a normal are stored, and four bits that say which the third is.
/// Normals along an axis are in those bits alone.
pub fn packed_normals(reader: &mut Reader, count: usize) -> Option<Vec<[f32; 3]>> {
    let length = reader.count()?;
    let mut values = reader.list(length, 2)?.chunks_exact(2).map(|value| f32::from(i16::from_le_bytes([value[0], value[1]])) / 32767.0);
    let codes = reader.take(count.div_ceil(2))?;
    (0..count)
        .map(|i| {
            let code = codes[i / 2] >> (i % 2 * 4) & 15;
            let sign = if code % 2 == 1 { -1.0 } else { 1.0 };
            Some(match code {
                0..=5 => {
                    let (a, b) = (values.next()?, values.next()?);
                    let third = sign * (1.0 - a * a - b * b).max(0.0).sqrt();
                    match code / 2 {
                        0 => [third, a, b],
                        1 => [a, third, b],
                        _ => [a, b, third],
                    }
                }
                6 | 7 => [sign, 0.0, 0.0],
                8 | 9 => [0.0, sign, 0.0],
                10 | 11 => [0.0, 0.0, sign],
                _ => return None,
            })
        })
        .collect()
}

/// A face as the file has it. Its points make single triangles first, then
/// strips and then fans.
pub struct Face<'a> {
    /// The normal of a flat face.
    pub normal: Option<[f32; 3]>,
    pub triangles: usize,
    pub strips: usize,
    /// Of the strips and fans.
    pub lengths: Vec<usize>,
    /// The numbers of the points, each in so many bytes.
    pub points: Cow<'a, [u8]>,
    pub size: usize,
}

const NO_VERTEX: u32 = u32::MAX;

pub struct Builder<'a> {
    table: &'a Table,
    mesh: Mesh,
    /// The vertex of every point that curved faces share.
    shared: Vec<u32>,
    /// The vertex of every point in the last flat face, and that face.
    own: Vec<(u32, u32)>,
    faces: u32,
    lacks_normals: bool,
}

impl<'a> Builder<'a> {
    pub fn new(table: &'a Table) -> Self {
        Self { table, mesh: Mesh::default(), shared: Vec::new(), own: Vec::new(), faces: 0, lacks_normals: false }
    }

    /// `styles` has one for each face, or one for all.
    pub fn add_faces(&mut self, faces: &[Face], styles: &[u8]) -> Option<()> {
        let points = faces.iter().map(|face| face.points.len() / face.size).sum::<usize>();
        self.shared.resize(self.table.points.len(), NO_VERTEX);
        self.own.resize(self.table.points.len(), (0, NO_VERTEX));
        // Most points are in several triangles.
        let vertices = self.table.points.len().min(points);
        self.mesh.positions.reserve(vertices);
        self.mesh.normals.reserve(vertices);
        self.mesh.colors.reserve(vertices);
        self.mesh.triangles.reserve(points);
        for (face, style) in faces.iter().zip(styles.chunks_exact(STYLE).cycle()) {
            let color = [style[7], style[6], style[5], style[4]];
            self.add_face(face, if style[3] & HAS_COLOR == 0 { USUAL_COLOR } else { color })?;
        }
        Some(())
    }

    fn add_face(&mut self, face: &Face, color: [u8; 4]) -> Option<()> {
        self.faces += 1;
        let mut points = face.points.chunks_exact(face.size).map(number);
        let mut next = |builder: &mut Self| builder.vertex(points.next()?, face.normal, color);
        for _ in 0..face.triangles {
            let triangle = [next(self)?, next(self)?, next(self)?];
            self.add_triangle(triangle);
        }
        for (i, length) in face.lengths.iter().enumerate() {
            let is_strip = i < face.strips;
            let mut last = [NO_VERTEX; 2];
            for k in 0..*length {
                let vertex = next(self)?;
                if k < 2 {
                    last[k] = vertex;
                    continue;
                }
                // Every second triangle of a strip runs the other way round.
                let [a, b] = if is_strip && k % 2 == 1 { [last[1], last[0]] } else { last };
                self.add_triangle([a, b, vertex]);
                last = [if is_strip { last[1] } else { last[0] }, vertex];
            }
        }
        Some(())
    }

    fn add_triangle(&mut self, [a, b, c]: [u32; 3]) {
        if a != b && b != c && a != c {
            self.mesh.triangles.push([a, b, c]);
        }
    }

    fn vertex(&mut self, point: usize, flat: Option<[f32; 3]>, color: [u8; 4]) -> Option<u32> {
        let position = self.table.points.get(point)?;
        if flat.is_some() {
            let (face, vertex) = self.own[point];
            if face == self.faces {
                return Some(vertex);
            }
        } else if let Some(shared) = self.mesh.colors.get(self.shared[point] as usize) {
            if *shared == color {
                return Some(self.shared[point]);
            }
        }
        let vertex = u32::try_from(self.mesh.positions.len()).ok()?;
        let normal = flat.or_else(|| self.table.normals.get(point).copied());
        self.lacks_normals |= normal.is_none();
        self.mesh.positions.push(position.map(f64::from));
        self.mesh.normals.push(normal.unwrap_or_default());
        self.mesh.colors.push(color);
        if flat.is_some() {
            self.own[point] = (self.faces, vertex);
        } else {
            self.shared[point] = vertex;
        }
        Some(vertex)
    }

    pub fn finish(mut self) -> Mesh {
        if self.lacks_normals {
            self.mesh.normals.clear();
        }
        self.mesh
    }
    fn read_face<'b>(&self, reader: &mut Reader<'b>) -> Option<Face<'b>> {
        let parts @ 0x40..=0x4f = reader.byte()? else { return None };
        let mut amount = |bit: u8| if parts & bit != 0 { reader.count() } else { Some(0) };
        let (triangles, strips, fans) = (amount(1)?, amount(2)?, amount(4)?);
        let points = reader.count()?;
        let normal = if parts & 8 != 0 { Some(reader.point()?) } else { None };

        let rest = points.checked_sub(triangles.checked_mul(3)?)?;
        let groups = strips.checked_add(fans)?;
        let index_size = self.table.index_size();
        let mut lengths = |read: &dyn Fn(&mut Reader<'b>) -> Option<usize>| {
            let mut after = *reader;
            let lengths: Vec<usize> = (0..groups).map(|_| read(&mut after)).collect::<Option<_>>()?;
            let sum = lengths.iter().try_fold(0usize, |sum, length| sum.checked_add(*length))?;
            (sum == rest).then(|| {
                *reader = after;
                lengths
            })
        };
        // Old releases write the lengths like the numbers of points.
        let lengths = lengths(&|reader| reader.count()).or_else(|| lengths(&|reader| reader.take(index_size).map(number)))?;
        Some(Face { normal, triangles, strips, lengths, points: reader.list(points, index_size)?.into(), size: index_size })
    }
}

/// Numbers of points have their high byte first.
pub fn number(bytes: &[u8]) -> usize {
    bytes.iter().fold(0, |number, byte| number << 8 | usize::from(*byte))
}
