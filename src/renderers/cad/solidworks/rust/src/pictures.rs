//! Pictures in a drawing: logos and the like, and those SolidWorks keeps to
//! show what is in the file before it is opened.

use std::borrow::Cow;
use std::collections::HashMap;
use std::rc::Rc;

use uniview_solidworks::bytes::{f64_at, find, u16_at, u32_at, Reader};
use uniview_solidworks::compound::Compound;
use uniview_solidworks::container::Container;

use crate::commands::TEXT;
use crate::document::Transform;
use crate::png;
use crate::tables::{self, Table};

const OLE: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];
const BMP_HEADER: usize = 14;
/// Colour masks that follow a header that says so.
const MASKS: u32 = 3;
/// Longest side of a sheet in metres.
const LARGEST: f64 = 100.0;
/// More pictures or sheets than this is a damaged file.
const MOST: u32 = 10_000;
/// SolidWorks 2014. Sketch pictures have one more number from here on.
const WITH_KINDS: u32 = 7000;

pub struct Picture {
    /// Left, bottom, right and top, in metres on the sheet.
    pub corners: [f64; 4],
    /// A picture file.
    pub file: Rc<[u8]>,
}

/// What another program put on a sheet.
pub enum Object {
    Picture(Picture),
    /// With its corners, as in [`Picture`].
    Table([f64; 4], Table),
    /// Only that program can show it. The corners, if they are known.
    Unknown(Option<[f64; 4]>),
}

impl Object {
    pub fn corners(&self) -> Option<[f64; 4]> {
        match self {
            Object::Picture(picture) => Some(picture.corners),
            Object::Table(corners, _) => Some(*corners),
            Object::Unknown(corners) => *corners,
        }
    }
}

/// The objects of other programs on all sheets.
pub fn embedded(file: &Container) -> Vec<Object> {
    let data = file.stream("Contents", "OleItems").unwrap_or_default();
    let mut objects = Vec::new();
    let mut at = 0;
    while let Some(start) = find(&data, &OLE, at, data.len()) {
        // Its size comes before it.
        let size = start.checked_sub(4).and_then(|at| u32_at(&data, at)).map(|size| size as usize);
        let is_size = |size: &usize| *size >= 1024 && *size < data.len() - start;
        let Some(end) = size.filter(is_size).or_else(|| end_of_compound(&data[start..])).map(|length| start + length) else { break };
        let streams = Compound::open(&data[start..end.min(data.len())]);
        let stream = |name: &str| streams.as_ref().and_then(|streams| streams.stream(streams.entry_in("", name)?));
        objects.push(object(stream, corners(&data, end + 2)));
        at = end;
    }
    // In older files each has a folder of its own.
    if objects.is_empty() {
        for (number, place) in items(&data) {
            objects.push(object(|name| file.stream_of(&format!("Embedding {number}"), name), corners(&data, place)));
        }
    }
    objects
}

fn object<'a>(stream: impl Fn(&str) -> Option<Cow<'a, [u8]>>, corners: Option<[f64; 4]>) -> Object {
    let Some(corners) = corners.filter(is_place) else { return Object::Unknown(None) };
    if let Some(file) = bitmap(&stream) {
        return Object::Picture(Picture { corners, file: file.into() });
    }
    let table = stream("Package").and_then(|workbook| tables::read(&workbook));
    table.map_or(Object::Unknown(Some(corners)), |table| Object::Table(corners, table))
}

/// The number of every object that is not in the list itself, and where its
/// corners are.
fn items(data: &[u8]) -> Vec<(u32, usize)> {
    const NEXT: [u8; 5] = [0x80, 0, 1, 0, 0];
    let count = u32_at(data, 0).unwrap_or(0);
    // The first one comes with the name of its class.
    let mut start = u16_at(data, 8).map(|length| 10 + usize::from(length));
    let mut items = Vec::new();
    while let Some((at, number)) = start.and_then(|at| Some((at, u32_at(data, at + 4)?))).filter(|_| items.len() < count as usize) {
        items.push((number, at + 19));
        start = find(data, &NEXT, at + 4, data.len()).map(|at| at + 1);
    }
    items
}

