//! Writes the USD files the tests read.

#![allow(dead_code)] // each test file uses its own share of this

use std::collections::BTreeMap;

use uniview_model::{Node, Placement, Scene, IDENTITY};

/// The text form with the usual first lines: metres, Z up.
pub fn text(body: &str) -> Vec<u8> {
    format!("#usda 1.0\n(\n    metersPerUnit = 1\n    upAxis = \"Z\"\n)\n{body}").into_bytes()
}

pub fn read(body: &str) -> Scene {
    uniview_usd::read(&text(body)).unwrap()
}

/// A square of one unit in the XY plane.
pub const SQUARE: &str = "
    point3f[] points = [(0, 0, 0), (1, 0, 0), (1, 1, 0), (0, 1, 0)]
    int[] faceVertexCounts = [4]
    int[] faceVertexIndices = [0, 1, 2, 3]
";

/// A package; every file starts at a multiple of 64 bytes, as it should.
pub fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut out = Vec::new();
    let mut list = Vec::new();
    for (name, data) in files {
        let start = out.len();
        let pad = 64 - (start + 34 + name.len()) % 64;
        let sizes = [0u32, data.len() as u32, data.len() as u32].map(u32::to_le_bytes).concat();
        let names = [(name.len() as u16).to_le_bytes(), (pad as u16 + 4).to_le_bytes()].concat();
        out.extend(b"PK\x03\x04\x0a\0\0\0\0\0\0\0\0\0");
        out.extend([&sizes[..], &names, name.as_bytes(), &[0, 0], &(pad as u16).to_le_bytes()].concat());
        out.resize(out.len() + pad, 0);
        out.extend(*data);
        list.extend(b"PK\x01\x02\x0a\0\x0a\0\0\0\0\0\0\0\0\0");
        list.extend([&sizes[..], &(name.len() as u16).to_le_bytes(), &[0; 12], &(start as u32).to_le_bytes(), name.as_bytes()].concat());
    }
    let (start, count) = (out.len() as u32, files.len() as u16);
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend([&count.to_le_bytes()[..], &count.to_le_bytes(), &(list.len() as u32).to_le_bytes(), &start.to_le_bytes(), &[0, 0]].concat());
    out
}

/// The visible parts with a shape or a missing file, with where they are.
pub fn parts(scene: &Scene) -> Vec<(&Node, Placement)> {
    let mut world: Vec<(Placement, bool)> = Vec::new();
    for node in &scene.nodes {
        let (above, shown) = node.parent.map_or((IDENTITY, true), |p| world[p as usize]);
        let m = above.map(|row| {
            let mut sum = [0, 1, 2, 3].map(|k| (0..3).map(|i| row[i] * node.placement[i][k]).sum::<f64>());
            sum[3] += row[3];
            sum
        });
        world.push((m, shown && node.visible));
    }
    let all = scene.nodes.iter().zip(&world);
    all.filter(|(node, (_, shown))| *shown && (!node.meshes.is_empty() || node.missing.is_some())).map(|(node, (m, _))| (node, *m)).collect()
}

/// Lowest and highest corner of everything shown, and its surface, in metres.
pub fn measure(scene: &Scene) -> ([f64; 3], [f64; 3], f64) {
    let (mut low, mut high, mut area) = ([f64::MAX; 3], [f64::MIN; 3], 0.0);
    for (node, m) in parts(scene) {
        for mesh in &node.meshes {
            let mesh = &scene.meshes[*mesh as usize];
            let place = |p: [f64; 3]| m.map(|row| (row[0] * p[0] + row[1] * p[1] + row[2] * p[2] + row[3]) / 1000.0);
            let points: Vec<_> = mesh.positions.iter().map(|p| place(*p)).collect();
            for p in points.iter().copied().chain(mesh.edges.iter().flatten().flatten().map(|p| place(*p))) {
                low = [0, 1, 2].map(|k| low[k].min(p[k]));
                high = [0, 1, 2].map(|k| high[k].max(p[k]));
            }
            for t in &mesh.triangles {
                let [a, b, c] = t.map(|i| points[i as usize]);
                let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
                let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                area += n.iter().map(|c| c * c).sum::<f64>().sqrt() / 2.0;
            }
        }
    }
    (low, high, area)
}

