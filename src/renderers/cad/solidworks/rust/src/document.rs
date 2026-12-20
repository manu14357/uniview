//! The stream with what a drawing shows: its line styles, layers and sheets,
//! and the views with their notes and dimensions. The outlines of the parts
//! are elsewhere; see `outlines`.

use std::collections::HashMap;

use crate::bytes::{find, Reader};
use crate::commands::{f64_of, point, List, Point};

/// The mark a text starts with.
const TEXT: [u8; 3] = [0xff, 0xfe, 0xff];
/// What the name of the sheet that was open last ends with.
const ACTIVE: &str = "-Active";
const WITH_MORE_COMMANDS: u32 = 15000;
/// More layers, sheets or views than this is a damaged file.
const MOST: u32 = 100_000;

pub struct Document {
    /// The dashes of line styles by name; see `DASH_UNIT`.
    pub line_styles: HashMap<String, Vec<f64>>,
    /// Style and weight of each kind of line, such as `Visible`.
    pub line_fonts: HashMap<String, LineFont>,
    pub layers: Vec<Layer>,
    pub sheets: Vec<Sheet>,
    pub views: Vec<View>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct LineFont {
    pub style: String,
    pub weight: u16,
}

#[derive(Debug, PartialEq)]
pub struct Layer {
    pub id: i32,
    pub name: String,
    pub visible: bool,
}

pub struct Sheet {
    pub name: String,
    pub active: bool,
    /// In metres.
    pub width: f64,
    pub height: f64,
    pub commands: List,
}

pub struct View {
    /// Missing for a view that waits beside the sheet.
    pub commands: Option<List>,
    /// From the model to the view, and from there to the sheet.
    pub to_view: Transform,
    pub to_sheet: Transform,
    pub on_active_sheet: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Transform {
    /// The images of the three axes.
    pub axes: [Point; 3],
    pub offset: Point,
    pub scale: f64,
}

impl Transform {
    pub const UPRIGHT: [Point; 3] = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn read(reader: &mut Reader) -> Option<Self> {
        let axes = match reader.u8()? {
            0 => Self::UPRIGHT,
            1 => [point(reader)?, point(reader)?, point(reader)?],
            _ => return None,
        };
        let (offset, scale) = (point(reader)?, f64_of(reader)?);
        reader.skip(1)?;
        (scale > 0.0 && scale < 1e6).then_some(Self { axes, offset, scale })
    }

    pub fn apply(&self, p: Point) -> Point {
        let along = |i: usize| p[0] * self.axes[0][i] + p[1] * self.axes[1][i] + p[2] * self.axes[2][i];
        [0, 1, 2].map(|i| self.scale * along(i) + self.offset[i])
    }
}

impl Document {
    pub fn read(data: &[u8], version: u32) -> Option<Self> {
        let mut reader = after(data, b"uiLayerMgr_c")?;
        let layers = layers(&mut reader)?;
        let sheets = few(reader.u32()?)?.map(|_| sheet(&mut reader, version)).collect::<Option<Vec<_>>>()?;
        let mut views = Vec::new();
        for _ in few(reader.u32()?)? {
            let (view, is_last) = view(&mut reader, version)?;
            views.push(view);
            if is_last {
                break;
            }
        }
        Some(Self {
            line_styles: line_styles(data).unwrap_or_default(),
            line_fonts: line_fonts(data).unwrap_or_default(),
            layers,
            sheets,
            views,
        })
    }
}

fn after<'a>(data: &'a [u8], name: &[u8]) -> Option<Reader<'a>> {
    Some(Reader::new(data, find(data, name, 0, data.len())? + name.len()))
}

fn few(count: u32) -> Option<std::ops::Range<u32>> {
    (count <= MOST).then_some(0..count)
}

/// The mark of an object: of a class that came before, or of a new one with its name.
fn skip_class(reader: &mut Reader) -> Option<()> {
    if reader.u16()? == u16::MAX {
        reader.skip(2)?;
        let length = reader.u16()?;
        reader.skip(length.into())?;
    }
    Some(())
}

fn line_styles(data: &[u8]) -> Option<HashMap<String, Vec<f64>>> {
    let mut reader = after(data, b"moLineStyle_c")?;
    let mut styles = HashMap::new();
    while reader.data.get(reader.at..)?.starts_with(&TEXT) {
        let name = reader.text()?;
        reader.raw_text()?;
        let dashes = (0..reader.u32()?.min(1000)).map(|_| f64_of(&mut reader)).collect::<Option<_>>()?;
        styles.insert(name, dashes);
        reader.skip(1)?;
        skip_class(&mut reader)?;
    }
    Some(styles)
}

