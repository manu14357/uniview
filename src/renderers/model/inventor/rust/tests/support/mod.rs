//! Writes small Inventor files: the container, the segments and the records
//! in them.

#![allow(dead_code)]

pub type Streams = Vec<(&'static str, Vec<u8>)>;

pub const GROUP: &str = "cfac9ea7d11181c2";
pub const SHAPE: &str = "a3e99451d2119b28";
pub const MESH: &str = "f3d39ad77547afda";
pub const LINE: &str = "cdd866623d4ab387";
pub const LIST: &str = "0786eb48d2110c07";
pub const BODY_COLOR: &str = "0886eb48d2110c07";
pub const FACE_COLOR: &str = "0f5648afd411c78d";
pub const IS_SOLID: &str = "a6f62bb3d211f409";
pub const IMPORTED: &str = "5c68ebe1d4110894";
pub const PLACED: &str = "a26371cad011b2d3";
pub const VIEW: &str = "41a2c29dd211cc99";
pub const HIDDEN: &str = "2123c271d21187a9";
pub const MODEL: &str = "5c5945f6d5113313";

pub const FACES: u32 = 0x1000_0000;
pub const EDGES: u32 = 0x2000_0000;

pub const IDENTITY: [[f64; 4]; 3] = [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0]];

pub type Corner = [f32; 3];

pub fn u32s(values: &[u32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_le_bytes()).collect()
}

pub fn text(text: &str) -> Vec<u8> {
    let units: Vec<u16> = text.encode_utf16().collect();
    [u32s(&[units.len() as u32]), units.iter().flat_map(|u| u.to_le_bytes()).collect()].concat()
}

/// A list as Inventor writes it: a mark, the count twice, and the items.
pub fn list(count: usize, items: Vec<u8>) -> Vec<u8> {
    let mark = [2, 0, 0, 0x30];
    match count as u32 {
        0 => [&mark[..], &[0; 4]].concat(),
        count => [&mark[..], &u32s(&[count, count, 7]), &items].concat(),
    }
}

pub fn numbers(values: &[u32]) -> Vec<u8> {
    list(values.len(), u32s(values))
}

/// A segment in the making.
#[derive(Clone)]
pub struct Segment {
    name: &'static str,
    version: u8,
    records: Vec<(&'static str, Vec<u8>)>,
    /// What other segments know it by, and what it knows of others.
    pub id: u8,
    pub links: Vec<(u8, u16)>,
}

impl Segment {
    pub fn new(name: &'static str, version: u8) -> Self {
        Self { name, version, records: Vec::new(), id: 0, links: Vec::new() }
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }

    pub fn record(&mut self, index: usize) -> &mut Vec<u8> {
        &mut self.records[index].1
    }

    pub fn is_wide(&self) -> bool {
        self.version <= 14
    }

    /// Adds a record and gives back its number.
    pub fn add(&mut self, kind: &'static str, record: Vec<u8>) -> u32 {
        self.records.push((kind, record));
        self.records.len() as u32
    }

    fn vectors(&self, values: &[Corner]) -> Vec<u8> {
        let fourth = [0.0f32].repeat(self.is_wide().into());
        let items = values.iter().flat_map(|v| v.iter().chain(&fourth).flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>());
        list(values.len(), items.collect())
    }

    pub fn node(&mut self, kind: &'static str, [flags, style, parent]: [u32; 3], rest: Vec<u8>) -> u32 {
        let extra = vec![0; if self.is_wide() { 4 } else { 0 }];
        let numbers = u32s(&[flags, style, 0, parent, 0]);
        self.add(kind, [vec![0; 6], extra.clone(), numbers, extra, rest].concat())
    }

    /// A style of a colour and, for a body, whether it is solid.
    pub fn style(&mut self, kind: &'static str, color: [f32; 4], solid: Option<bool>) -> u32 {
        let start = if self.is_wide() { 52 } else { 36 };
        let color = [vec![0; start], color.iter().flat_map(|v| v.to_le_bytes()).collect()].concat();
        let mut items = vec![self.add(kind, color)];
        items.extend(solid.map(|solid| self.add(IS_SOLID, vec![1, 0, 0, 0, solid.into()])));
        let extra = vec![0; if self.is_wide() { 4 } else { 0 }];
        self.add(LIST, [extra, numbers(&items)].concat())
    }

    /// A face of flat triangles, with a coarser mesh after the one to show.
    pub fn face(&mut self, style: u32, points: &[Corner], corners: &[u32], normals: &[Corner]) -> u32 {
        let mesh = [self.vectors(points), numbers(corners), self.vectors(normals)].concat();
        let coarse = [self.vectors(points), numbers(&corners[..3]), self.vectors(normals)].concat();
        let meshes = [self.node(MESH, [0; 3], mesh), self.node(MESH, [0; 3], coarse)];
        self.node(SHAPE, [0, style, 0], numbers(&meshes))
    }

