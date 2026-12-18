//! What a 3dm file says about its objects: their names, colours, layers and
//! blocks. The shapes themselves are left unread.

use std::collections::HashMap;

use crate::archive::{Object, Reader, Uuid, CLASS, MAGIC};

pub const PROPERTIES: u32 = 0x1000_0014;
pub const WRITER: u32 = 0xa000_0026;
pub const SETTINGS: u32 = 0x1000_0015;
pub const UNITS: u32 = 0x2000_8031;
const LAYERS: u32 = 0x1000_0011;
const LAYER: u32 = 0x2000_8050;
const BLOCKS: u32 = 0x1000_0021;
const BLOCK: u32 = 0x2000_8076;
pub const OBJECTS: u32 = 0x1000_0013;
pub const OBJECT: u32 = 0x2000_8070;
pub const OBJECT_KIND: u32 = 0x8200_0071;
const OBJECT_ATTRIBUTES: u32 = 0x0200_8072;

const MODE_HIDDEN: u8 = 1;
const MODE_IN_BLOCK: u8 = 3;

#[derive(Default)]
pub struct Document<'a> {
    pub archive: u32,
    /// Version of the program library that wrote the file.
    pub writer: i64,
    /// Millimetres per unit.
    pub scale: f64,
    pub tolerance: f64,
    pub layers: HashMap<i32, Layer>,
    pub blocks: HashMap<Uuid, Block>,
    pub records: Vec<Record<'a>>,
}

#[derive(Default)]
pub struct Layer {
    pub color: [u8; 4],
    visible: bool,
    id: Uuid,
    parent: Uuid,
}

#[derive(Default)]
pub struct Block {
    pub name: String,
    pub members: Vec<Uuid>,
    /// File the block is stored in.
    pub file: Option<String>,
}

/// One object of the file.
pub struct Record<'a> {
    /// What Rhino calls the object's type, one bit each.
    pub kind: u32,
    pub object: Object<'a>,
    /// The chunk the object is in.
    pub chunk: &'a [u8],
    pub attributes: Attributes,
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum ColorSource {
    #[default]
    Layer,
    Object,
    Material,
    Block,
}

#[derive(Default)]
pub struct Attributes {
    pub id: Uuid,
    pub name: String,
    pub layer: i32,
    pub color: [u8; 4],
    pub color_source: ColorSource,
    pub visible: bool,
    /// Part of a block, shown only where the block is placed.
    pub in_block: bool,
    /// On a printed sheet and not in the model.
    pub on_sheet: bool,
}

impl<'a> Document<'a> {
    /// Reads every file but those of Rhino 1, which have no tables.
    pub fn read(bytes: &'a [u8]) -> Option<Self> {
        let archive: u32 = std::str::from_utf8(bytes.strip_prefix(MAGIC)?.get(..8)?).ok()?.trim().parse().ok()?;
        if archive < 2 {
            return None;
        }
        let wide = archive >= 50;
        let mut document = Self { archive, scale: 1.0, tolerance: 0.01, ..Self::default() };
        let mut objects = None;
        for table in Reader::new(&bytes[32..], wide).chunks() {
            let records = table.body.chunks();
            match table.code {
                PROPERTIES => {
                    document.writer = records.filter(|r| r.code == WRITER).last().map_or(0, |r| r.value);
                }
                SETTINGS => {
                    for record in records.filter(|r| r.code == UNITS) {
                        document.units(record.body);
                    }
                }
                LAYERS => {
                    for mut record in records.filter(|r| r.code == LAYER) {
                        if let Some((index, layer)) = record.body.object().flatten().and_then(|o| read_layer(o.data)) {
                            document.layers.entry(index).or_insert(layer);
                        }
                    }
                }
                BLOCKS => {
                    for mut record in records.filter(|r| r.code == BLOCK) {
                        if let Some((id, block)) = record.body.object().flatten().and_then(|o| read_block(o.data)) {
                            document.blocks.entry(id).or_insert(block);
                        }
                    }
                }
                OBJECTS => objects = Some(table.body),
                _ => {}
            }
        }
        document.hide_layers();
        for record in objects?.chunks().filter(|r| r.code == OBJECT) {
            document.records.extend(read_record(record.body, wide));
        }
        Some(document)
    }

    fn units(&mut self, mut data: Reader) -> Option<()> {
        let version = data.i32()?;
        let unit = data.i32()?;
        self.tolerance = data.f64().filter(|t| *t > 0.0).unwrap_or(self.tolerance);
        data.skip(16)?;
        // A file without a unit is taken as millimetres.
        self.scale = millimetres(unit).unwrap_or(1.0);
        if unit == 11 && version >= 102 {
            data.skip(8)?;
            self.scale = data.f64().filter(|meters| *meters > 0.0)? * 1000.0;
        }
        Some(())
    }

