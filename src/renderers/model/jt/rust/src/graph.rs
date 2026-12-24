//! The logical scene graph: what the parts are, where they are placed and how
//! they look. The shapes themselves are in segments of their own.

use std::collections::HashMap;

use uniview_model::{Placement, IDENTITY};

use crate::bytes::{Fault, Guid, Reader, Result};
use crate::file::{next_element, Element};
use crate::packet::{self, Generation};

const BAD_GRAPH: Fault = "its scene graph is damaged";

/// Most object types differ only in their first four bytes.
const COMMON: [u8; 12] = [0xc8, 0x2a, 0xd1, 0x11, 0x9b, 0x6b, 0x00, 0x80, 0xc7, 0xbb, 0x59, 0x97];
const PART: [u8; 12] = [0xfb, 0x38, 0xd1, 0x11, 0xa5, 0x06, 0x00, 0x60, 0x97, 0xbd, 0xc6, 0xe1];
const LATE_LOADED: [u8; 12] = [0xbd, 0xfb, 0xd1, 0x11, 0xa3, 0xa7, 0x00, 0xaa, 0x00, 0xd1, 0x09, 0x54];
const PRIMITIVES: [u8; 12] = [0xd9, 0x1a, 0xd3, 0x11, 0x9d, 0xaf, 0x00, 0xa0, 0xc9, 0xc7, 0xdd, 0xc2];
const POINTS: [u8; 12] = [0x10, 0x00, 0x18, 0x08, 0x19, 0x98, 0x08, 0x00, 0x09, 0x83, 0x5d, 0x5a];
const SABOT: Guid = [0xd3, 0x3d, 0x60, 0x96, 0x0f, 0x5a, 0xf5, 0x40, 0x97, 0xcb, 0x1e, 0x96, 0x47, 0xcb, 0xd3, 0x7e];

/// The first four bytes of a type as a number, and the others.
pub fn split(kind: &Guid) -> (u32, &[u8]) {
    (u32::from_le_bytes([kind[0], kind[1], kind[2], kind[3]]), &kind[4..])
}

pub fn is_common(tail: &[u8]) -> bool {
    tail == COMMON
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// The root, or a part kept in a file of its own.
    Partition,
    /// A part or an assembly.
    Part,
    Instance,
    Group,
    /// Children are the same shape, the finest first.
    Levels,
    Shape,
    Points,
}

pub struct Node {
    pub kind: Kind,
    pub hidden: bool,
    /// Indices into [`Graph::attributes`].
    pub attributes: Vec<u32>,
    /// Indices into [`Graph::nodes`].
    pub children: Vec<u32>,
    /// File name of a partition.
    pub file: String,
    pub name: Option<String>,
    /// Millimetres per unit.
    pub unit: Option<f64>,
    /// Segment with the triangles.
    pub shape: Option<Guid>,
    /// Of a shape, before it is placed.
    pub extent: Option<Extent>,
    /// A shape of lines only.
    pub is_lines: bool,
    /// Whether there is an exact shape.
    pub exact: bool,
}

/// The box around a shape, and the area of its triangles.
#[derive(Debug, Clone, Copy)]
pub struct Extent {
    pub low: [f32; 3],
    pub high: [f32; 3],
    pub area: f32,
}

#[derive(Debug, Clone, Default)]
pub struct Material {
    /// Not stated when the attribute leaves the colour as it is.
    pub color: Option<[u8; 4]>,
    /// The material's colour holds over the colours of the vertices.
    pub over_vertices: bool,
    /// Materials further down the graph do not count...
    pub is_final: bool,
    /// ...except these.
    pub force: bool,
    /// Which of the palette's entries this one belongs to, or -1.
    pub palette: i32,
}

pub enum Attribute {
    Transform(Placement),
    Material(Material),
    /// For every face of a shape the palette entry it uses.
    PaletteMap(Vec<i32>),
    Other,
}

#[derive(Default)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub attributes: Vec<Attribute>,
    pub root: u32,
}

