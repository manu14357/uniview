//! Writes small JT files in the plainest way the format allows: nothing is
//! compressed unless a test asks for it.

#![allow(dead_code)]

use uniview_model::Scene;

const COMMON: [u8; 12] = [0xc8, 0x2a, 0xd1, 0x11, 0x9b, 0x6b, 0x00, 0x80, 0xc7, 0xbb, 0x59, 0x97];
const PART: [u8; 12] = [0xfb, 0x38, 0xd1, 0x11, 0xa5, 0x06, 0x00, 0x60, 0x97, 0xbd, 0xc6, 0xe1];
const LATE_LOADED: [u8; 12] = [0xbd, 0xfb, 0xd1, 0x11, 0xa3, 0xa7, 0x00, 0xaa, 0x00, 0xd1, 0x09, 0x54];
const PRIMITIVES: [u8; 12] = [0xd9, 0x1a, 0xd3, 0x11, 0x9d, 0xaf, 0x00, 0xa0, 0xc9, 0xc7, 0xdd, 0xc2];
const GRAPH: [u8; 16] = [1; 16];
pub const VERSIONS: [&str; 5] = ["8.1", "9.0", "9.5", "10.0", "10.5"];

/// A tetrahedron with three edges along the axes.
pub const CORNERS: [[f32; 3]; 4] = [[0.0, 0.0, 0.0], [0.0, 2.0, 0.0], [3.0, 0.0, 0.0], [0.0, 0.0, 4.0]];

#[derive(Default)]
struct Bytes(Vec<u8>);

impl Bytes {
    fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }

    fn u8(self, value: u8) -> Self {
        self.raw(&[value])
    }

    fn u16(self, value: u16) -> Self {
        self.raw(&value.to_le_bytes())
    }

    fn u32(self, value: u32) -> Self {
        self.raw(&value.to_le_bytes())
    }

    fn u64(self, value: u64) -> Self {
        self.raw(&value.to_le_bytes())
    }

    fn floats(self, values: &[f32]) -> Self {
        values.iter().fold(self, |bytes, v| bytes.raw(&v.to_le_bytes()))
    }

    fn words(self, values: &[i32]) -> Self {
        values.iter().fold(self.u32(values.len() as u32), |bytes, v| bytes.raw(&v.to_le_bytes()))
    }

    fn string(self, text: &str) -> Self {
        text.encode_utf16().fold(self.u32(text.encode_utf16().count() as u32), Self::u16)
    }
}

fn guid(first: u32, tail: [u8; 12]) -> Vec<u8> {
    [first.to_le_bytes().to_vec(), tail.to_vec()].concat()
}

fn element(kind: &[u8], data: &[u8]) -> Vec<u8> {
    Bytes::default().u32(17 + data.len() as u32).raw(kind).u8(0).raw(data).0
}

#[derive(Clone, Copy, PartialEq)]
pub enum Pack {
    None,
    Zlib,
    Xz,
}

/// A file in the making. Nodes and attributes have numbers the test chooses.
pub struct File {
    pub version: &'static str,
    pub pack: Pack,
    major: u32,
    nodes: Vec<u8>,
    atoms: Vec<u8>,
    atom_count: i32,
    properties: Vec<(i32, Vec<i32>)>,
    segments: Vec<([u8; 16], Vec<u8>)>,
}

impl File {
    pub fn new(version: &'static str) -> Self {
        let major = version.split('.').next().unwrap().parse().unwrap();
        Self { version, pack: Pack::None, major, nodes: vec![], atoms: vec![], atom_count: 0, properties: vec![], segments: vec![] }
    }

    /// A file with one part that has one shape.
    pub fn with_shape(version: &'static str, shape: impl Fn(&Self) -> Vec<u8>) -> Self {
        let mut file = Self::new(version);
        let data = shape(&file);
        file.partition(1, &[2], "parts/Solid.jt").part(2, &[], &[3]).shape(3, &[], &data);
        file
    }

