//! The drawing commands of a sheet or a view of a drawing, or of the sketches
//! of a part, one after the other.
//!
//! Every list starts with the number of its commands, and every command with
//! its size in the memory of SolidWorks (which is of no use here) and its kind.

use crate::bytes::Reader;

pub type Point = [f64; 3];

/// The mark a text starts with.
pub const TEXT: [u8; 3] = [0xff, 0xfe, 0xff];

/// SolidWorks 2022. Since then a symbol comes with its own strokes.
pub const WITH_SYMBOL_STROKES: u32 = 15000;
/// SolidWorks 2009. Lines have a thickness in metres from here on.
pub const WITH_THICKNESS: u32 = 4100;
/// SolidWorks 2008. Lines are on layers from here on.
const WITH_LAYERS: u32 = 3800;
/// About SolidWorks 2005. A line has three bytes less from here on.
const SHORT_LINES: u32 = 2500;
/// The smallest size in front of a command.
const SMALLEST: u32 = 8;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Arc {
    pub start: Point,
    pub end: Point,
    pub centre: Point,
    pub normal: Point,
}

/// A part of an ellipse, from its start in the way from the long to the short axis.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Ellipse {
    pub start: Point,
    pub end: Point,
    pub centre: Point,
    /// The directions of the long and the short axis, and half their lengths.
    pub axes: [Point; 2],
    pub radii: [f64; 2],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    /// Height in metres; below zero when the size is in points.
    pub height: f64,
    pub points: u32,
    pub angle: f64,
    pub flags: u32,
    pub name: String,
    pub width: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Style {
    pub rgb: [u8; 3],
    pub weight: u16,
    pub thickness: f32,
    pub layer: i32,
    pub line: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    Style(Style),
    Font(Font),
    Dot(Point),
    Line(Point, Point),
    Arc(Arc),
    Ellipse(Ellipse),
    Lines(Vec<Point>),
    Polygon { filled: bool, points: Vec<Point> },
    /// The lines up to `EndFill` go around a filled area.
    BeginFill,
    NextLoop,
    EndFill,
    /// The widths are the ways from letter to letter in metres.
    Text { at: Point, text: String, widths: Option<Vec<f32>> },
    Symbol { at: Point, angle: f64, height: f64, library: String, name: String, strokes: List },
    /// Nothing to see.
    Other,
}

/// The place of a list of commands.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct List {
    at: usize,
    count: usize,
    version: u32,
}

impl List {
    /// The list at the place of the reader, which then is after it.
    pub fn read(reader: &mut Reader, version: u32) -> Option<Self> {
        let count = match reader.u16()? {
            u16::MAX => reader.u32()? as usize,
            short => short.into(),
        };
        Self::of(count, reader, version)
    }

    fn of(count: usize, reader: &mut Reader, version: u32) -> Option<Self> {
        let list = Self { at: reader.at, count, version };
        for _ in 0..count {
            command(reader, version)?;
        }
        Some(list)
    }

    pub fn len(&self) -> usize {
        self.count
    }

    /// The commands, from the data the list was read from.
    pub fn commands<'a>(&self, data: &'a [u8]) -> impl Iterator<Item = Command> + 'a {
        let (mut reader, version) = (Reader::new(data, self.at), self.version);
        (0..self.count).map_while(move |_| command(&mut reader, version))
    }
}

fn f32_of(reader: &mut Reader) -> Option<f32> {
    reader.take(4)?.first_chunk().map(|b| f32::from_le_bytes(*b))
}

pub fn f64_of(reader: &mut Reader) -> Option<f64> {
    reader.take(8)?.first_chunk().map(|b| f64::from_le_bytes(*b))
}

pub fn point(reader: &mut Reader) -> Option<Point> {
    Some([f64_of(reader)?, f64_of(reader)?, f64_of(reader)?])
}

/// A count of things that take at least `size` bytes each.
fn count(reader: &mut Reader, size: usize) -> Option<usize> {
    let count = reader.u32()? as usize;
    (count <= reader.data.len().saturating_sub(reader.at) / size).then_some(count)
}

fn points(reader: &mut Reader) -> Option<Vec<Point>> {
    (0..count(reader, 24)?).map(|_| point(reader)).collect()
}

fn texts(reader: &mut Reader) -> Option<()> {
    (0..count(reader, 4)?).try_for_each(|_| reader.raw_text().map(|_| ()))
}

fn arc(reader: &mut Reader) -> Option<Arc> {
    Some(Arc { start: point(reader)?, end: point(reader)?, centre: point(reader)?, normal: point(reader)? })
}

