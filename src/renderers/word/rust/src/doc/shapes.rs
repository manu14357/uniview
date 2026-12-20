//! Pictures in the text and drawings beside it.

use super::file::{Plc, Streams, Table};
use crate::model::*;
use crate::old::{self, alone, OldPictures, OldShape};
use crate::props::Rgb;
use std::collections::HashMap;
use uniview_drawing::data::Data;
use uniview_drawing::escher::{self, records, Record, Shape};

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
        old::anchor(record, *order, place, text)
    }
}

/// The number of a shape or of a group.
fn number(record: Record) -> Option<u32> {
    let shape = if record.kind == 0xF003 { record.child(0xF004)? } else { record };
    Some(shape.child(0xF00A)?.data.u32(0))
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
