//! The nodes of a file: every body, face, curve and so on is one, and they
//! name each other by number.

use crate::layout::{self, Count, Field, Layout, Name, Value, BASE};
use crate::source::{Binary, Source, Text};

/// Types of nodes.
pub mod kind {
    pub const END: u16 = 1;
    pub const ASSEMBLY: u16 = 10;
    pub const INSTANCE: u16 = 11;
    pub const BODY: u16 = 12;
    pub const SHELL: u16 = 13;
    pub const FACE: u16 = 14;
    pub const LOOP: u16 = 15;
    pub const EDGE: u16 = 16;
    pub const FIN: u16 = 17;
    pub const VERTEX: u16 = 18;
    pub const REGION: u16 = 19;
    pub const POINT: u16 = 29;
    pub const LINE: u16 = 30;
    pub const CIRCLE: u16 = 31;
    pub const ELLIPSE: u16 = 32;
    pub const INTERSECTION: u16 = 38;
    pub const CHART: u16 = 40;
    pub const LIMIT: u16 = 41;
    pub const POLES: u16 = 45;
    pub const PLANE: u16 = 50;
    pub const CYLINDER: u16 = 51;
    pub const CONE: u16 = 52;
    pub const SPHERE: u16 = 53;
    pub const TORUS: u16 = 54;
    pub const BLEND: u16 = 56;
    pub const BLEND_BOUND: u16 = 59;
    pub const OFFSET: u16 = 60;
    pub const SWEPT: u16 = 67;
    pub const SPUN: u16 = 68;
    pub const IDENTIFIER: u16 = 79;
    pub const DEFINITION: u16 = 80;
    pub const ATTRIBUTE: u16 = 81;
    pub const INTEGERS: u16 = 82;
    pub const REALS: u16 = 83;
    pub const LETTERS: u16 = 84;
    pub const VECTORS: u16 = 85;
    pub const WIDE_LETTERS: u16 = 98;
    pub const TRANSFORM: u16 = 100;
    pub const B_SURFACE: u16 = 124;
    pub const NURBS_SURFACE: u16 = 126;
    pub const KNOT_COUNTS: u16 = 127;
    pub const KNOTS: u16 = 128;
    pub const TRIMMED: u16 = 133;
    pub const B_CURVE: u16 = 134;
    pub const NURBS_CURVE: u16 = 136;
    pub const SURFACE_CURVE: u16 = 137;
    pub const POLYLINE_DATA: u16 = 185;
    pub const MESH_DATA: u16 = 189;
    pub const INTEGER_TOOTH: u16 = 190;
    pub const INTEGER_COMB: u16 = 191;
    pub const VECTOR_TOOTH: u16 = 192;
    pub const VECTOR_COMB: u16 = 193;
    pub const POLYLINE: u16 = 200;
    pub const MESH: u16 = 201;

    /// The types this reader uses; it only passes over the others.
    pub const USED: &[u16] = &[
        ASSEMBLY, INSTANCE, BODY, SHELL, FACE, LOOP, EDGE, FIN, VERTEX, REGION, POINT, LINE, CIRCLE, ELLIPSE,
        INTERSECTION, CHART, LIMIT, POLES, PLANE, CYLINDER, CONE, SPHERE, TORUS, BLEND, BLEND_BOUND, OFFSET, SWEPT,
        SPUN, IDENTIFIER, DEFINITION, ATTRIBUTE, INTEGERS, REALS, LETTERS, VECTORS, WIDE_LETTERS, TRANSFORM,
        B_SURFACE, NURBS_SURFACE, KNOT_COUNTS, KNOTS, TRIMMED, B_CURVE, NURBS_CURVE, SURFACE_CURVE, POLYLINE_DATA, MESH_DATA, INTEGER_TOOTH, INTEGER_COMB,
        VECTOR_TOOTH, VECTOR_COMB, POLYLINE, MESH,
    ];
}

/// Why data cannot be read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// It is something else.
    NotParasolid,
    /// It breaks off before the first body.
    Damaged,
}

#[derive(Debug, Clone, Copy)]
struct Record {
    index: u32,
    layout: u16,
    /// Where its values start, and how many there are.
    start: u32,
    count: u32,
}

#[derive(Debug, Default)]
pub struct Nodes {
    layouts: Vec<Layout>,
    records: Vec<Record>,
    /// Place of each node's record by the number of the node.
    by_index: Vec<u32>,
    /// All values of all nodes. Every kind of value fits into a real number.
    values: Vec<f64>,
    /// Nothing is missing at the end.
    pub is_whole: bool,
    pub schema: u32,
}

#[derive(Debug, Clone, Copy)]
pub struct Node<'a> {
    nodes: &'a Nodes,
    layout: &'a Layout,
    values: &'a [f64],
    pub index: u32,
}

impl<'a> Node<'a> {
    pub fn kind(&self) -> u16 {
        self.layout.kind
    }