/// Left, bottom, right and top, from the corners at the top left and the
/// bottom right.
fn corners(data: &[u8], at: usize) -> Option<[f64; 4]> {
    let [x0, y0, x1, y1] = [f64_at(data, at)?, f64_at(data, at + 8)?, f64_at(data, at + 24)?, f64_at(data, at + 32)?];
    Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
}

fn is_place(corners: &[f64; 4]) -> bool {
    corners.iter().all(|v| v.abs() < LARGEST) && corners[2] > corners[0] && corners[3] > corners[1]
}

fn bitmap<'a>(stream: impl Fn(&str) -> Option<Cow<'a, [u8]>>) -> Option<Vec<u8>> {
    let data = stream("CONTENTS").or_else(|| Some(stream("\u{1}Ole10Native")?.get(4..)?.to_vec().into()))?;
    let length = (u32_at(&data, 2)? as usize).clamp(BMP_HEADER, data.len());
    data.starts_with(b"BM").then(|| data[..length].to_vec())
}

/// The pictures in sketches, such as a logo in a title block, which `display`
/// lists after the views. Each has the number of its sheet from 1 on; it is 0
/// when that cannot be read.
pub fn sketched(file: &Container, display: &[u8], from: usize, version: u32) -> Vec<(u32, Option<Picture>)> {
    const CLASS: &[u8] = b"moSketchBitmap_c";
    let Some(class) = find(display, CLASS, from, display.len()) else { return Vec::new() };
    let count = u32_at(display, class - 10).unwrap_or(0).min(MOST);
    let mut files: HashMap<String, Rc<[u8]>> = HashMap::new();
    let (mut at, mut pictures) = (class, Vec::new());
    for _ in 0..count {
        let Some(sketch) = Sketched::read(display, &mut at, version) else {
            // The next ones cannot be told apart either.
            pictures.push((0, None));
            break;
        };
        let mut file = || match files.get(&sketch.name) {
            Some(file) => Some(file.clone()),
            None => {
                let file: Rc<[u8]> = sketch.file(&file.stream("Contents", &sketch.name)?)?.into();
                files.insert(sketch.name.clone(), file.clone());
                Some(file)
            }
        };
        let picture = sketch.corners.and_then(|corners| Some(Picture { corners, file: file()? }));
        pictures.push((sketch.sheet, picture));
    }
    pictures
}

struct Sketched<'a> {
    corners: Option<[f64; 4]>,
    size: [u32; 2],
    /// Of the stream with its colours.
    name: String,
    /// A byte for every pixel.
    opacity: Option<&'a [u8]>,
    sheet: u32,
}

impl<'a> Sketched<'a> {
    fn read(data: &'a [u8], at: &mut usize, version: u32) -> Option<Self> {
        const NAME: &[u8] = b"S\0k\0e\0t\0c\0h\0B\0i\0t\0m\0a\0p\0";
        /// A mark and the length come before a text.
        const HEAD: usize = 4;
        /// The place, the size of a pixel and the number of pixels.
        const NUMBERS: usize = 60;
        let start = find(data, NAME, *at, data.len())?;
        *at = start + NAME.len();
        let first = start.checked_sub(HEAD + NUMBERS)?;
        let [x, y, width, height] = [f64_at(data, first)?, f64_at(data, first + 8)?, f64_at(data, first + 24)?, f64_at(data, first + 32)?];
        let size = [u32_at(data, first + 48)?, u32_at(data, first + 52)?];
        let mut reader = Reader::new(data, start - HEAD);
        let name = reader.text()?;
        reader.skip(if version < WITH_KINDS { 20 } else { 24 })?;
        let opacity = if reader.u8()? == 1 { Some(reader.take((size[0] as usize).checked_mul(size[1] as usize)?)?) } else { None };
        // To the view it is in and to the sheet, and the number of that. Next is
        // another picture or an empty text.
        let end = |start: usize| {
            let mut reader = Reader::new(data, reader.at + start);
            let placings = [Transform::read(&mut reader)?, Transform::read(&mut reader)?];
            let sheet = reader.u32().filter(|sheet| (1..=MOST).contains(sheet))?;
            let is_end = data.get(reader.at..)?.starts_with(&TEXT) || *data.get(reader.at + 1)? & 0x80 != 0;
            is_end.then_some((placings, sheet))
        };
        let placed = end(4).or_else(|| end(8));
        *at = reader.at;
        let corner = |x: f64, y: f64| {
            let ([to_view, to_sheet], _) = placed.as_ref()?;
            let [x, y, _] = to_sheet.apply(to_view.apply([x, y, 0.0]));
            Some([x, y])
        };
        let corners = corner(x, y).zip(corner(x + width * f64::from(size[0]), y + height * f64::from(size[1])));
        let corners = corners.map(|([x0, y0], [x1, y1])| [x0, y0, x1, y1]).filter(is_place);
        let sheet = placed.map_or(0, |(_, sheet)| sheet);
        Some(Self { corners, size, name, opacity, sheet })
    }

