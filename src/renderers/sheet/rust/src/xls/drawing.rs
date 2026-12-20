//! Shapes of `.xls`, which Office keeps in a tree of its own records
//! ([MS-ODRAW]). Here they are only found; `art` paints them.

use std::collections::HashMap;
use std::rc::Rc;

use uniview_drawing::data::Data;
use uniview_drawing::escher::{self, Props, Record};
use uniview_opc::relationships::is_safe_link;

use crate::bytes::{u32_at, utf16, Bytes};
use crate::drawing::{Anchor, Content, Corner, Drawing, Offset};
use crate::grid::Run;

/// Groups inside groups are followed this far.
const DEEPEST: u32 = 32;
/// More shapes in one sheet are left out.
const MOST: usize = 20_000;

const PAGE: u16 = 0xF002;
const GROUP: u16 = 0xF003;
const SHAPE: u16 = 0xF004;

/// The text of a shape, from its record `TxO`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ShapeText {
    pub text: String,
    /// 1 left, 2 in the middle, 3 right, 4 justified, 7 distributed.
    pub across: u8,
    /// 1 above, 2 in the middle, 3 below.
    pub down: u8,
    /// 1 letters below each other, 2 turned upwards, 3 turned downwards.
    pub turned: u16,
    pub runs: Vec<Run>,
}

/// What the record `Obj` says about a shape, and those that belong to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Object {
    pub kind: u16,
    pub id: u16,
    pub text: Option<Rc<ShapeText>>,
    /// Where its chart begins in the stream.
    pub chart: Option<usize>,
}

const CHART: u16 = 5;
const DROPDOWN: u16 = 0x14;
const NOTE: u16 = 0x19;

/// A shape or group that lies on the sheet itself.
#[derive(Clone, Debug, PartialEq)]
pub struct OldShape {
    /// Its record within a group that stands for the page.
    pub records: Vec<u8>,
    /// What the file says about the shapes, by their number.
    pub objects: Rc<HashMap<u32, Object>>,
}

/// A record with its head.
fn written(kind: u16, record: &Record, data: &[u8]) -> Vec<u8> {
    let first = record.instance << 4 | u16::from(record.version);
    [&first.to_le_bytes()[..], &kind.to_le_bytes(), &(data.len() as u32).to_le_bytes(), data].concat()
}

/// Call `found` for every shape, in their order.
fn each_shape<'a>(record: Record<'a>, depth: u32, found: &mut dyn FnMut(Record<'a>)) {
    match record.kind {
        SHAPE => found(record),
        PAGE | GROUP if depth < DEEPEST => record.children().for_each(|child| each_shape(child, depth + 1, found)),
        _ => {}
    }
}

fn number_of(shape: &Record) -> u32 {
    shape.child(0xF00A).map_or(0, |head| head.data.u32(0))
}

/// The shapes of a sheet. `data` is its drawing; `objects` are its records
/// `Obj`, one for each shape that Excel knows.
pub fn read(data: &[u8], objects: Vec<Object>, drawings: &mut Vec<Drawing>) {
    let Some(page) = escher::records(Data(data)).find(|record| record.kind == PAGE) else { return };
    let (mut known, mut objects) = (HashMap::new(), objects.into_iter());
    each_shape(page, 0, &mut |shape| {
        if shape.child(0xF011).is_some() {
            known.extend(objects.next().map(|object| (number_of(&shape), object)));
        }
    });
    let known = Rc::new(known);
    let Some(group) = page.child(GROUP) else { return };
    // The first one stands for the sheet.
    for record in group.children().skip(1) {
        let Some(shape) = (if record.kind == GROUP { record.child(SHAPE) } else { Some(record) }) else { continue };
        let Some(anchor) = shape.child(0xF010).and_then(|anchor| client_anchor(anchor.data.0)) else { continue };
        let kind = known.get(&number_of(&shape)).map_or(0, |object| object.kind);
        let mut props = Props::default();
        shape.children().filter(|part| matches!(part.kind, 0xF00B | 0xF121 | 0xF122)).for_each(|part| props.read(&part));
        let hidden = props.flag(0x3BF, 0x02).unwrap_or(false);
        // Dropdowns are the buttons of filters, which the page draws itself.
        if hidden || matches!(kind, DROPDOWN | NOTE) {
            continue;
        }
        if drawings.len() >= MOST {
            return;
        }
        // A chart without its part of the file is drawn as an empty frame.
        let chart = known.get(&number_of(&shape)).filter(|object| object.kind == CHART).and_then(|object| object.chart);
        if let Some(at) = chart {
            let alt = props.text(0x381).unwrap_or_default();
            drawings.push(Drawing { anchor, content: Content::OldChart(at), alt, link: None });
            continue;
        }
        let records = written(GROUP, &group, &[written(SHAPE, &shape, &[]), written(record.kind, &record, record.data.0)].concat());
        drawings.push(Drawing {
            anchor,
            content: Content::Old(Rc::new(OldShape { records, objects: known.clone() })),
            alt: props.text(0x381).unwrap_or_default(),
            link: props.data(0x382).and_then(|data| link(data.0)),
        });
    }
}

