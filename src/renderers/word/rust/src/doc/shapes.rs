//! Pictures in the text and drawings beside it.

use super::file::{Plc, Streams, Table};
use crate::model::*;
use crate::old::{record, OldPictures, OldShape};
use crate::props::{CellAlign, Edges, Origin, Position, Rgb, TextDirection};
use std::collections::HashMap;
use uniview_drawing::data::Data;
use uniview_drawing::escher::{self, records, Props, Record, Shape};

/// Points in an English Metric Unit.
const EMU: f32 = 1.0 / 12_700.0;

/// The drawings of the text and of the headers.
pub struct Shapes {
    /// Records of the shapes by their number, with their order from the back
    /// to the front.
    all: HashMap<u32, (i64, Vec<u8>)>,
}

impl Shapes {
    pub fn read(streams: &Streams) -> (Shapes, OldPictures) {
        let data = streams.table(Table::Drawings);
        let group = Record::at(data, 0).filter(|record| record.kind == 0xF000);
        let content = group.map_or(Data(&[]), |record| record.data);
        let mut all = HashMap::new();
        // One drawing for the text and one for the headers, each after a byte
        // that says which it is.
        let mut at = if group.is_some() { 8 + content.len() } else { data.len() };
        while let Some(drawing) = Record::at(data, at + 1).filter(|record| record.kind == 0xF002) {
            at += 9 + drawing.data.len();
            for shape in drawing.child(0xF003).iter().flat_map(Record::children) {
                if let Some(id) = number(shape) {
                    all.insert(id, (all.len() as i64, alone(shape)));
                }
            }
        }
        let pictures = OldPictures::new(content, streams.main.as_slice().into(), streams.data.as_slice().into());
        (Shapes { all }, pictures)
    }

    /// The shape that stands at one place of the text. `place`: its `Spa`.
    pub fn anchor(&self, place: Data, text: &mut dyn FnMut(&Shape) -> Option<TextBox>) -> Option<Anchor> {
        let (order, record) = self.all.get(&place.u32(0))?;
        let read = escher::Drawing::read(Data(record));
        let shape = read.shapes.first()?;
        let props = &shape.props;
        let [left, top, right, bottom] = [4, 8, 12, 16].map(|at| place.i32(at) as f32 / 20.0);
        let flags = place.u16(20);
        let distance = |id, usual| props.int(id).map_or(usual, |emu| emu as f32 * EMU).clamp(0.0, 1000.0);
        let part = |id| props.int(id).filter(|part| *part > 0).map(|part| (part as f32 / 1000.0).min(10.0));
        let from_x = match props.get(0x390).unwrap_or(u32::from(flags >> 1 & 3)) {
            0 => Origin::Margin,
            1 => Origin::Page,
            3 => Origin::Character,
            _ => Origin::Column,
        };
        let from_y = match props.get(0x392).unwrap_or(u32::from(flags >> 3 & 3)) {
            0 => Origin::Margin,
            1 => Origin::Page,
            3 => Origin::Line,
            _ => Origin::Paragraph,
        };
        let aligned = |id, share, offset| match props.get(id) {
            Some(1) => Position::Start,
            Some(2) => Position::Center,
            Some(3) => Position::End,
            Some(4) => Position::Inside,
            Some(5) => Position::Outside,
            _ => part(share).map_or(Position::Offset(offset), Position::Part),
        };
        let sized = |size, from| part(size).map(|part| (if props.get(from) == Some(1) { Origin::Page } else { Origin::Margin }, part));
        let mut texts = Vec::new();
        find_texts(shape, text, &mut texts, 0);
        Some(Anchor {
            x: aligned(0x38F, 0x7C2, left),
            y: aligned(0x391, 0x7C3, top),
            from_x,
            from_y,
            relative_width: sized(0x7C0, 0x7C4),
            relative_height: sized(0x7C1, 0x7C5),
            wrap: match flags >> 5 & 0xF {
                0 | 2 => Wrap::Square,
                1 => Wrap::TopAndBottom,
                4 | 5 => Wrap::Tight,
                _ => Wrap::None,
            },
            side: match flags >> 9 & 0xF {
                1 => WrapSide::Left,
                2 => WrapSide::Right,
                3 => WrapSide::Largest,
                _ => WrapSide::Both,
            },
            distance: Edges {
                left: distance(0x384, 9.0),
                top: distance(0x385, 0.0),
                right: distance(0x386, 9.0),
                bottom: distance(0x387, 0.0),
            },
            polygon: outline(props),
            behind: flags & 0x4000 != 0 || props.flag(0x3BF, 0x20) == Some(true),
            order: *order,
            drawing: Drawing {
                width: (right - left).clamp(0.0, 10_000.0),
                height: (bottom - top).clamp(0.0, 10_000.0),
                graphic: Graphic::Old(OldShape { record: record.clone(), pictures: None, texts }),
                ..Drawing::default()
            },
        })
    }
}