    /// The values from the start of a field; none if the node lacks it.
    pub fn list(&self, name: Name) -> &'a [f64] {
        self.layout.place(name).and_then(|place| self.values.get(place..)).unwrap_or(&[])
    }

    pub fn number(&self, name: Name) -> f64 {
        self.list(name).first().copied().unwrap_or(0.0)
    }

    pub fn whole(&self, name: Name) -> usize {
        self.number(name) as usize
    }

    pub fn letter(&self, name: Name) -> u8 {
        self.number(name) as u8
    }

    pub fn vector(&self, name: Name) -> [f64; 3] {
        self.list(name).first_chunk().copied().unwrap_or_default()
    }

    /// The number of another node, or 0.
    pub fn link(&self, name: Name) -> u32 {
        self.number(name) as u32
    }

    pub fn follow(&self, name: Name) -> Option<Node<'a>> {
        self.nodes.get(self.link(name))
    }

    /// A node whose number is in a list of this one.
    pub fn other(&self, index: u32) -> Option<Node<'a>> {
        self.nodes.get(index)
    }

    /// Follows a link to a node of a certain type.
    pub fn follow_to(&self, name: Name, kind: u16) -> Option<Node<'a>> {
        self.follow(name).filter(|node| node.kind() == kind)
    }
}

impl Nodes {
    pub fn get(&self, index: u32) -> Option<Node<'_>> {
        let record = self.by_index.get(index as usize)?;
        self.records.get(*record as usize).map(|record| self.node(record))
    }

    fn node(&self, record: &Record) -> Node<'_> {
        let values = &self.values[record.start as usize..][..record.count as usize];
        Node { nodes: self, layout: &self.layouts[record.layout as usize], values, index: record.index }
    }

    /// One more than the highest number of a node.
    pub fn end(&self) -> usize {
        self.by_index.len()
    }

    /// The nodes of a type in the order of the file.
    pub fn of(&self, kind: u16) -> impl Iterator<Item = Node<'_>> {
        self.records.iter().filter(move |record| self.layouts[record.layout as usize].kind == kind).map(|record| self.node(record))
    }

    /// Reads a file or a part of one, with or without the lines about its
    /// origin that files start with.
    pub fn read(data: &[u8]) -> Result<Self, Fault> {
        let data = body(data);
        if data.starts_with(b"PS") {
            return Self::pick(|| Binary::new(data, 2, false));
        }
        if data.starts_with(b"B") {
            // The number order of the computer that wrote it.
            return Self::pick(|| Binary::new(data, 1, true)).or_else(|_| Self::pick(|| Binary::new(data, 1, false)));
        }
        let text = data.strip_prefix(b"T").ok_or(Fault::NotParasolid)?;
        match Self::pick(|| Text::new(text, false)) {
            Ok(nodes) if nodes.is_whole => Ok(nodes),
            other => match Self::pick(|| Text::new(text, true)) {
                Ok(nodes) if nodes.is_whole || other.is_err() => Ok(nodes),
                _ => other,
            },
        }
    }

    /// Reads with the schema the data names. Not all of them are published,
    /// so if one does not fit, others that are close are tried.
    fn pick<S: Source>(start: impl Fn() -> S) -> Result<Self, Fault> {
        let mut source = start();
        let header = Header::read(&mut source).ok_or(Fault::NotParasolid)?;
        let mut best = Self::all(&mut source, header.schema, header.is_embedded);
        if !best.is_whole && !header.is_embedded {
            // Some writers state the differences without naming the base schema.
            let mut source = start();
            Header::read(&mut source).ok_or(Fault::NotParasolid)?;
            let stated = Self::all(&mut source, BASE, true);
            if stated.is_whole {
                return Ok(stated);
            }
            for schema in [BASE, 20_000, 25_001, 26_105, 30_000, 30_100, 11_004, 10_004, 16_100, 7_007] {
                let mut source = start();
                Header::read(&mut source).ok_or(Fault::NotParasolid)?;
                let other = Self::all(&mut source, schema, false);
                if other.is_whole || other.records.len() > best.records.len() {
                    best = other;
                }
                if best.is_whole {
                    break;
                }
            }
        }
        if best.is_whole || best.of(kind::BODY).next().is_some() { Ok(best) } else { Err(Fault::Damaged) }
    }

    fn all(source: &mut impl Source, schema: u32, is_embedded: bool) -> Self {
        let mut nodes = Self { schema, ..Self::default() };
        nodes.values.reserve(source.left() / 4);
        let mut known: Vec<Option<(u16, bool)>> = Vec::new();
        let mut scratch = Vec::new();
        nodes.is_whole = nodes.read_all(source, is_embedded, &mut known, &mut scratch).is_some();
        nodes.values.shrink_to_fit();
        nodes
    }

    fn read_all(
        &mut self,
        source: &mut impl Source,
        is_embedded: bool,
        known: &mut Vec<Option<(u16, bool)>>,
        scratch: &mut Vec<f64>,
    ) -> Option<()> {
        const MOST_KINDS: usize = 4096;
        /// Numbers of nodes may have gaps, but a file is not much smaller
        /// than its highest one.
        const MOST_GAP: usize = 1 << 16;
        loop {
            let kind = source.short().and_then(|k| u16::try_from(k).ok())?;
            if kind == kind::END {
                return Some(());
            }
            let slot = usize::from(kind);
            if slot >= known.len() {
                known.resize((slot < MOST_KINDS).then_some(slot + 1)?, None);
            }
            if known[slot].is_none() {
                let fields = if is_embedded { stated_fields(source, kind, self.schema)? } else { layout::fields(kind, self.schema)? };
                known[slot] = Some((u16::try_from(self.layouts.len()).ok()?, kind::USED.contains(&kind)));
                self.layouts.push(Layout::new(kind, fields));
            }
            let (layout, is_used) = known[slot]?;
            let layout_data = self.layouts.get(usize::from(layout))?;
            let count = if layout_data.is_stated { u32::try_from(source.integer()?).ok()? } else { 0 };
            if count as usize > source.left() {
                return None;
            }
            let index = source.link()?;
            let out = if is_used { &mut self.values } else { &mut *scratch };
            let start = if is_used { out.len() } else { 0 };
            out.truncate(start);
            for field in &layout_data.fields {
                values(source, field, count, out)?;
            }
            if !is_used || index == 0 {
                continue;
            }
            let slot = index as usize;
            if slot >= self.by_index.len() {
                (slot < self.by_index.len() * 2 + source.left() + MOST_GAP).then_some(())?;
                self.by_index.resize(slot + 1, u32::MAX);
            }
            self.by_index[slot] = u32::try_from(self.records.len()).ok()?;
            let (end, start) = (u32::try_from(self.values.len()).ok()?, u32::try_from(start).ok()?);
            self.records.push(Record { index, layout, start, count: end - start });
        }
    }
}

