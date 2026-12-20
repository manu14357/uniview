//! Pictures, charts and shapes that lie over the cells of a sheet.

use std::rc::Rc;

use crate::json::Json;
use crate::xls::drawing::OldShape;

/// A distance into a column or row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Offset {
    /// CSS pixels at 100 %.
    Pixels(f64),
    /// A part of the column's width or row's height, as in `.xls`.
    Part(f64),
}

/// A corner that moves with the cells.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Corner {
    pub col: u32,
    pub x: Offset,
    pub row: u32,
    pub y: Offset,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Anchor {
    Between(Corner, Corner),
    /// A corner, width and height in pixels.
    Sized(Corner, f64, f64),
    /// Left, top, width and height in pixels, whatever the cells.
    Fixed(f64, f64, f64, f64),
    /// The whole sheet: a chart sheet.
    Sheet,
}

/// What is drawn, and where the file tells about it.
#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    /// A part of the package that is a picture.
    Picture(Rc<str>),
    /// Shapes, pictures and charts: the number of their anchor in a drawing part.
    Shapes { part: Rc<str>, node: u32 },
    /// A shape of an `.xls` file.
    Old(Rc<OldShape>),
    /// A chart of an `.xls` file: where it begins in the stream.
    OldChart(usize),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub anchor: Anchor,
    pub content: Content,
    /// What it shows, in words.
    pub alt: String,
    /// A checked web or mail address.
    pub link: Option<String>,
}

impl Anchor {
    pub fn write(&self, j: &mut Json) {
        let offset = |j: &mut Json, offset: Offset| {
            match offset {
                Offset::Pixels(p) => j.number(p).number(0.0),
                Offset::Part(p) => j.number(0.0).number(p),
            };
        };
        let corner = |j: &mut Json, c: &Corner| {
            j.list(|j| {
                j.number(f64::from(c.col));
                offset(j, c.x);
                j.number(f64::from(c.row));
                offset(j, c.y);
            });
        };
        j.object(|j| match self {
            Anchor::Between(from, to) => {
                corner(j.key("from"), from);
                corner(j.key("to"), to);
            }
            Anchor::Sized(from, width, height) => {
                corner(j.key("from"), from);
                j.key("size").list(|j| { j.number(*width).number(*height); });
            }
            Anchor::Fixed(x, y, width, height) => {
                j.key("at").list(|j| { j.number(*x).number(*y); });
                j.key("size").list(|j| { j.number(*width).number(*height); });
            }
            Anchor::Sheet => {}
        });
    }
}

impl Drawing {
    /// As the page reads it (`SheetDrawing` in protocol.ts).
    pub fn write(&self, j: &mut Json) {
        j.object(|j| {
            self.anchor.write(j.key("anchor"));
            if !self.alt.is_empty() {
                j.key("alt").text(&self.alt);
            }
            if let Some(link) = &self.link {
                j.key("url").text(link);
            }
        });
    }
}