impl Graph {
    pub fn read(data: &[u8], generation: Generation) -> Result<Self> {
        let mut reader = Reader::new(data);
        let mut graph = Self::default();
        // By object number: the index of a node or of an attribute.
        let mut nodes = HashMap::new();
        let mut attributes = HashMap::new();
        while let Some(mut element) = next_element(&mut reader)? {
            let mut id = element.data.i32()?;
            if element.kind == SABOT {
                // JT 10.6 wraps the attributes that older readers do not know.
                // The graph refers to what is inside.
                element.kind = element.data.array()?;
                element.data.u8()?;
                id = element.data.i32()?;
            }
            if let Some(node) = read_node(&element, generation)? {
                nodes.insert(id, graph.nodes.len() as u32);
                graph.nodes.push(node);
            } else {
                attributes.insert(id, graph.attributes.len() as u32);
                // An odd attribute is not worth losing the model for.
                graph.attributes.push(read_attribute(element, generation).unwrap_or(Attribute::Other));
            }
        }
        for node in &mut graph.nodes {
            node.children.retain_mut(|id| nodes.get(&(*id as i32)).is_some_and(|index| { *id = *index; true }));
            node.attributes.retain_mut(|id| attributes.get(&(*id as i32)).is_some_and(|index| { *id = *index; true }));
        }
        graph.root = graph.nodes.iter().position(|n| n.kind == Kind::Partition).ok_or(BAD_GRAPH)? as u32;
        graph.read_properties(&mut reader, generation, &nodes)?;
        Ok(graph)
    }

    fn read_properties(&mut self, reader: &mut Reader, generation: Generation, nodes: &HashMap<i32, u32>) -> Result<()> {
        let mut atoms = HashMap::new();
        while let Some(mut element) = next_element(reader)? {
            let id = element.data.i32()?;
            if let Some(atom) = Atom::of(&element) {
                atoms.insert(id, (atom, element.data));
            }
        }
        let text = |id: i32| match atoms.get(&id) {
            Some((Atom::Text, data)) => read_text(data.clone(), generation).ok(),
            _ => None,
        };
        let mut keys: HashMap<i32, Key> = HashMap::new();
        reader.u16()?;
        for _ in 0..reader.count(8)? {
            let mut node = nodes.get(&reader.i32()?).map(|index| &mut self.nodes[*index as usize]);
            loop {
                let key = reader.i32()?;
                if key == 0 {
                    break;
                }
                let value = reader.i32()?;
                let Some(node) = &mut node else { continue };
                match keys.entry(key).or_insert_with(|| Key::of(text(key).as_deref())) {
                    Key::Name => node.name = text(value).map(|t| clean_name(&t)).filter(|t| !t.is_empty()).or(node.name.take()),
                    Key::Unit => node.unit = text(value).and_then(|t| millimetres(&t)),
                    Key::Shape => {
                        if let Some((Atom::LateLoaded, data)) = atoms.get(&value) {
                            node.shape = Some(read_segment(data.clone(), generation)?);
                        }
                    }
                    Key::Exact => node.exact = true,
                    Key::Other => {}
                }
            }
        }
        Ok(())
    }
}

/// "Gear.part;0;0:" is the part Gear, its version and instance number.
fn clean_name(name: &str) -> String {
    let name = name.rsplitn(3, ';').nth(2).unwrap_or(name).trim();
    let bare = name.strip_suffix(".part").or(name.strip_suffix(".asm")).filter(|n| !n.is_empty());
    bare.unwrap_or(name).to_owned()
}

fn millimetres(unit: &str) -> Option<f64> {
    Some(match unit.to_ascii_lowercase().as_str() {
        "micrometers" => 0.001,
        "millimeters" => 1.0,
        "centimeters" => 10.0,
        "decimeters" => 100.0,
        "meters" => 1000.0,
        "kilometers" => 1e6,
        "mils" => 0.0254,
        "inches" => 25.4,
        "feet" => 304.8,
        "yards" => 914.4,
        "miles" => 1_609_344.0,
        _ => return None,
    })
}

enum Key {
    Name,
    Unit,
    Shape,
    Exact,
    Other,
}