    /// The version number in front of a group of fields.
    fn local(&self, bytes: Bytes, version: u8) -> Bytes {
        match self.major {
            8 => bytes,
            9 => bytes.u16(version.into()),
            _ => bytes.u8(version),
        }
    }

    fn start(&self, id: i32, attributes: &[i32], hidden: bool) -> Bytes {
        self.local(Bytes::default().u32(id as u32), 1).u32(hidden.into()).words(attributes)
    }

    fn add(&mut self, first: u32, tail: [u8; 12], data: Bytes) -> &mut Self {
        self.nodes.extend(element(&guid(first, tail), &data.0));
        self
    }

    pub fn partition(&mut self, id: i32, children: &[i32], file: &str) -> &mut Self {
        let mut data = self.local(self.start(id, &[], false), 1).words(children);
        if self.major > 9 {
            data = data.u8(1);
        }
        self.add(0x10dd_103e, COMMON, data.u32(0).string(file))
    }

    pub fn part(&mut self, id: i32, attributes: &[i32], children: &[i32]) -> &mut Self {
        self.add(0xce35_7244, PART, self.local(self.start(id, attributes, false), 1).words(children))
    }

    pub fn group(&mut self, id: i32, children: &[i32], hidden: bool) -> &mut Self {
        self.add(0x10dd_101b, COMMON, self.local(self.start(id, &[], hidden), 1).words(children))
    }

    /// Levels of detail, the finest first.
    pub fn levels(&mut self, id: i32, children: &[i32]) -> &mut Self {
        self.add(0x10dd_104c, COMMON, self.local(self.start(id, &[], false), 1).words(children))
    }

    /// Shows only one of its children.
    pub fn switch(&mut self, id: i32, children: &[i32], chosen: i32) -> &mut Self {
        let group = self.local(self.start(id, &[], false), 1).words(children);
        self.add(0x10dd_10f3, COMMON, self.local(group, 1).u32(chosen as u32))
    }

    pub fn instance(&mut self, id: i32, attributes: &[i32], child: i32) -> &mut Self {
        self.add(0x10dd_102a, COMMON, self.local(self.start(id, attributes, false), 1).u32(child as u32))
    }

    /// A set of triangle strips whose data is the element `data`.
    pub fn shape(&mut self, id: i32, attributes: &[i32], data: &[u8]) -> &mut Self {
        self.shape_in(id, attributes, data, &[])
    }

    /// The same with the two corners of the box around it, and its area.
    pub fn shape_in(&mut self, id: i32, attributes: &[i32], data: &[u8], extent: &[f32]) -> &mut Self {
        let segment = [id as u8 | 0x80; 16];
        self.add(0x10dd_1077, COMMON, self.local(self.start(id, attributes, false), 1).floats(&[0.0; 6][..if self.major > 9 { 0 } else { 6 }]).floats(extent));
        self.segments.push((segment, data.to_vec()));
        let value = self.atom(guid(0xe0b0_5be5, LATE_LOADED), |atom| atom.raw(&segment));
        self.link(id, "JT_LLPROP_SHAPEIMPL", value)
    }

    pub fn property(&mut self, id: i32, key: &str, value: &str) -> &mut Self {
        let value = self.text(value);
        self.link(id, key, value)
    }

    fn link(&mut self, id: i32, key: &str, value: i32) -> &mut Self {
        let key = self.text(key);
        match self.properties.iter_mut().find(|(node, _)| *node == id) {
            Some((_, pairs)) => pairs.extend([key, value]),
            None => self.properties.push((id, vec![key, value])),
        }
        self
    }

    fn text(&mut self, text: &str) -> i32 {
        self.atom(guid(0x10dd_106e, COMMON), |atom| atom.string(text))
    }

    fn atom(&mut self, kind: Vec<u8>, value: impl Fn(Bytes) -> Bytes) -> i32 {
        self.atom_count += 1;
        let data = self.local(self.local(Bytes::default().u32(self.atom_count as u32), 1).u32(0), 1);
        self.atoms.extend(element(&kind, &value(data).0));
        self.atom_count
    }