/// The line around which text runs, in parts of the size.
fn outline(props: &Props) -> Vec<(f32, f32)> {
    let point = |item: &Data| match item.len() {
        4 => (f32::from(item.i16(0)), f32::from(item.i16(2))),
        _ => (item.i32(0) as f32, item.i32(4) as f32),
    };
    let points: Vec<(f32, f32)> = props.items(0x383).iter().map(point).collect();
    if points.len() < 3 || points.len() > 10_000 {
        return Vec::new();
    }
    points.into_iter().map(|(x, y)| (x / 21_600.0, y / 21_600.0)).collect()
}

/// The number of a shape or of a group.
fn number(record: Record) -> Option<u32> {
    let shape = if record.kind == 0xF003 { record.child(0xF004)? } else { record };
    Some(shape.child(0xF00A)?.data.u32(0))
}

/// The one shape as a drawing of its own.
fn alone(shape: Record) -> Vec<u8> {
    let first = record(0xF, 0xF004, &[]);
    let shape = record(shape.instance << 4 | u16::from(shape.version), shape.kind, shape.data.0);
    record(0xF, 0xF003, &[first, shape].concat())
}

fn find_texts(shape: &Shape, text: &mut dyn FnMut(&Shape) -> Option<TextBox>, out: &mut Vec<(u32, TextBox)>, depth: u32) {
    if depth > 32 {
        return;
    }
    if let Some(found) = text(shape) {
        out.push((shape.id, found));
    }
    shape.children.iter().for_each(|child| find_texts(child, text, out, depth + 1));
}

/// How the text of a shape stands in it.
pub fn text_box(props: &Props) -> TextBox {
    let margin = |id, usual| props.int(id).map_or(usual, |emu| emu as f32 * EMU).clamp(0.0, 1000.0);
    TextBox {
        margins: Edges { left: margin(0x81, 7.2), top: margin(0x82, 3.6), right: margin(0x83, 7.2), bottom: margin(0x84, 3.6) },
        vertical: match props.get(0x87) {
            Some(1 | 4) => CellAlign::Center,
            Some(2 | 5 | 7 | 9) => CellAlign::Bottom,
            _ => CellAlign::Top,
        },
        direction: match props.get(0x88) {
            Some(1 | 3 | 5) => TextDirection::Down,
            Some(2) => TextDirection::Up,
            _ => TextDirection::Horizontal,
        },
        fits: props.flag(0xBF, 2) == Some(true),
        no_wrap: props.get(0x85) == Some(2),
        ..TextBox::default()
    }
}

/// The picture at `at` of the data stream, which stands in the line.
pub fn inline(streams: &Streams, at: usize) -> Option<Drawing> {
    let data = Data(Data(&streams.data).part(at, usize::MAX));
    let whole = Data(data.part(0, data.u32(0) as usize));
    let mut head = usize::from(whole.u16(4));
    match whole.u16(6) {
        0x64 => {}
        // The name of the file that it came from.
        0x66 => head += 1 + usize::from(whole.u8(head)),
        _ => return None,
    }
    let shape = records(Data(whole.part(head, usize::MAX))).next().filter(|record| record.kind == 0xF004)?;
    let pictures = head + 8 + shape.data.len();
    let old = OldShape {
        record: alone(shape),
        pictures: Some((at + pictures, whole.len().saturating_sub(pictures))),
        texts: Vec::new(),
    };
    let read = escher::Drawing::read(Data(&old.record));
    let props = &read.shapes.first()?.props;
    let size = |goal, scale, crops: [u16; 2]| {
        let shown = 1.0 - crops.iter().map(|id| props.fixed(*id).unwrap_or(0.0)).sum::<f32>();
        let scale = f32::from(whole.u16(scale)) / 1000.0;
        (f32::from(whole.i16(goal)) / 20.0 * shown * scale).clamp(0.0, 10_000.0)
    };
    let (width, height) = (size(28, 32, [0x102, 0x103]), size(30, 34, [0x100, 0x101]));
    if props.flag(0x3BF, 0x800) == Some(true) {
        let height = props.int(0x395).map_or(height, |twips| twips as f32 / 20.0).clamp(0.75, 1000.0);
        // Grey with a shadow, if it does not say that it is plain.
        let color = props.get(0x181).filter(|_| props.flag(0x3BF, 0x1000) == Some(true)).map(u32::to_le_bytes);
        let color = color.filter(|color| color[3] == 0).map(|[red, green, blue, _]| Rgb(red, green, blue));
        let width = props.int(0x396).filter(|twips| *twips > 0 && props.get(0x393).unwrap_or(0) == 0);
        let width = width.map_or(0.0, |twips| twips as f32 / 20.0);
        return Some(Drawing { width, height, graphic: Graphic::Rule { color, height }, ..Drawing::default() });
    }
    (width > 0.0 && height > 0.0).then(|| Drawing { width, height, graphic: Graphic::Old(old), ..Drawing::default() })
}

/// Where shapes stand in the text, or in the headers.
pub fn places(streams: &Streams, table: Table) -> Plc<'_> {
    Plc::new(streams.table(table), 26)
}