    /// Hides the layers below a hidden one.
    fn hide_layers(&mut self) {
        /// More levels than anybody stacks.
        const LEVELS: usize = 64;
        let above: HashMap<_, _> = self.layers.values().map(|l| (l.id, (l.visible, l.parent))).collect();
        for layer in self.layers.values_mut() {
            let mut parent = layer.parent;
            for _ in 0..LEVELS {
                let Some((visible, next)) = above.get(&parent).filter(|_| parent != Uuid::default()) else { break };
                layer.visible &= visible;
                parent = *next;
            }
        }
    }

    /// Whether the file shows the object.
    pub fn visible(&self, attributes: &Attributes) -> bool {
        attributes.visible && self.layers.get(&attributes.layer).is_none_or(|l| l.visible)
    }

    /// The object's colour, or that of the block it is placed in.
    pub fn color(&self, attributes: &Attributes, block: Option<[u8; 4]>) -> Option<[u8; 4]> {
        let color = match attributes.color_source {
            ColorSource::Object => attributes.color,
            ColorSource::Block if attributes.in_block => return block,
            ColorSource::Layer | ColorSource::Block => self.layers.get(&attributes.layer)?.color,
            ColorSource::Material => return None,
        };
        opaque(color)
    }
}

/// Rhino stores how transparent a colour is, the viewer how opaque. Black is
/// Rhino's colour for lines on a layer nobody gave a colour. A solid in it
/// would be a dark blot without any shape.
pub fn opaque([r, g, b, transparency]: [u8; 4]) -> Option<[u8; 4]> {
    // An alpha of 0 means "no colour" to the viewer.
    ([r, g, b] != [0; 3]).then_some([r, g, b, (255 - transparency).max(1)])
}

pub fn millimetres(unit: i32) -> Option<f64> {
    Some(match unit {
        1 => 1e-3,
        2 => 1.0,
        3 => 10.0,
        4 => 1e3,
        5 => 1e6,
        6 => 25.4e-6,
        7 => 25.4e-3,
        8 => 25.4,
        9 => 304.8,
        10 => 1_609_344.0,
        12 => 1e-7,
        13 => 1e-6,
        14 => 100.0,
        15 => 1e4,
        16 => 1e5,
        17 => 1e9,
        18 => 1e12,
        19 => 914.4,
        20 => 25.4 / 72.0,
        21 => 25.4 / 6.0,
        22 => 1_852_000.0,
        _ => return None,
    })
}

fn color(data: &mut Reader) -> Option<[u8; 4]> {
    data.bytes(4)?.try_into().ok()
}

/// A layer and the number that objects know it by.
fn read_layer(mut data: Reader) -> Option<(i32, Layer)> {
    let minor = data.u8()? & 15;
    // Rhino 2 tells here whether the layer is hidden, locked or neither.
    let hidden = data.i32()? == 1;
    let index = data.i32()?;
    data.skip(12)?;
    let mut layer = Layer { color: color(&mut data)?, visible: !hidden, ..Layer::default() };
    data.skip(20)?;
    data.string()?;
    // What an older version left out keeps its default.
    let mut rest = || {
        if minor >= 1 {
            layer.visible = data.u8()? != 0;
        }
        if minor >= 6 {
            data.skip(4 + 12 + 1)?; // line type, plot colour and width, lock
            layer.id = data.uuid()?;
            layer.parent = data.uuid()?;
        }
        Some(())
    };
    rest();
    Some((index, layer))
}

/// A block and its id.
fn read_block(mut data: Reader) -> Option<(Uuid, Block)> {
    let mut block = Block::default();
    let mut older = data;
    if older.u8()? >> 4 == 1 {
        let id = older.uuid()?;
        block.members = members(&mut older)?;
        block.name = older.string()?;
        for _ in 0..3 {
            older.string()?;
        }
        older.skip(48)?;
        if matches!(older.u32()?, 2 | 3) {
            block.file = older.string();
        }
        return Some((id, block));
    }
    let (_, mut data) = data.versioned()?;
    let (_, mut about) = data.versioned()?;
    // Each field of these comes behind a byte that says whether it is there.
    let mut given = |size: usize| (about.u8()? == 1).then(|| about.bytes(size)).or(Some(Some(&[][..])))?;
    given(12)?; // serial numbers
    let id = given(16)?.try_into().ok()?;
    given(4)?; // kind of table entry
    given(4)?; // number in the table
    if about.u8()? == 1 {
        block.name = about.string()?;
    }
    data.skip(4)?;
    data.chunk()?; // units
    for _ in 0..3 {
        data.string()?;
    }
    data.skip(48)?;
    if data.u8()? != 0 {
        block.members = members(&mut data)?;
    }
    if data.u8().is_some_and(|linked| linked != 0) {
        block.file = data.versioned().and_then(|(_, mut link)| link.versioned()?.1.string());
    }
    Some((id, block))
}