    fn attribute(&self, id: i32, version: u8) -> Bytes {
        let data = self.local(Bytes::default().u32(id as u32), version).u8(0).u32(0);
        if self.major > 9 { data.u32(0) } else { data }
    }

    /// The 16 numbers of a matrix that points, as rows, are multiplied with.
    pub fn transform(&mut self, id: i32, matrix: [f64; 16]) -> &mut Self {
        let data = self.local(self.attribute(id, 1), 1).u16(0xffff);
        let data = if self.major == 8 {
            data.floats(&matrix.map(|v| v as f32))
        } else {
            matrix.iter().fold(data, |data, v| data.raw(&v.to_le_bytes()))
        };
        self.add(0x10dd_1083, COMMON, data)
    }

    pub fn shift(&mut self, id: i32, [x, y, z]: [f64; 3]) -> &mut Self {
        self.transform(id, [1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, x, y, z, 1.0])
    }

    /// `palette` is the entry in the palette of the shape below, or -1.
    pub fn material(&mut self, id: i32, diffuse: [f32; 4], palette: i32) -> &mut Self {
        let blending = if diffuse[3] < 1.0 { 0x10 } else { 0 };
        let data = self.local(self.attribute(id, if palette == -1 { 1 } else { 2 }), 1).u16(blending);
        let data = data.floats(&[0.1; 4]).floats(&diffuse).floats(&[0.0; 9]);
        self.add(0x10dd_1030, COMMON, if palette == -1 { data } else { data.u32(palette as u32) })
    }

    /// For every face the palette entry it uses. Only in version 10.
    pub fn palette_map(&mut self, id: i32, map: &[i32]) -> &mut Self {
        let data = self.attribute(id, 2).u8(1).raw(&self.list(map));
        self.add(0x10dd_1106, COMMON, data)
    }

    /// A list without compression.
    fn list(&self, values: &[i32]) -> Vec<u8> {
        if self.major == 8 {
            return Bytes::default().u8(0).words(values).0;
        }
        let data = Bytes::default().u32(values.len() as u32);
        if values.is_empty() {
            return data.0;
        }
        values.iter().fold(data.u8(0).u32(32 * values.len() as u32), |data, v| data.u32(*v as u32)).0
    }

    /// The tetrahedron the way the version stores it.
    pub fn tetrahedron(&self) -> Vec<u8> {
        if self.major == 8 { self.strip(&[]) } else { self.mesh(&[]) }
    }

    /// The tetrahedron with 8 bits for each coordinate.
    pub fn rounded_tetrahedron(&self) -> Vec<u8> {
        if self.major == 8 { self.rounded_strip() } else { self.tetrahedron_of(&[], true) }
    }

    /// The tetrahedron of versions 9 and 10, with a normal per point or none.
    pub fn mesh(&self, normals: &[[f32; 3]]) -> Vec<u8> {
        self.tetrahedron_of(normals, false)
    }

    /// The tetrahedron as one strip, with a colour per vertex or none.
    pub fn strip(&self, colors: &[[f32; 3]]) -> Vec<u8> {
        let mut vertices = Bytes::default();
        for i in [0, 1, 2, 3, 0, 1] {
            vertices = vertices.floats(colors.get(i).map_or(&[], |c| &c[..])).floats(&CORNERS[i]);
        }
        let size = vertices.0.len() as u32;
        let data = Bytes::default().raw(&[0; 14]).raw(&[0, 0, u8::from(!colors.is_empty())]).u32(0);
        // A negative size says that the vertices are not compressed.
        let data = data.raw(&self.list(&[0, 6])).u32(size).u32(size.wrapping_neg()).raw(&vertices.0);
        element(&guid(0x10dd_10ab, COMMON), &data.0)
    }