impl Key {
    fn of(name: Option<&str>) -> Self {
        match name {
            Some("JT_PROP_NAME") => Self::Name,
            Some("JT_PROP_MEASUREMENT_UNITS") => Self::Unit,
            Some("JT_LLPROP_SHAPEIMPL") => Self::Shape,
            Some("JT_LLPROP_XTBREP" | "JT_LLPROP_MULTIXTBREP" | "JT_LLPROP_BREP" | "JT_LLPROP_LWPAREP" | "JT_LLPROP_STTBREP") => Self::Exact,
            _ => Self::Other,
        }
    }
}

enum Atom {
    Text,
    LateLoaded,
}

impl Atom {
    fn of(element: &Element) -> Option<Self> {
        match split(&element.kind) {
            (0x10dd_106e, tail) if tail == COMMON => Some(Self::Text),
            (0xe0b0_5be5, tail) if tail == LATE_LOADED => Some(Self::LateLoaded),
            _ => None,
        }
    }
}

/// Versions 9 and 10 put a version number before every group of fields.
fn local_version(reader: &mut Reader, generation: Generation) -> Result<u16> {
    match generation {
        Generation::V8 => Ok(0),
        Generation::V9 => reader.u16(),
        Generation::V10 => reader.u8().map(u16::from),
    }
}

fn skip_atom(reader: &mut Reader, generation: Generation) -> Result<()> {
    local_version(reader, generation)?;
    reader.u32()?;
    local_version(reader, generation)?;
    Ok(())
}

fn read_text(mut data: Reader, generation: Generation) -> Result<String> {
    skip_atom(&mut data, generation)?;
    data.string()
}

fn read_segment(mut data: Reader, generation: Generation) -> Result<Guid> {
    skip_atom(&mut data, generation)?;
    data.array()
}

fn ids(reader: &mut Reader) -> Result<Vec<u32>> {
    Ok(reader.words()?.into_iter().map(|id| id as u32).collect())
}

/// A node, or `None` when the element is something else.
fn read_node(element: &Element, generation: Generation) -> Result<Option<Node>> {
    let kind = match split(&element.kind) {
        (0x10dd_103e, tail) if tail == COMMON => Kind::Partition,
        (0x10dd_102a, tail) if tail == COMMON => Kind::Instance,
        (0x10dd_101b | 0x10dd_10f3, tail) if tail == COMMON => Kind::Group,
        (0x10dd_102c | 0x10dd_104c, tail) if tail == COMMON => Kind::Levels,
        (0x10dd_1059 | 0x10dd_107f | 0x10dd_1077 | 0x10dd_1046 | 0x10dd_1048, tail) if tail == COMMON => Kind::Shape,
        (0xce35_7244 | 0xce35_7245, tail) if tail == PART => Kind::Part,
        (0xe403_73c1, tail) if tail == PRIMITIVES => Kind::Shape,
        (0x9813_4716, tail) if tail == POINTS => Kind::Points,
        _ => return Ok(None),
    };
    let mut reader = element.data.clone();
    local_version(&mut reader, generation)?;
    const IGNORE: u32 = 1;
    let hidden = reader.u32()? & IGNORE != 0;
    let attributes = ids(&mut reader)?;
    let mut file = String::new();
    let children = match kind {
        Kind::Shape | Kind::Points => Vec::new(),
        Kind::Instance => {
            local_version(&mut reader, generation)?;
            vec![reader.u32()?]
        }
        _ => {
            local_version(&mut reader, generation)?;
            ids(&mut reader)?
        }
    };
    if kind == Kind::Partition {
        if generation == Generation::V10 {
            reader.u8()?;
        }
        reader.u32()?;
        file = reader.string()?;
    }
    let extent = if kind == Kind::Shape { read_extent(&mut reader, generation).ok() } else { None };
    let is_lines = split(&element.kind).0 == 0x10dd_1046;
    let mut node = Node { kind, hidden, attributes, children, file, name: None, unit: None, shape: None, extent, is_lines, exact: false };
    if split(&element.kind).0 == 0x10dd_10f3 {
        // A switch shows one of its children, or none.
        local_version(&mut reader, generation)?;
        let chosen = usize::try_from(reader.i32()?).ok().and_then(|i| node.children.get(i).copied());
        node.children = chosen.into_iter().collect();
    }
    Ok(Some(node))
}

