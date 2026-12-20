//! Drawings of old files, which are kept as they are written until they are
//! painted, and the pictures that they use.

use crate::model::*;
use crate::props::{CellAlign, Edges, Origin, Position, TextDirection};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use uniview_drawing::data::Data;
use uniview_drawing::escher::{self, PictureStore, Props, Record, Shape};

/// Points in an English Metric Unit.
pub const EMU: f32 = 1.0 / 12_700.0;

/// One shape, or a group of them.
#[derive(Debug, Default)]
pub struct OldShape {
    /// An `OfficeArtDgContainer` with nothing else in it.
    pub record: Vec<u8>,
    /// Where its pictures are, if they are not those of the document.
    pub pictures: Option<(usize, usize)>,
    /// The texts in it, by the number of their shape.
    pub texts: Vec<(u32, TextBox)>,
}

/// What the drawings of a document share.
pub struct OldPictures {
    all: Rc<PictureStore>,
    /// The bytes of pictures that the store only points to.
    pub stream: Rc<[u8]>,
    /// Pictures in the line, which bring their bytes along.
    data: Rc<[u8]>,
    own: RefCell<HashMap<usize, Rc<PictureStore>>>,
}

impl OldPictures {
    /// `group` is the content of the `OfficeArtDggContainer`.
    pub fn new(group: Data, stream: Rc<[u8]>, data: Rc<[u8]>) -> Self {
        OldPictures {
            all: Rc::new(PictureStore::read(group)),
            stream,
            data,
            own: RefCell::default(),
        }
    }

    pub fn store(&self, shape: &OldShape) -> Rc<PictureStore> {
        let Some((at, length)) = shape.pictures else { return self.all.clone() };
        let read = || {
            let pictures = Data(&self.data).part(at, length);
            Rc::new(PictureStore::read(Data(&record(0xF, 0xF001, pictures))))
        };
        self.own.borrow_mut().entry(at).or_insert_with(read).clone()
    }
}

/// A record of a drawing with the head that belongs to it.
pub fn record(head: u16, kind: u16, content: &[u8]) -> Vec<u8> {
    [&head.to_le_bytes()[..], &kind.to_le_bytes(), &(content.len() as u32).to_le_bytes(), content].concat()
}

/// The one shape as a drawing of its own.
pub fn alone(shape: Record) -> Vec<u8> {
    let first = record(0xF, 0xF004, &[]);
    let shape = record(shape.instance << 4 | u16::from(shape.version), shape.kind, shape.data.0);
    record(0xF, 0xF003, &[first, shape].concat())
}

/// A shape beside the text, from its record. `place`: its `Spa`, which says
/// where it stands. `text` gives the text in a shape.
pub fn anchor(record: &[u8], order: i64, place: Data, text: &mut dyn FnMut(&Shape) -> Option<TextBox>) -> Option<Anchor> {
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
        order,
        drawing: Drawing {
            width: (right - left).clamp(0.0, 10_000.0),
            height: (bottom - top).clamp(0.0, 10_000.0),
            graphic: Graphic::Old(OldShape { record: record.to_vec(), pictures: None, texts }),
            ..Drawing::default()
        },
    })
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