    fn rounded_strip(&self) -> Vec<u8> {
        let mut data = Bytes::default().raw(&[0; 17]).u32(8).raw(&self.list(&[0, 6]));
        for max in [3.0, 2.0, 4.0] {
            data = data.floats(&[0.0, max]).u8(8);
        }
        data = data.u32(4);
        for axis in 0..3 {
            data = data.raw(&self.list(&CORNERS.map(|corner| if corner[axis] > 0.0 { 255 } else { 0 })));
        }
        // The strip is 0 1 2 3 0 1, and for the last two the guess is 4 and 5.
        element(&guid(0x10dd_10ab, COMMON), &data.raw(&self.list(&[0, 1, 2, 3, -4, -4])).0)
    }

    /// Four triangles, each a face, and four points with three triangles each.
    fn tetrahedron_of(&self, normals: &[[f32; 3]], rounded: bool) -> Vec<u8> {
        let local = |data| self.local(data, 1);
        let list = |data: Bytes, values: &[i32]| data.raw(&self.list(values));
        let sizes = [3.0, 2.0, 4.0];
        let mut data = local(local(Bytes::default().u32(0))).u64(0);
        if self.major > 9 {
            data = data.raw(&[0; 25]);
        }
        // JT 9.0 has no checksum between the two versions.
        data = if self.version == "9.0" { local(local(data)) } else { local(self.local(data, 2).u32(0)) };
        // Degrees of the points by context, corners, faces, and flags.
        for symbols in [&[3, 3, 3][..], &[3], &[], &[], &[], &[], &[], &[], &[3; 4], &[0, 1, 2, 3], &[0; 4]] {
            data = list(data, symbols);
        }
        // Where the normal changes around a point: once, or never.
        let once = [i32::from(!normals.is_empty()); 4];
        for symbols in [&[][..], &once, &[], &[], &[], &[], &[]] {
            data = list(data, symbols);
        }
        for _ in 0..if self.major > 9 { 2 } else { 3 } {
            data = list(data, &[]);
        }
        data = list(list(data.words(&[]), &[]), &[]).u32(0);
        data = data.u64(if normals.is_empty() { 2 } else { 2 | 8 }).u32(0).u32(4).u32(4);

        data = data.u32(4).u8(3);
        for size in sizes {
            data = data.floats(&[0.0, size]).u8(if rounded { 8 } else { 0 });
        }
        for (axis, size) in sizes.into_iter().enumerate() {
            let values = CORNERS.map(|corner| corner[axis]);
            data = if rounded { list(data, &values.map(|v| (v / size * 255.0) as i32)) } else { self.exact(data, &values) };
        }
        data = data.u32(0);
        if !normals.is_empty() {
            data = data.u32(4).u8(3).u8(0);
            for axis in 0..3 {
                data = self.exact(data, &normals.iter().map(|normal| normal[axis]).collect::<Vec<_>>());
            }
            data = data.u32(0);
        }
        element(&guid(0x10dd_10ab, COMMON), &data.0)
    }

    /// Version 9 keeps the exponents apart from the other bits.
    fn exact(&self, data: Bytes, values: &[f32]) -> Bytes {
        let bits = |part: fn(u32) -> u32| self.list(&values.iter().map(|v| part(v.to_bits()) as i32).collect::<Vec<_>>());
        if self.major > 9 { data.raw(&bits(|b| b)) } else { data.raw(&bits(|b| b >> 23)).raw(&bits(|b| b & 0x7f_ffff)) }
    }

    /// A box that is stored as a corner and a size.
    pub fn solid_box(&self, corner: [f32; 3], size: [f32; 3]) -> Vec<u8> {
        let local = |data| self.local(data, 1);
        let data = local(local(local(Bytes::default().u32(0))).u32(0).u32(0).u32(0)).u32(1).u32(1);
        let data = data.floats(&[1.0, 0.0, 0.0, 0.0]).floats(&corner).floats(&size).u32(0);
        element(&guid(0xe403_73c2, PRIMITIVES), &data.0)
    }