pub(crate) fn command(reader: &mut Reader, version: u32) -> Option<Command> {
    reader.skip(4)?;
    Some(match reader.u32()? {
        1 => {
            let at = point(reader)?;
            reader.skip(8)?;
            Command::Dot(at)
        }
        2 | 101 => {
            let arc = arc(reader)?;
            reader.skip(4)?;
            Command::Arc(arc)
        }
        3 => Command::Ellipse(Ellipse {
            start: point(reader)?,
            end: point(reader)?,
            centre: point(reader)?,
            axes: [point(reader)?, point(reader)?],
            radii: [f64_of(reader)?, f64_of(reader)?],
        }),
        4 => {
            let line = Command::Line(point(reader)?, point(reader)?);
            reader.skip(if version < SHORT_LINES { 4 } else { 1 })?;
            line
        }
        5 => {
            let lines = Command::Lines(points(reader)?);
            // Older ones have nothing before the next command.
            if reader.clone().u32().is_none_or(|next| next < SMALLEST) {
                reader.skip(4)?;
            }
            lines
        }
        6 => Command::Polygon { filled: reader.u32()? != 0, points: points(reader)? },
        9 => {
            let length = match version {
                ..WITH_LAYERS => 24,
                WITH_LAYERS..WITH_THICKNESS => 28,
                WITH_THICKNESS..7000 => 30,
                _ => 34,
            };
            skipped(reader, length)?
        }
        10 => {
            let (height, points, angle) = (f64_of(reader)?, reader.u32()?, f64_of(reader)?);
            reader.skip(8)?;
            let font = Font { height, points, angle, flags: reader.u32()?, name: reader.text()?, width: f64_of(reader)? };
            reader.skip(8)?;
            Command::Font(font)
        }
        11 => reader.raw_text().map(|_| Command::Other)?,
        12 => {
            let [r, g, b, _] = *reader.take(4)?.first_chunk()?;
            let weight = reader.u16()?;
            let thickness = if version >= WITH_THICKNESS { f32_of(reader)? } else { reader.u16().map(|_| 0.0)? };
            let mut layer = -1;
            if version >= WITH_LAYERS {
                layer = reader.u32()? as i32;
                reader.skip(4)?;
            }
            Command::Style(Style { rgb: [r, g, b], weight, thickness, layer, line: reader.text()? })
        }
        13 => skipped(reader, 140)?,
        16 => Command::BeginFill,
        17 => Command::EndFill,
        18 => {
            let at = point(reader)?;
            reader.skip(16)?;
            let text = reader.text()?;
            let widths = match reader.u16()? {
                0 => None,
                1 => Some((0..count(reader, 4)?).map(|_| f32_of(reader)).collect::<Option<_>>()?),
                _ => return None,
            };
            reader.skip(match version {
                ..8000 => 0,
                8000..10000 => 4,
                _ => 12,
            })?;
            Command::Text { at, text, widths }
        }
        19 => {
            let at = point(reader)?;
            reader.skip(4)?;
            let (angle, height) = (f64_of(reader)?, f64_of(reader)?);
            let (library, name) = (reader.text()?, reader.text()?);
            let strokes = match version {
                0..WITH_SYMBOL_STROKES => List::default(),
                _ => List::of(count(reader, 8)?, reader, version)?,
            };
            Command::Symbol { at, angle, height, library, name, strokes }
        }
        20 | 21 => Command::NextLoop,
        22 => Command::Other,
        23 => {
            // Up to about 2010 there is nothing before the name.
            if !reader.data.get(reader.at..)?.starts_with(&TEXT) {
                reader.skip(12)?;
            }
            reader.raw_text()?;
            reader.skip(match version {
                ..8000 => 0,
                8000..10000 => 4,
                _ => 8,
            })?;
            if version >= 14000 {
                reader.raw_text()?;
            }
            Command::Other
        }
        24 | 116 => skipped(reader, 36)?,
        25 | 26 => skipped(reader, 4)?,
        27 => Command::Other,
        29 => {
            reader.skip(8)?;
            for _ in 0..count(reader, 4)? {
                reader.skip(4)?;
                let numbers = count(reader, 4)?;
                reader.skip(numbers * 4)?;
                points(reader)?;
                texts(reader)?;
                reader.skip(4)?;
                texts(reader)?;
                while reader.data[reader.at..].starts_with(&TEXT) {
                    reader.raw_text()?;
                }
            }
            Command::Other
        }
        30 => skipped(reader, 28)?,
        32 => skipped(reader, 36)?,
        _ => return None,
    })
}

fn skipped(reader: &mut Reader, length: usize) -> Option<Command> {
    reader.skip(length).map(|_| Command::Other)
}