fn members(data: &mut Reader) -> Option<Vec<Uuid>> {
    let count = data.count(16)?;
    (0..count).map(|_| data.uuid()).collect()
}

fn read_record(body: Reader, wide: bool) -> Option<Record> {
    let (mut kind, mut object, mut attributes) = (0, None, None);
    for part in body.chunks() {
        match part.code {
            OBJECT_KIND => kind = part.value as u32,
            CLASS => {
                object = Some((Reader::new(part.bytes, wide).object()??, part.bytes));
            }
            OBJECT_ATTRIBUTES => {
                attributes = read_attributes(part.body);
                break;
            }
            _ => {}
        }
    }
    let (object, chunk) = object?;
    let attributes = attributes.unwrap_or(Attributes { visible: true, ..Attributes::default() });
    Some(Record { kind, object, chunk, attributes })
}

fn read_attributes(mut data: Reader) -> Option<Attributes> {
    let version = data.u8()?;
    let mut attributes = Attributes { id: data.uuid()?, layer: data.i32()?, visible: true, ..Attributes::default() };
    if version >> 4 == 1 {
        fixed_attributes(&mut data, version & 15, &mut attributes);
    } else {
        tagged_attributes(&mut data, &mut attributes);
    }
    Some(attributes)
}

/// Up to Rhino 4. Fields from the first missing one on keep their defaults.
fn fixed_attributes(data: &mut Reader, minor: u8, to: &mut Attributes) -> Option<()> {
    data.skip(4)?;
    to.color = color(data)?;
    data.skip(24)?;
    to.mode(data.u8()?);
    to.color_source = color_source(data.u8()?);
    data.skip(2)?;
    to.name = data.string()?;
    data.string()?;
    if minor >= 2 {
        let groups = data.count(4)?;
        data.skip(groups * 4)?;
        to.visible &= data.u8()? != 0;
    }
    if minor >= 6 {
        let materials = data.count(32)?;
        data.skip(materials * 32 + 4 + 1 + 4 + 1 + 8 + 4)?; // how it is plotted, line type
        to.on_sheet = data.u8()? == 1;
    }
    Some(())
}

/// From Rhino 5 on: fields that differ from the default, each behind its number.
fn tagged_attributes(data: &mut Reader, to: &mut Attributes) -> Option<()> {
    loop {
        match data.u8()? {
            1 => to.name = data.string()?,
            2 => drop(data.string()?),
            3 | 4 | 10 => data.skip(4)?,
            5 => drop(data.chunk()?),
            6 => to.color = color(data)?,
            7 => data.skip(4)?,
            8 => data.skip(8)?,
            9 | 14..=17 => data.skip(1)?,
            11 => to.visible &= data.u8()? != 0,
            12 => to.mode(data.u8()?),
            13 => to.color_source = color_source(data.u8()?),
            18 => {
                let groups = data.count(4)?;
                data.skip(groups * 4)?;
            }
            19 => to.on_sheet = data.u8()? == 1,
            // Fields that follow say nothing that is shown.
            _ => return Some(()),
        }
    }
}

impl Attributes {
    fn mode(&mut self, mode: u8) {
        self.visible &= mode & 15 != MODE_HIDDEN;
        self.in_block = mode & 15 == MODE_IN_BLOCK;
    }
}

fn color_source(value: u8) -> ColorSource {
    match value {
        1 => ColorSource::Object,
        2 => ColorSource::Material,
        3 => ColorSource::Block,
        _ => ColorSource::Layer,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{ints, text};

    #[test]
    fn knows_hidden_layers_of_old_files() {
        let layer = |mode: i32| {
            let data = [vec![0x10], ints(&[mode, 7, -1, -1, 0]), vec![64, 0, 0, 0], vec![0; 20], text("Curves")].concat();
            read_layer(Reader::new(&data, false)).map(|(index, layer)| (index, layer.visible))
        };
        assert_eq!([layer(0), layer(1), layer(2)], [Some((7, true)), Some((7, false)), Some((7, true))]);
    }
}