    fn graph(&self) -> Vec<u8> {
        let end = Bytes::default().u32(16).raw(&[0xff; 16]).0;
        let table = Bytes::default().raw(&self.nodes).raw(&end).raw(&self.atoms).raw(&end).u16(1).u32(self.properties.len() as u32);
        let add = |table: Bytes, (id, pairs): &(i32, Vec<i32>)| pairs.iter().fold(table.u32(*id as u32), |t, v| t.u32(*v as u32)).u32(0);
        self.properties.iter().fold(table, add).0
    }

    pub fn bytes(&self) -> Vec<u8> {
        let graph = self.graph();
        let (flag, algorithm, packed) = match self.pack {
            Pack::None => (0, 1, graph),
            Pack::Zlib => (2, 2, miniz_oxide::deflate::compress_to_vec_zlib(&graph, 6)),
            Pack::Xz => (3, 3, xz(&graph)),
        };
        let graph = Bytes::default().u32(flag).u32(packed.len() as u32 + 1).u8(algorithm).raw(&packed).0;

        let wide = self.major > 9;
        let offset = |data: Bytes, at: usize| if wide { data.u64(at as u64) } else { data.u32(at as u32) };
        let segments: Vec<_> = std::iter::once((GRAPH, graph)).chain(self.segments.iter().cloned()).collect();
        let contents = 80 + 5 + if wide { 8 } else { 4 } + 16;
        let mut data = Bytes(format!("{:80}", format!("Version {} JT", self.version)).into_bytes()).u8(0).u32(0);
        data = offset(data, contents).raw(&GRAPH).u32(segments.len() as u32);
        let mut at = contents + 4 + segments.len() * if wide { 32 } else { 28 };
        for (id, segment) in &segments {
            data = offset(data.raw(id), at).u32(segment.len() as u32 + 24).u32(0);
            at += segment.len() + 24;
        }
        for (id, segment) in &segments {
            data = data.raw(id).u32(1).u32(segment.len() as u32 + 24).raw(segment);
        }
        data.0
    }

    #[track_caller]
    pub fn read(&self) -> Scene {
        uniview_jt::read(&self.bytes()).unwrap()
    }

    #[track_caller]
    pub fn error(&self) -> String {
        uniview_jt::read(&self.bytes()).unwrap_err().to_string()
    }
}

/// An XZ file that holds the data without packing it, up to what the reader
/// uses: the checksums are zero, and the index at the end is left out.
fn xz(data: &[u8]) -> Vec<u8> {
    const LZMA2_WITH_1_MB: [u8; 3] = [0x21, 1, 16];
    let mut file = Bytes::default().raw(b"\xfd7zXZ\0").raw(&[0; 6]).u8(2).u8(0).raw(&LZMA2_WITH_1_MB).raw(&[0; 7]);
    for (index, chunk) in data.chunks(1000).enumerate() {
        file = file.u8(if index == 0 { 1 } else { 2 }).raw(&(chunk.len() as u16 - 1).to_be_bytes()).raw(chunk);
    }
    file.u8(0).0
}

pub type Triangle = [[f64; 3]; 3];

pub fn triangles(scene: &Scene, mesh: usize) -> Vec<Triangle> {
    let mesh = &scene.meshes[mesh];
    mesh.triangles.iter().map(|t| t.map(|i| mesh.positions[i as usize])).collect()
}

/// Six times the volume; negative when the triangles face inwards.
pub fn volume(triangles: &[Triangle]) -> f64 {
    let product = |[a, b, c]: &Triangle| a[0] * (b[1] * c[2] - b[2] * c[1]) + a[1] * (b[2] * c[0] - b[0] * c[2]) + a[2] * (b[0] * c[1] - b[1] * c[0]);
    triangles.iter().map(product).sum()
}

/// Whether every edge is used once in each direction.
pub fn is_closed(triangles: &[Triangle]) -> bool {
    let edges: Vec<_> = triangles.iter().flat_map(|[a, b, c]| [(*a, *b), (*b, *c), (*c, *a)]).collect();
    edges.iter().all(|(a, b)| edges.iter().filter(|e| **e == (*b, *a)).count() == 1)
}