    /// Its colours, which start after a mark and their length, as a PNG file.
    fn file(&self, colors: &[u8]) -> Option<Vec<u8>> {
        let colors = colors.get(6..)?;
        let [width, height] = self.size.map(|side| side as usize);
        let count = width.checked_mul(height).filter(|count| *count > 0)?;
        let bytes = match colors.len() / count {
            3 => 3,
            4 => 4,
            _ => return None,
        };
        let opacity = |i: usize| self.opacity.map_or(255, |opacity| opacity[i]);
        let pixels: Vec<u8> = colors.chunks_exact(bytes).take(count).enumerate().flat_map(|(i, c)| [c[0], c[1], c[2], opacity(i)]).collect();
        Some(png::file(self.size[0], self.size[1], pixels.chunks_exact(4 * width)))
    }
}

/// The length of a compound file at the start of other data: its sectors up to
/// the last one in use.
fn end_of_compound(data: &[u8]) -> Option<usize> {
    let sector = 1usize << u16_at(data, 30).filter(|size| matches!(size, 9 | 12))?;
    let tables = u32_at(data, 44)?.min(109);
    let mut last = 0;
    for table in 0..tables as usize {
        let at = (u32_at(data, 76 + 4 * table)? as usize).checked_add(1)?.checked_mul(sector)?;
        let entries = data.get(at..)?.get(..sector)?.chunks_exact(4);
        if let Some(used) = entries.enumerate().filter(|(_, entry)| **entry != [0xff; 4]).map(|(i, _)| i).last() {
            last = last.max(table * sector / 4 + used);
        }
    }
    Some((last + 2) * sector)
}

/// The preview of old files: a Windows bitmap without the header of a file.
pub fn preview(data: &[u8]) -> Option<Vec<u8>> {
    let bitmap = data.get(4..)?;
    let header = u32_at(bitmap, 0).filter(|size| (40..=124).contains(size))?;
    let (bits, packing) = (u16_at(bitmap, 14)?, u32_at(bitmap, 16)?);
    let colors = match u32_at(bitmap, 32)? {
        0 if bits <= 8 => 1 << bits,
        count => count.min(256),
    };
    let masks = if packing == MASKS && header == 40 { 12 } else { 0 };
    let mut file = b"BM".to_vec();
    file.extend((BMP_HEADER as u32 + bitmap.len() as u32).to_le_bytes());
    file.extend([0; 4]);
    file.extend((BMP_HEADER as u32 + header + masks + 4 * colors).to_le_bytes());
    file.extend(bitmap);
    Some(file)
}

/// Width and height of a PNG or BMP file.
pub fn size(file: &[u8]) -> Option<[u32; 2]> {
    let size = if file.starts_with(b"\x89PNG") {
        let number = |at: usize| file.get(at..)?.first_chunk().map(|b| u32::from_be_bytes(*b));
        [number(16)?, number(20)?]
    } else if file.starts_with(b"BM") {
        [u32_at(file, 18)?, (u32_at(file, 22)? as i32).unsigned_abs()]
    } else {
        return None;
    };
    size.iter().all(|side| (1..100_000).contains(side)).then_some(size)
}
