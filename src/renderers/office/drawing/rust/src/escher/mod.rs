//! Shapes of Word, Excel and PowerPoint files from 1997 to 2003 ("Escher",
//! [MS-ODRAW]). What they say is turned into the fills, lines, outlines and
//! texts that new files have, and painted by the same code.

use crate::data::Data;
use crate::geometry::Rect;

mod draw;
mod geometry;
mod looks;
mod pictures;
mod presets;
mod props;
#[cfg(test)]
mod tests;

pub use draw::{draw, page_fill, Host};
pub use looks::Palette;
pub use pictures::{Found, PictureStore};
pub use props::Props;

/// Groups inside groups are followed this far.
const DEEPEST: usize = 32;
/// More shapes than this are not on one page.
const MOST_SHAPES: usize = 100_000;

/// A part of the file, with a head of eight bytes.
#[derive(Clone, Copy, Debug)]
pub struct Record<'a> {
    /// 15: it holds other records.
    pub version: u8,
    pub instance: u16,
    pub kind: u16,
    pub data: Data<'a>,
}

impl<'a> Record<'a> {
    /// The record at `at`; cut off where the file ends.
    pub fn at(data: Data<'a>, at: usize) -> Option<Self> {
        if at.checked_add(8)? > data.len() {
            return None;
        }
        let head = data.u16(at);
        let content = Data(data.part(at + 8, data.u32(at + 4) as usize));
        Some(Self { version: head as u8 & 0xF, instance: head >> 4, kind: data.u16(at + 2), data: content })
    }

    /// The records inside.
    pub fn children(&self) -> impl Iterator<Item = Record<'a>> + use<'a> {
        records(self.data)
    }

    pub fn child(&self, kind: u16) -> Option<Record<'a>> {
        self.children().find(|child| child.kind == kind)
    }
}

/// The records in some data, one after the other.
pub fn records(data: Data<'_>) -> impl Iterator<Item = Record<'_>> {
    let mut at = 0;
    std::iter::from_fn(move || {
        let record = Record::at(data, at)?;
        at = at.saturating_add(8).saturating_add(data.u32(at + 4) as usize);
        Some(record)
    })
}

#[derive(Clone, Debug, Default)]
pub struct Shape<'a> {
    pub id: u32,
    /// Which of the shapes that Office knows; 0: it draws its own.
    pub kind: u16,
    flags: u32,
    pub props: Props<'a>,
    /// Where it is on the page, as the program writes it.
    pub anchor: Option<Data<'a>>,
    /// What the program adds to it.
    pub client: Option<Data<'a>>,
    pub text: Option<Data<'a>>,
    /// Where it is in its group.
    child_anchor: Option<Rect>,
    /// The coordinates of the shapes in this group.
    inner: Option<Rect>,
    pub children: Vec<Shape<'a>>,
}

impl Shape<'_> {
    fn has(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    pub fn is_group(&self) -> bool {
        self.inner.is_some() && self.has(1)
    }

    /// The shape of a master that it takes its looks from.
    pub fn master(&self) -> Option<u32> {
        if self.has(0x20) { self.props.get(0x301) } else { None }
    }
}

/// Everything in the drawing of a page.
#[derive(Clone, Debug, Default)]
pub struct Drawing<'a> {
    pub shapes: Vec<Shape<'a>>,
    /// Its fill is the one of the page.
    pub background: Option<Shape<'a>>,
}

impl<'a> Drawing<'a> {
    /// From the content of an `OfficeArtDgContainer`.
    pub fn read(data: Data<'a>) -> Self {
        let mut drawing = Self::default();
        let mut left = MOST_SHAPES;
        for record in records(data) {
            match record.kind {
                0xF003 => drawing.shapes.extend(group(record, 0, &mut left).children),
                0xF004 => drawing.background = Some(shape(record)),
                _ => {}
            }
        }
        drawing
    }

    /// The shape with this number, also inside groups.
    pub fn shape(&self, id: u32) -> Option<&Shape<'a>> {
        fn find<'s, 'a>(shapes: &'s [Shape<'a>], id: u32) -> Option<&'s Shape<'a>> {
            shapes.iter().find_map(|shape| if shape.id == id { Some(shape) } else { find(&shape.children, id) })
        }
        find(&self.shapes, id)
    }
}

/// A group: its first shape stands for itself.
fn group<'a>(record: Record<'a>, depth: usize, left: &mut usize) -> Shape<'a> {
    let mut own: Option<Shape> = None;
    let mut children = Vec::new();
    for child in record.children() {
        if *left == 0 {
            break;
        }
        *left -= 1;
        match child.kind {
            0xF003 if depth < DEEPEST => children.push(group(child, depth + 1, left)),
            0xF004 if own.is_none() => own = Some(shape(child)),
            0xF004 => children.push(shape(child)),
            _ => {}
        }
    }
    let mut own = own.unwrap_or_default();
    own.children = children;
    own
}

fn shape(record: Record) -> Shape {
    let rect = |data: Data| {
        let [left, top, right, bottom] = [0, 4, 8, 12].map(|at| data.i32(at) as f32);
        Rect::new(left, top, right - left, bottom - top)
    };
    let mut shape = Shape::default();
    for part in record.children() {
        let data = part.data;
        match part.kind {
            0xF009 => shape.inner = Some(rect(data)),
            0xF00A => (shape.kind, shape.id, shape.flags) = (part.instance, data.u32(0), data.u32(4)),
            0xF00B | 0xF121 | 0xF122 => shape.props.read(&part),
            0xF00D => shape.text = Some(data),
            0xF00F => shape.child_anchor = Some(rect(data)),
            0xF010 => shape.anchor = Some(data),
            0xF011 => shape.client = Some(data),
            _ => {}
        }
    }
    shape
}