/// The data after the lines at the start of a file.
fn body(data: &[u8]) -> &[u8] {
    const LAST_LINE: &[u8] = b"**END_OF_HEADER";
    const LONGEST: usize = 1 << 16;
    let top = &data[..data.len().min(LONGEST)];
    let last = top.windows(LAST_LINE.len()).position(|bytes| bytes == LAST_LINE);
    let after = last.and_then(|at| Some(at + top[at..].iter().position(|byte| *byte == b'\n')? + 1));
    data[after.unwrap_or(0)..].trim_ascii_start()
}

struct Header {
    schema: u32,
    is_embedded: bool,
}

impl Header {
    fn read(source: &mut impl Source) -> Option<Self> {
        source.title()?;
        let name = source.title()?;
        // `SCH_<version>_<schema>`, with the base schema after it if the file
        // has the differences to that one.
        let name = name.to_ascii_uppercase();
        let mut parts = name.strip_prefix("SCH_")?.rsplit('_');
        let schema = parts.next()?.parse().ok()?;
        let is_embedded = parts.count() > 1;
        if is_embedded {
            source.short()?;
        }
        // Data of the program that wrote the file at each node; never used.
        (source.integer()? == 0).then_some(Self { schema, is_embedded })
    }
}

/// The fields of a type of node as the file states them.
fn stated_fields(source: &mut impl Source, kind: u16, schema: u32) -> Option<Vec<Field>> {
    const AS_IN_BASE: u32 = 255;
    let count = source.byte()?;
    let base = layout::fields(kind, schema);
    let Some(base) = base else {
        // Its name and what it is for.
        source.name()?;
        source.name()?;
        return (0..count).map(|_| stated_field(source)).collect();
    };
    if count == AS_IN_BASE {
        return Some(base);
    }
    let mut fields = Vec::new();
    let mut base = base.into_iter();
    loop {
        match source.letter()? {
            b'C' => fields.push(base.next()?),
            b'D' => drop(base.next()?),
            b'I' | b'A' => fields.push(stated_field(source)?),
            b'Z' => return (fields.len() == count as usize).then_some(fields),
            _ => return None,
        }
    }
}

fn stated_field(source: &mut impl Source) -> Option<Field> {
    let name = source.name()?.to_owned();
    let class = source.short()?;
    let count = source.link()?;
    let letter = if class == 0 { source.name()?.bytes().next() } else { Some(b'p') };
    let is_sent = count != 1 || source.flag()?;
    Some(layout::field(&name, letter, count, is_sent))
}

fn values(source: &mut impl Source, field: &Field, stated: u32, out: &mut Vec<f64>) -> Option<()> {
    let count = match field.count {
        Count::Fixed(count) => count,
        Count::Stated => stated,
        Count::Absent => return Some(()),
    };
    if count as usize > source.left() {
        return None;
    }
    let value = field.value?;
    for _ in 0..count {
        let number = match value {
            Value::Reals(count) => {
                source.reals(count, out)?;
                continue;
            }
            Value::Byte => source.byte()?.into(),
            Value::Letter if count > 1 => source.next_letter()?.into(),
            Value::Letter => source.letter()?.into(),
            Value::Flag => source.flag()?.into(),
            Value::Short => source.short()?.into(),
            Value::Integer => source.integer()?.into(),
            Value::Link => source.link()?.into(),
            Value::Real => source.real()?,
        };
        out.push(number);
    }
    Some(())
}