    pub fn edge(&mut self, points: &[Corner]) -> u32 {
        let points = self.vectors(points);
        let line = self.node(LINE, [0; 3], points);
        self.node(SHAPE, [0; 3], numbers(&[line]))
    }

    pub fn body(&mut self, style: u32, faces: &[u32], edges: &[u32]) {
        // The body comes after its groups, so that their numbers are known.
        let body = self.records.len() as u32 + 3;
        let faces = self.node(GROUP, [FACES, style, body], numbers(faces));
        let edges = self.node(GROUP, [EDGES, 0, body], numbers(edges));
        self.node(GROUP, [0; 3], numbers(&[faces | 1 << 31, edges]));
    }

    pub fn imported(&mut self, style: u32, points: &[Corner], corners: &[u32], normals: &[Corner], directions: &[u32]) {
        let head = vec![0; if self.is_wide() { 10 } else { 6 }];
        let (points, normals) = (self.vectors(points), self.vectors(normals));
        let parts = [points, numbers(corners), normals, numbers(directions)];
        let parts: Vec<u32> = parts.into_iter().map(|part| self.add("02adf9de00000000", [head.clone(), part].concat())).collect();
        let group = self.node(GROUP, [0, style, 0], numbers(&[]));
        self.node(IMPORTED, [0, 0, group], u32s(&parts));
    }

    /// A part of an assembly; `size` is that of the part.
    pub fn placed(&mut self, id: u32, matrix: [[f64; 4]; 3], size: [f64; 6]) {
        let wide = if self.is_wide() { (4, 4) } else { (0, 0) };
        let (mut ones, mut known, mut values) = (0x8000u16, 0u16, Vec::new());
        for (i, value) in matrix.iter().flatten().chain(&[0.0, 0.0, 0.0]).enumerate() {
            match *value {
                0.0 => known |= 1 << i,
                1.0 => ones |= 1 << i,
                -1.0 => (known, ones) = (known | 1 << i, ones | 1 << i),
                value => values.extend(value.to_le_bytes()),
            }
        }
        let record = [
            vec![0; 6 + wide.0 + 4 + 4 + 1 + wide.1],
            u32s(&[0x0203]),
            [ones.to_le_bytes(), known.to_le_bytes()].concat(),
            values,
            vec![0, 7],
            u32s(&[id, 3]),
            size.iter().flat_map(|v| v.to_le_bytes()).collect(),
        ];
        self.add(PLACED, record.concat());
    }

    /// The tables at the end, each with its length behind it: the segments
    /// that are linked to, the targets in them, one that is not read, the
    /// links, and one of a fixed length with an identifier.
    fn links(&self) -> Vec<u8> {
        let number = |v: u16| v.to_le_bytes();
        let table = |items: Vec<Vec<u8>>| {
            let data = [u32s(&[items.len() as u32]), items.concat()].concat();
            [&data[..], &u32s(&[data.len() as u32])].concat()
        };
        let mut segments: Vec<u8> = self.links.iter().map(|(segment, _)| *segment).collect();
        segments.dedup();
        let place = |wanted: u8| segments.iter().position(|segment| *segment == wanted).unwrap() as u16;
        let targets = segments.iter().map(|segment| [&[7; 16][..], &number(place(*segment)), &number(1)].concat());
        let links = self.links.iter().map(|(segment, record)| [place(*segment), 0, 0, *record].map(number).concat());
        let segments = segments.iter().map(|segment| [&[*segment; 16][..], &[0; 16]].concat());
        [table(segments.collect()), table(targets.collect()), table(Vec::new()), table(links.collect()), vec![0; 4 + 18 * 4 + 16]].concat()
    }