/// The address in the link of a shape.
pub fn link(data: &[u8]) -> Option<String> {
    let at = data.windows(4).position(|w| w == [0xE0, 0xC9, 0xEA, 0x79])? + 16;
    let length = u32_at(data, at) as usize;
    let address = utf16(data.get(at + 4..)?.get(..length)?);
    let address = address.split('\0').next()?.to_string();
    is_safe_link(&address).then_some(address)
}

fn client_anchor(data: &[u8]) -> Option<Anchor> {
    let mut b = Bytes(data);
    b.u16()?;
    let mut corner = || {
        let (col, x, row, y) = (b.u16()?, b.u16()?, b.u16()?, b.u16()?);
        let part = |n: u16, whole: f64| Offset::Part((f64::from(n) / whole).min(1.0));
        Some(Corner { col: col.into(), x: part(x, 1024.0), row: row.into(), y: part(y, 256.0) })
    };
    Some(Anchor::Between(corner()?, corner()?))
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn part(instance: u16, kind: u16, data: &[u8]) -> Vec<u8> {
        let container = if kind <= SHAPE { 0xF } else { 0 };
        let head = [(instance << 4 | container).to_le_bytes(), kind.to_le_bytes()].concat();
        [head, (data.len() as u32).to_le_bytes().to_vec(), data.to_vec()].concat()
    }

    /// A shape between two cells with a number, a kind and properties of four bytes.
    pub fn shape(id: u32, kind: u16, props: &[(u16, u32)]) -> Vec<u8> {
        let list: Vec<u8> = props.iter().flat_map(|(id, value)| [&id.to_le_bytes()[..], &value.to_le_bytes()].concat()).collect();
        let anchor: Vec<u8> = [0u16, 1, 512, 2, 128, 3, 0, 4, 0].iter().flat_map(|n| n.to_le_bytes()).collect();
        let head = part(kind, 0xF00A, &[id.to_le_bytes(), [0, 2, 0, 0]].concat());
        part(0, SHAPE, &[head, part(props.len() as u16, 0xF00B, &list), part(0, 0xF010, &anchor), part(0, 0xF011, &[])].concat())
    }

    pub fn page(shapes: &[Vec<u8>]) -> Vec<u8> {
        part(0, PAGE, &part(0, GROUP, &[part(0, SHAPE, &[]), shapes.concat()].concat()))
    }

    #[test]
    fn shapes_lie_where_they_are_anchored() {
        let hidden = shape(8, 1, &[(0x3BF, 0x0002_0002)]);
        let data = page(&[shape(5, 1, &[]), hidden, shape(6, 1, &[]), shape(7, 75, &[])]);
        let object = |kind| Object { kind, ..Object::default() };
        let mut drawings = Vec::new();
        read(&data, [2, 2, NOTE, 8].map(object).to_vec(), &mut drawings);
        assert_eq!(drawings.len(), 2, "notes and hidden shapes are left out");
        let from = Corner { col: 1, x: Offset::Part(0.5), row: 2, y: Offset::Part(0.5) };
        assert!(matches!(drawings[0].anchor, Anchor::Between(corner, _) if corner == from));
        let Content::Old(old) = &drawings[1].content else { panic!() };
        assert_eq!(old.objects[&7].kind, 8);
        let again = escher::Drawing::read(Data(&old.records));
        assert_eq!((again.shapes.len(), again.shapes[0].id, again.shapes[0].kind), (1, 7, 75));
    }

    #[test]
    fn drawings_that_are_cut_off_give_what_is_there() {
        let data = page(&[shape(5, 1, &[(4, 9)]), shape(6, 1, &[])]);
        for end in 0..data.len() {
            read(&data[..end], Vec::new(), &mut Vec::new());
        }
    }
}
