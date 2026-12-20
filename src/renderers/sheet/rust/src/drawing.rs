//! Pictures, charts and shapes that lie over the cells of a sheet.

use crate::json::Json;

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

#[derive(Clone, Debug, PartialEq)]
pub enum Content {
    Picture(Picture),
    /// A part of the package that the drawing engine reads, by its name.
    Chart(String),
    /// A shape or group: the number of its element in the drawing part.
    Shape { part: String, node: u32 },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    /// Number in the workbook's list of pictures.
    pub image: u32,
    /// Parts cut off: left, top, right, bottom.
    pub crop: [f64; 4],
    /// Degrees clockwise.
    pub rotation: f64,
    pub flip: (bool, bool),
    pub opacity: f64,
    pub alt: String,
    /// A checked web or mail address.
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Drawing {
    pub anchor: Anchor,
    pub content: Content,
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
            match &self.content {
                Content::Picture(picture) => picture.write(j),
                Content::Chart(_) => {
                    j.key("kind").text("chart");
                }
                Content::Shape { .. } => {
                    j.key("kind").text("shape");
                }
            }
        });
    }
}

impl Picture {
    fn write(&self, j: &mut Json) {
        j.key("image").number(f64::from(self.image)).key("alt").text(&self.alt);
        if self.crop != [0.0; 4] {
            j.key("crop").list(|j| {
                for part in self.crop {
                    j.number(part);
                }
            });
        }
        if self.rotation != 0.0 {
            j.key("rotation").number(self.rotation);
        }
        if self.flip != (false, false) {
            j.key("flip").list(|j| {
                j.flag(self.flip.0).flag(self.flip.1);
            });
        }
        if self.opacity < 1.0 {
            j.key("opacity").number(self.opacity);
        }
        if let Some(link) = &self.link {
            j.key("url").text(link);
        }
    }
}