/// The box and the area of a shape.
fn read_extent(reader: &mut Reader, generation: Generation) -> Result<Extent> {
    local_version(reader, generation)?;
    if generation != Generation::V10 {
        reader.floats::<6>()?; // another box, of no use since version 9
    }
    Ok(Extent { low: reader.floats()?, high: reader.floats()?, area: reader.f32()? })
}

fn read_attribute(element: Element, generation: Generation) -> Result<Attribute> {
    let (first, tail) = split(&element.kind);
    if tail != COMMON || ![0x10dd_1083, 0x10dd_1030, 0x10dd_1106].contains(&first) {
        return Ok(Attribute::Other);
    }
    const FINAL: u8 = 1;
    const FORCE: u8 = 2;
    const IGNORE: u8 = 4;
    let mut reader = element.data;
    let version = local_version(&mut reader, generation)?;
    let state = reader.u8()?;
    let inhibited = reader.u32()?;
    let finals = if generation == Generation::V10 { reader.u32()? } else { 0 };
    if state & IGNORE != 0 {
        return Ok(Attribute::Other);
    }
    // The palette entry is the last field of the element.
    let palette = match reader.rest().last_chunk::<4>() {
        Some(bytes) if generation == Generation::V10 && version >= 2 => i32::from_le_bytes(*bytes),
        _ => -1,
    };
    let diffuse = if generation == Generation::V10 { 1 << 6 } else { 1 << 1 };
    match first {
        0x10dd_1083 if palette == -1 => {
            local_version(&mut reader, generation)?;
            read_transform(&mut reader).map(Attribute::Transform)
        }
        0x10dd_1030 => {
            let mut material = read_material(&mut reader, generation)?;
            if inhibited & diffuse != 0 {
                material.color = None;
            }
            material.is_final = if generation == Generation::V10 { finals & diffuse != 0 } else { state & FINAL != 0 };
            material.force = state & FORCE != 0;
            material.palette = palette;
            Ok(Attribute::Material(material))
        }
        0x10dd_1106 if generation == Generation::V10 => {
            reader.u8()?;
            packet::read_in_attribute(&mut reader).map(Attribute::PaletteMap)
        }
        _ => Ok(Attribute::Other),
    }
}

fn read_transform(reader: &mut Reader) -> Result<Placement> {
    let mask = reader.u16()?;
    // Older files hold 32-bit numbers, though some of version 9 do not.
    let wide = reader.left() >= 8 * mask.count_ones() as usize;
    let mut matrix = [[0.0; 4]; 4];
    for i in 0..16 {
        matrix[i / 4][i % 4] = match mask >> (15 - i) & 1 {
            0 => f64::from(u8::from(i % 5 == 0)),
            _ if wide => reader.f64()?,
            _ => f64::from(reader.f32()?),
        };
    }
    // JT multiplies rows with the matrix, and this scene columns. The last
    // element is no divisor: files that scale by 25.4 may have it there too.
    let mut placement = IDENTITY;
    for (row, target) in placement.iter_mut().enumerate() {
        for (column, value) in target.iter_mut().enumerate() {
            *value = matrix[column][row];
        }
    }
    if placement.iter().flatten().all(|v| v.is_finite()) { Ok(placement) } else { Err(BAD_GRAPH) }
}

fn read_material(reader: &mut Reader, generation: Generation) -> Result<Material> {
    const BLENDING: u16 = 0x10;
    const OVER_VERTICES: u16 = 0x20;
    local_version(reader, generation)?;
    let flags = reader.u16()?;
    // Version 8 stores a grey ambient colour as one number.
    if generation == Generation::V8 && flags & 3 == 3 {
        reader.f32()?;
    } else {
        reader.floats::<4>()?;
    }
    let mut color = reader.floats::<4>()?;
    if flags & BLENDING == 0 {
        color[3] = 1.0;
    }
    Ok(Material { color: Some(color.map(level)), over_vertices: flags & OVER_VERTICES != 0, ..Material::default() })
}

/// 0 to 1 as 0 to 255.
pub fn level(value: f32) -> u8 {
    (value * 255.0 + 0.5) as u8
}