    /// The two streams of the segment.
    pub fn streams(&self, names: [&'static str; 2], zstd: bool) -> Streams {
        let pack = |data: Vec<u8>| match zstd {
            true => ruzstd::encoding::compress_to_vec(&data[..], ruzstd::encoding::CompressionLevel::Fastest),
            false => stored(&data),
        };
        let mut kinds: Vec<&str> = self.records.iter().map(|(kind, _)| *kind).collect();
        kinds.sort_unstable();
        kinds.dedup();
        let table = |count: usize, items: Vec<u8>| [u32s(&[count as u32]), items, u32s(&[0])].concat();
        let blocks = self.records.iter().map(|(_, record)| record.len() as u32 | 1 << 31).collect::<Vec<u32>>();
        let ids = kinds.iter().flat_map(|kind| {
            let id = u64::from_str_radix(kind, 16).unwrap().to_be_bytes();
            [&id[..], &[0; 20]].concat()
        });
        let tables = [
            vec![0; 14],
            table(blocks.len(), u32s(&blocks)),
            table(0, Vec::new()),
            table(0, Vec::new()),
            table(kinds.len(), ids.collect()),
            self.links(),
        ];
        let title = b"RSe Meta Stream Version 8";
        let mut numbers = [0; 16];
        numbers[10] = self.version;
        let method = [if zstd { 2 } else { 1 }];
        let head = [
            &u32s(&[title.len() as u32])[..],
            title,
            &8u16.to_le_bytes(),
            &numbers,
            &text(self.name),
            &[self.id; 16],
            &[0; 12],
            &u32s(&[2]),
            b"on",
            &u32s(&[0]),
            &method,
            &pack(tables.concat()),
        ];
        let mut data = Vec::new();
        for (kind, record) in &self.records {
            let selector = 0x100 | kinds.iter().position(|k| k == kind).unwrap() as u32;
            data.extend(u32s(&[selector]));
            data.extend(record);
            data.extend(u32s(&[record.len() as u32]));
            data.extend(vec![0; (self.version > 18).into()]);
        }
        vec![(names[0], head.concat()), (names[1], [&[0; 17][..], &method, &pack(data)].concat())]
    }
}

/// Data in the form of zlib, but not made any shorter.
fn stored(data: &[u8]) -> Vec<u8> {
    let mut packed = vec![0x78, 0x01];
    for block in data.chunks(0xffff) {
        let length = block.len() as u16;
        packed.push(0);
        packed.extend([length.to_le_bytes(), (!length).to_le_bytes()].concat());
        packed.extend(block);
    }
    packed.extend([1, 0, 0, 0xff, 0xff, 0, 0, 0, 0]);
    packed
}

/// The stream that names a document, its files and their uses: file, part,
/// instance and title.
pub fn document(file: &str, view: &str, files: &[&str], uses: &[(u32, u32, u32, &str)]) -> Vec<u8> {
    let mut data = [15u16, 3, 0, 0, 17].iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();
    data.extend([0; 32]);
    data.extend(text("created"));
    data.extend([0; 68]);
    data.extend(text(file));
    // No states; one view with its kind.
    data.extend([&[0; 2][..], &u32s(&[0]), &[1, 0, 0, 0], &text(view), &text("DesignView"), &u32s(&[2]), &text(view)].concat());
    data.extend([9; 40]);
    data.extend([&u32s(&[files.len() as u32])[..], &text("[Primary]"), &u32s(&[2])].concat());
    for (i, path) in files.iter().enumerate() {
        data.extend(text(path));
        data.extend(u32s(&[0]));
        data.extend([&text("")[..], &[0; 2], &text(""), &u32s(&[0, 0]), &[5; 32]].concat());
        // One of a family of parts has its name there as well.
        let is_member = path.contains("family");
        data.extend(u32s(&[i as u32 + 1, 1, 1, if is_member { 0x21 } else { 1 }]));
        if is_member {
            data.extend([text("member"), u32s(&[9])].concat());
        }
    }
    for (file, part, instance, title) in uses {
        data.extend(u32s(&[0, 0, *file, *part, *part, *instance]));
        data.extend(text(title));
        data.extend([0x0f, 1, 0, 0, 0, 0x0f, 0, 0]);
    }
    data
}

pub fn file(segments: &[Streams], document: Vec<u8>) -> Vec<u8> {
    let mut streams = segments.concat();
    streams.push(("UFRxDoc", document));
    compound(&streams)
}

const SECTOR: usize = 512;
const PICTURES: &str = "RefdFiles";

/// Adds data to a list of sectors of this size, the last one first so that it
/// is in pieces, and gives back the first. `next` says what follows each.
fn add_chain(sectors: &mut Vec<u8>, next: &mut Vec<u32>, size: usize, data: &[u8]) -> u32 {
    let mut follower = 0xffff_fffe;
    for sector in data.chunks(size).rev() {
        sectors.extend(sector);
        sectors.resize(sectors.len().next_multiple_of(size), 0);
        next.push(follower);
        follower = next.len() as u32 - 1;
    }
    follower
}

/// A compound file. Streams that begin with M and B are in the folder of the
/// document, and pictures in one of their own in it; others with a path are in
/// a folder of another document.
pub fn compound(streams: &Streams) -> Vec<u8> {
    let (mut sectors, mut next) = (Vec::new(), Vec::new());
    let (mut small, mut next_small) = (Vec::new(), Vec::new());
    let entry = |name: &str, kind: u8, [right, child]: [u32; 2], start: u32, size: usize| {
        let mut entry: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let length = entry.len() as u16 + 2;
        entry.resize(64, 0);
        entry.extend(length.to_le_bytes());
        entry.extend([kind, 1]);
        entry.extend(u32s(&[u32::MAX, right, child]));
        entry.resize(116, 0);
        entry.extend(u32s(&[start, size as u32, 0]));
        entry
    };
    // The root, its folders, and the streams one beside the other.
    let folder = |name: &str| match name.split_once('/') {
        Some((PICTURES, _)) => 3,
        Some(_) => 0,
        None if name.starts_with(['M', 'B']) => 1,
        None => 2,
    };
    let in_folder = |wanted: usize| (0..streams.len()).filter(move |i| folder(streams[*i].0) == wanted);
    let first = |wanted: usize| in_folder(wanted).next().map_or(u32::MAX, |i| i as u32 + 4);
    let folders = [
        entry("Other", 1, [2, first(0)], 0, 0),
        entry("RSeStorage", 1, [first(2), 3], 0, 0),
        entry(PICTURES, 1, [first(1), first(3)], 0, 0),
    ];
    let mut entries = folders.concat();
    for (i, (name, data)) in streams.iter().enumerate() {
        let right = in_folder(folder(name)).find(|other| *other > i).map_or(u32::MAX, |i| i as u32 + 4);
        let start = match data.len() {
            ..4096 => add_chain(&mut small, &mut next_small, 64, data),
            _ => add_chain(&mut sectors, &mut next, SECTOR, data),
        };
        entries.extend(entry(name.rsplit('/').next().unwrap(), 2, [right, u32::MAX], start, data.len()));
    }
    let start = add_chain(&mut sectors, &mut next, SECTOR, &small);
    let directory = [entry("Root Entry", 5, [u32::MAX, 1], start, small.len()), entries].concat();
    let directory = add_chain(&mut sectors, &mut next, SECTOR, &directory);
    let small_table = add_chain(&mut sectors, &mut next, SECTOR, &u32s(&next_small));

    let tables = (next.len() * 4).div_ceil(SECTOR);
    let first = next.len() as u32;
    let mut file = vec![0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
    file.resize(30, 0);
    file.extend([9, 0, 6, 0]);
    file.resize(44, 0);
    file.extend(u32s(&[tables as u32, directory, 0, 4096, small_table, 1, 0xffff_fffe, 0]));
    file.extend((0..109).flat_map(|i| if i < tables as u32 { first + i } else { u32::MAX }.to_le_bytes()));
    next.resize(tables * SECTOR / 4, u32::MAX);
    [file, sectors, u32s(&next)].concat()
}

/// A segment as the only one of a file.
pub fn single(segment: &Segment) -> Vec<u8> {
    file(&[segment.streams(["Ma", "Ba"], false)], Vec::new())
}

pub const RED: [f32; 4] = [1.0, 0.0, 0.0, 1.0];
pub const BLUE: [f32; 4] = [0.0, 0.0, 1.0, 1.0];

/// The corners and triangles of a box from 0 to these lengths.
pub fn cuboid([x, y, z]: [f32; 3]) -> Vec<([Corner; 4], Corner)> {
    let corner = |i: usize| [if i & 1 > 0 { x } else { 0.0 }, if i & 2 > 0 { y } else { 0.0 }, if i & 4 > 0 { z } else { 0.0 }];
    let sides = [
        ([0, 2, 3, 1], [0.0, 0.0, -1.0]),
        ([4, 5, 7, 6], [0.0, 0.0, 1.0]),
        ([0, 1, 5, 4], [0.0, -1.0, 0.0]),
        ([2, 6, 7, 3], [0.0, 1.0, 0.0]),
        ([0, 4, 6, 2], [-1.0, 0.0, 0.0]),
        ([1, 3, 7, 5], [1.0, 0.0, 0.0]),
    ];
    sides.map(|(corners, normal)| (corners.map(corner), normal)).to_vec()
}

/// Adds a box as a body, one of its faces in a colour of its own.
pub fn add_cuboid(segment: &mut Segment, size: [f32; 3], solid: bool) {
    let red = segment.style(BODY_COLOR, RED, Some(solid));
    let blue = segment.style(FACE_COLOR, BLUE, None);
    let faces: Vec<u32> = cuboid(size)
        .iter()
        .enumerate()
        .map(|(i, (points, normal))| segment.face(if i == 1 { blue } else { 0 }, points, &[0, 1, 2, 0, 2, 3], &[*normal; 4]))
        .collect();
    let edges: Vec<u32> = cuboid(size)[..2].iter().map(|(p, _)| segment.edge(&[p[0], p[1], p[2], p[3], p[0]])).collect();
    segment.body(red, &faces, &edges);
}