pub fn near(a: [f64; 3], b: [f64; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-6)
}

/// Values of the binary form.
#[derive(Debug, Clone)]
pub enum Value {
    Bool(bool),
    Double(f64),
    Token(&'static str),
    /// A list of names, as prims use it.
    Names(Vec<&'static str>),
    /// An array of names, as attributes use it.
    Tokens(Vec<&'static str>),
    Ints(Vec<i32>),
    /// Vectors of three numbers.
    Floats(Vec<[f32; 3]>),
    Halves(Vec<[u16; 3]>),
    Scalars(Vec<f32>),
    Vector([f64; 3]),
    /// A vector of small whole numbers, stored in place.
    Small([i8; 3]),
    Matrix([f64; 16]),
    Quaternion([f32; 4]),
    Paths(Vec<&'static str>),
    /// File and prim.
    Reference(&'static str, &'static str),
    Samples(Vec<(f64, Value)>),
    Specifier(u32),
    Choice(&'static str, &'static str),
}

/// A file in the binary form.
pub struct Crate {
    pub version: [u8; 3],
    tokens: Vec<String>,
    strings: Vec<u32>,
    paths: Vec<String>,
    fields: Vec<(u32, u64)>,
    lists: Vec<i32>,
    specs: Vec<[i32; 3]>,
    /// The header and the values.
    data: Vec<u8>,
}

const ARRAY: u64 = 1 << 63;
const INLINED: u64 = 1 << 62;
const PRESSED: u64 = 1 << 61;

/// LZ4 with nothing repeated.
pub fn pressed(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0];
    let count = data.len();
    out.push((count.min(15) as u8) << 4);
    if count >= 15 {
        let rest = count - 15;
        out.extend(std::iter::repeat_n(255, rest / 255));
        out.push((rest % 255) as u8);
    }
    out.extend(data);
    out
}

/// Integers as differences: the most usual one is free, the others take as
/// many bytes as they need.
pub fn integers(values: &[i32]) -> Vec<u8> {
    let mut steps = Vec::new();
    let mut last = 0i32;
    for value in values {
        steps.push(value.wrapping_sub(last));
        last = *value;
    }
    let usual = steps.iter().copied().max_by_key(|s| steps.iter().filter(|o| *o == s).count()).unwrap_or(0);
    let mut codes = vec![0u8; values.len().div_ceil(4)];
    let mut rest = Vec::new();
    for (i, step) in steps.iter().enumerate() {
        let code = if *step == usual {
            0
        } else if let Ok(small) = i8::try_from(*step) {
            rest.extend(small.to_le_bytes());
            1
        } else if let Ok(small) = i16::try_from(*step) {
            rest.extend(small.to_le_bytes());
            2
        } else {
            rest.extend(step.to_le_bytes());
            3
        };
        codes[i / 4] |= code << (2 * (i % 4));
    }
    pressed(&[&usual.to_le_bytes()[..], &codes, &rest].concat())
}

impl Crate {
    pub fn new(version: [u8; 3]) -> Self {
        let mut data = b"PXR-USDC".to_vec();
        data.extend(version);
        data.resize(88, 0);
        // The empty name cannot stand for a property, whose number is negative.
        let tokens = vec![String::new()];
        Self { version, tokens, strings: Vec::new(), paths: vec!["/".into()], fields: Vec::new(), lists: Vec::new(), specs: Vec::new(), data }
    }

    /// With the layer itself: metres, Z up, and its first prims.
    pub fn scene(version: [u8; 3], prims: Vec<&'static str>) -> Self {
        let mut file = Self::new(version);
        file.spec("/", 7, &[("metersPerUnit", Value::Double(1.0)), ("upAxis", Value::Token("Z")), ("primChildren", Value::Names(prims))]);
        file
    }

    fn token(&mut self, name: &str) -> u32 {
        let known = self.tokens.iter().position(|t| t == name);
        known.unwrap_or_else(|| {
            self.tokens.push(name.to_owned());
            self.tokens.len() - 1
        }) as u32
    }

    fn string(&mut self, name: &str) -> u32 {
        let token = self.token(name);
        self.strings.push(token);
        self.strings.len() as u32 - 1
    }

    fn path(&mut self, path: &str) -> u32 {
        if let Some(known) = self.paths.iter().position(|p| p == path) {
            return known as u32;
        }
        if let Some((above, _)) = split(path) {
            self.path(above);
        }
        self.paths.push(path.to_owned());
        self.paths.len() as u32 - 1
    }

    fn length(&mut self, count: usize) {
        if self.version < [0, 5, 0] {
            self.data.extend(1u32.to_le_bytes());
        }
        if self.version < [0, 7, 0] {
            self.data.extend((count as u32).to_le_bytes());
        } else {
            self.data.extend((count as u64).to_le_bytes());
        }
    }

    fn jump(&mut self) -> usize {
        self.data.extend([0; 8]);
        self.data.len() - 8
    }

    fn land(&mut self, from: usize) {
        let distance = (self.data.len() - from) as i64;
        self.data[from..from + 8].copy_from_slice(&distance.to_le_bytes());
    }

    pub fn value(&mut self, value: &Value) -> u64 {
        let at = self.data.len() as u64;
        let kind = |kind: u64| kind << 48;
        match value {
            Value::Bool(b) => kind(1) | INLINED | u64::from(*b),
            Value::Double(d) if f64::from(*d as f32) == *d => kind(9) | INLINED | u64::from((*d as f32).to_bits()),
            Value::Double(d) => {
                self.data.extend(d.to_le_bytes());
                kind(9) | at
            }
            Value::Token(t) => kind(11) | INLINED | u64::from(self.token(t)),
            Value::Specifier(s) => kind(42) | INLINED | u64::from(*s),
            Value::Names(names) => {
                let tokens: Vec<u32> = names.iter().map(|n| self.token(n)).collect();
                self.data.extend((tokens.len() as u64).to_le_bytes());
                tokens.iter().for_each(|t| self.data.extend(t.to_le_bytes()));
                kind(41) | at
            }
            Value::Tokens(names) => {
                let tokens: Vec<u32> = names.iter().map(|n| self.token(n)).collect();
                self.length(tokens.len());
                tokens.iter().for_each(|t| self.data.extend(t.to_le_bytes()));
                kind(11) | ARRAY | at
            }
            Value::Ints(values) => {
                self.length(values.len());
                if values.len() >= 16 && self.version >= [0, 5, 0] {
                    let row = integers(values);
                    self.data.extend((row.len() as u64).to_le_bytes());
                    self.data.extend(row);
                    return kind(3) | ARRAY | PRESSED | at;
                }
                values.iter().for_each(|v| self.data.extend(v.to_le_bytes()));
                kind(3) | ARRAY | at
            }
            Value::Floats(values) => {
                self.length(values.len());
                values.iter().flatten().for_each(|v| self.data.extend(v.to_le_bytes()));
                kind(24) | ARRAY | at
            }
            Value::Halves(values) => {
                self.length(values.len());
                values.iter().flatten().for_each(|v| self.data.extend(v.to_le_bytes()));
                kind(25) | ARRAY | at
            }
            Value::Scalars(values) => {
                self.length(values.len());
                if values.len() >= 16 && self.version >= [0, 6, 0] {
                    let whole = values.iter().all(|v| v.fract() == 0.0);
                    let mut table: Vec<f32> = Vec::new();
                    values.iter().for_each(|v| if !table.contains(v) { table.push(*v) });
                    let row = if whole {
                        self.data.push(b'i');
                        integers(&values.iter().map(|v| *v as i32).collect::<Vec<_>>())
                    } else {
                        self.data.push(b't');
                        self.data.extend((table.len() as u32).to_le_bytes());
                        table.iter().for_each(|v| self.data.extend(v.to_le_bytes()));
                        integers(&values.iter().map(|v| table.iter().position(|t| t == v).unwrap() as i32).collect::<Vec<_>>())
                    };
                    self.data.extend((row.len() as u64).to_le_bytes());
                    self.data.extend(row);
                    return kind(8) | ARRAY | PRESSED | at;
                }
                values.iter().for_each(|v| self.data.extend(v.to_le_bytes()));
                kind(8) | ARRAY | at
            }
            Value::Vector(v) => {
                v.iter().for_each(|v| self.data.extend(v.to_le_bytes()));
                kind(23) | at
            }
            Value::Small(v) => kind(24) | INLINED | u64::from(u32::from_le_bytes([v[0] as u8, v[1] as u8, v[2] as u8, 0])),
            Value::Matrix(m) => {
                m.iter().for_each(|v| self.data.extend(v.to_le_bytes()));
                kind(15) | at
            }
            Value::Quaternion([w, x, y, z]) => {
                [x, y, z, w].iter().for_each(|v| self.data.extend(v.to_le_bytes()));
                kind(17) | at
            }
            Value::Paths(paths) => {
                let paths: Vec<u32> = paths.iter().map(|p| self.path(p)).collect();
                self.data.push(1 | 2);
                self.data.extend((paths.len() as u64).to_le_bytes());
                paths.iter().for_each(|p| self.data.extend(p.to_le_bytes()));
                kind(34) | at
            }
            Value::Reference(file, prim) => {
                let (file, prim) = (self.string(file), self.path(prim));
                self.data.push(32);
                self.data.extend(1u64.to_le_bytes());
                self.data.extend([file.to_le_bytes(), prim.to_le_bytes()].concat());
                self.data.extend([0f64.to_le_bytes(), 1f64.to_le_bytes()].concat());
                self.data.extend(0u64.to_le_bytes());
                kind(35) | at
            }
            Value::Samples(samples) => {
                let start = self.jump();
                let times = self.data.len() as u64;
                self.data.extend((samples.len() as u64).to_le_bytes());
                samples.iter().for_each(|(time, _)| self.data.extend(time.to_le_bytes()));
                self.land(start);
                self.data.extend((kind(48) | times).to_le_bytes());
                let start = self.jump();
                let values: Vec<u64> = samples.iter().map(|(_, value)| self.value(value)).collect();
                self.land(start);
                self.data.extend((values.len() as u64).to_le_bytes());
                values.iter().for_each(|v| self.data.extend(v.to_le_bytes()));
                kind(46) | at
            }
            Value::Choice(set, name) => {
                let (set, name) = (self.string(set), self.string(name));
                self.data.extend(1u64.to_le_bytes());
                self.data.extend([set.to_le_bytes(), name.to_le_bytes()].concat());
                kind(45) | at
            }
        }
    }

    pub fn spec(&mut self, path: &str, what: i32, fields: &[(&'static str, Value)]) {
        let path = self.path(path) as i32;
        let start = self.lists.len() as i32;
        for (name, value) in fields {
            let field = (self.token(name), self.value(value));
            self.fields.push(field);
            self.lists.push(self.fields.len() as i32 - 1);
        }
        self.lists.push(-1);
        self.specs.push([path, start, what]);
    }

    pub fn prim(&mut self, path: &str, kind: &'static str, more: &[(&'static str, Value)]) {
        let fields = [&[("specifier", Value::Specifier(0)), ("typeName", Value::Token(kind))], more].concat();
        self.spec(path, 6, &fields);
    }

    pub fn attribute(&mut self, path: &str, value: Value) {
        self.spec(path, 1, &[("default", value)]);
    }

    pub fn bytes(mut self) -> Vec<u8> {
        let old = self.version < [0, 4, 0];
        let mut sections: Vec<(&str, Vec<u8>)> = Vec::new();
        let long = |n: usize| (n as u64).to_le_bytes();
        let row = |values: &[i32]| {
            let row = integers(values);
            [&long(row.len())[..], &row].concat()
        };
        let words = |values: &[i32]| values.iter().flat_map(|v| v.to_le_bytes()).collect::<Vec<u8>>();

        let order = self.ordered();
        let names = self.tokens.iter().flat_map(|t| [t.as_bytes(), &[0]].concat()).collect::<Vec<u8>>();
        let mut section = [long(self.tokens.len()), long(names.len())].concat();
        if old {
            section.extend(&names);
        } else {
            let names = pressed(&names);
            section.extend([&long(names.len())[..], &names].concat());
        }
        sections.push(("TOKENS", section));
        let strings = self.strings.iter().map(|s| *s as i32).collect::<Vec<_>>();
        sections.push(("STRINGS", [&long(strings.len())[..], &words(&strings)].concat()));

        let mut section = long(self.fields.len()).to_vec();
        if old {
            self.fields.iter().for_each(|(name, value)| section.extend([&[0; 4][..], &name.to_le_bytes(), &value.to_le_bytes()].concat()));
        } else {
            section.extend(row(&self.fields.iter().map(|f| f.0 as i32).collect::<Vec<_>>()));
            let values = pressed(&self.fields.iter().flat_map(|f| f.1.to_le_bytes()).collect::<Vec<_>>());
            section.extend([&long(values.len())[..], &values].concat());
        }
        sections.push(("FIELDS", section));
        let lists = if old { words(&self.lists) } else { row(&self.lists) };
        sections.push(("FIELDSETS", [&long(self.lists.len())[..], &lists].concat()));

        let mut section = long(self.paths.len()).to_vec();
        if old {
            for (path, name, property, jump) in &order {
                let (child, sibling) = (*jump == -1 || *jump > 0, *jump >= 0);
                if self.version == [0, 0, 1] {
                    section.extend([0; 4]);
                }
                section.extend([path.to_le_bytes(), name.to_le_bytes()].concat());
                section.extend([u8::from(child) | u8::from(sibling) << 1 | u8::from(*property) << 2, 0, 0, 0]);
                if child && sibling {
                    section.extend([0; 8]); // not looked at: the sibling comes after the children
                }
            }
        } else {
            section.extend(long(order.len()));
            section.extend(row(&order.iter().map(|o| o.0).collect::<Vec<_>>()));
            section.extend(row(&order.iter().map(|o| if o.2 { -o.1 } else { o.1 }).collect::<Vec<_>>()));
            section.extend(row(&order.iter().map(|o| o.3).collect::<Vec<_>>()));
        }
        sections.push(("PATHS", section));

        let mut section = long(self.specs.len()).to_vec();
        if old {
            for spec in &self.specs {
                if self.version == [0, 0, 1] {
                    section.extend([0; 4]);
                }
                section.extend(words(spec));
            }
        } else {
            (0..3).for_each(|k| section.extend(row(&self.specs.iter().map(|s| s[k]).collect::<Vec<_>>())));
        }
        sections.push(("SPECS", section));

        let mut contents = long(sections.len()).to_vec();
        for (name, section) in sections {
            let mut label = name.as_bytes().to_vec();
            label.resize(16, 0);
            contents.extend([&label[..], &long(self.data.len()), &long(section.len())].concat());
            self.data.extend(section);
        }
        let start = long(self.data.len());
        self.data[16..24].copy_from_slice(&start);
        self.data.extend(contents);
        self.data
    }

    /// The paths, each before those below it: its number, name, whether it is
    /// a property, and how far the next one beside it is.
    fn ordered(&mut self) -> Vec<(i32, i32, bool, i32)> {
        let mut below: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for (i, path) in self.paths.iter().enumerate() {
            if let Some((above, _)) = split(path) {
                below.entry(above.to_owned()).or_default().push(i);
            }
        }
        let mut order = Vec::new();
        self.add_ordered(0, false, &below, &mut order);
        order
    }

    fn add_ordered(&mut self, path: usize, more: bool, below: &BTreeMap<String, Vec<usize>>, order: &mut Vec<(i32, i32, bool, i32)>) {
        let text = self.paths[path].clone();
        let name = split(&text).map_or(String::new(), |(_, name)| name.to_owned());
        let property = name.starts_with('.');
        let name = self.token(name.trim_start_matches('.')) as i32;
        let place = order.len();
        order.push((path as i32, name, property, 0));
        let children = below.get(&text).cloned().unwrap_or_default();
        for (i, child) in children.iter().enumerate() {
            self.add_ordered(*child, i + 1 < children.len(), below, order);
        }
        order[place].3 = match (children.is_empty(), more) {
            (true, true) => 0,
            (true, false) => -2,
            (false, false) => -1,
            (false, true) => (order.len() - place) as i32,
        };
    }
}

/// A path as what is above it and its last name, properties with their dot.
fn split(path: &str) -> Option<(&str, &str)> {
    if path == "/" {
        return None;
    }
    let at = path.rfind(['/', '.', '{'])?;
    let name = if path[at..].starts_with('/') { &path[at + 1..] } else { &path[at..] };
    Some((if at == 0 { "/" } else { &path[..at] }, name))
}