fn line_fonts(data: &[u8]) -> Option<HashMap<String, LineFont>> {
    let mut reader = after(data, b"uiLineFontMgr_c")?;
    let mut fonts = HashMap::new();
    for _ in 0..reader.u16()? {
        // A kind that failed ends the list, with those before it.
        let mut next = || {
            let kind = reader.text()?;
            skip_class(&mut reader)?;
            let font = LineFont { style: reader.text()?, weight: reader.u16()? };
            reader.skip(6)?;
            Some((kind, font))
        };
        let Some((kind, font)) = next() else { break };
        fonts.insert(kind, font);
    }
    Some(fonts)
}

fn layers(reader: &mut Reader) -> Option<Vec<Layer>> {
    let mut layers = Vec::new();
    for _ in few(reader.u32()?)? {
        layers.push(Layer { id: reader.u32()? as i32, name: reader.text()?, visible: true });
    }
    for _ in few(reader.u32()?)? {
        let (id, flags) = (reader.u32()? as i32, reader.u32()?);
        // The other flag is whether the layer is printed.
        layers.iter_mut().filter(|layer| layer.id == id).for_each(|layer| layer.visible = flags & 1 == 1);
    }
    for _ in few(reader.u32()?)? {
        reader.skip(4)?;
    }
    Some(layers)
}

fn sheet(reader: &mut Reader, version: u32) -> Option<Sheet> {
    let commands = List::read(reader, version)?;
    let (height, width, name) = (f64_of(reader)?, f64_of(reader)?, reader.text()?);
    reader.skip(8)?;
    Transform::read(reader)?;
    let size = 1e-6..1e4;
    if !size.contains(&width) || !size.contains(&height) {
        return None;
    }
    let (name, active) = match name.strip_suffix(ACTIVE) {
        Some(short) => (short.to_owned(), true),
        None => (name, false),
    };
    Some(Sheet { name, active, width, height, commands })
}

/// A view, and whether it is the last one.
fn view(reader: &mut Reader, version: u32) -> Option<(View, bool)> {
    let commands = match reader.u32()? {
        0 => None,
        1 => Some(List::read(reader, version)?),
        _ => return None,
    };
    let (to_view, to_sheet) = (Transform::read(reader)?, Transform::read(reader)?);
    let on_active_sheet = reader.u32()? == 1;
    reader.skip(72)?;
    // What follows differs from version to version. It ends with the name of a
    // configuration, three numbers, and at times more commands.
    let mut at = reader.at;
    loop {
        at = find(reader.data, &TEXT, at, reader.data.len())?;
        if let Some((end, is_last)) = end_of_view(reader.data, at, version) {
            reader.at = end;
            return Some((View { commands, to_view, to_sheet, on_active_sheet }, is_last));
        }
        at += TEXT.len();
    }
}

/// The place after a view whose last text is at `at`, if it is the last one,
/// and whether it is the last view.
fn end_of_view(data: &[u8], at: usize, version: u32) -> Option<(usize, bool)> {
    let mut reader = Reader::new(data, at);
    reader.raw_text()?;
    let numbers = [reader.u32()? as i32, reader.u32()? as i32, reader.u32()? as i32];
    if !(-1..5000).contains(&numbers[0]) || numbers[1..] != [0, -1] {
        return None;
    }
    let short = reader.at;
    let long = || {
        let mut reader = reader.clone();
        List::read(&mut reader, version).map(|_| reader.at)
    };
    let long = if version >= WITH_MORE_COMMANDS { long() } else { None };
    long.into_iter().chain([short]).find_map(|end| Some((end, is_last_view(data, end)?)))
}

/// Whether the views end here. `None` when neither the end nor a view follows.
fn is_last_view(data: &[u8], at: usize) -> Option<bool> {
    let mut reader = Reader::new(data, at);
    if data.get(at..)?.strip_prefix(&[0; 16]).is_some_and(|rest| rest.starts_with(&[0xff, 0xfe, 0xff, 0])) {
        return Some(true);
    }
    let has_commands = match reader.u32()? {
        0 => false,
        1 => true,
        _ => return None,
    };
    if has_commands && reader.u16()? > 0 {
        // The size and the kind of the first command.
        let kind = reader.take(8)?[4..].first_chunk().map(|b| u32::from_le_bytes(*b))?;
        return (1..200).contains(&kind).then_some(false);
    }
    Transform::read(&mut reader)?;
    Transform::read(&mut reader).map(|_| false)
}
