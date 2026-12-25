//! The stream with what a drawing shows: its line styles, layers and sheets,
//! and the views with their notes and dimensions. The outlines of the parts
//! are elsewhere; see `outlines`.

use std::collections::HashMap;

use uniview_solidworks::bytes::{find, u16_at, Reader};

use crate::commands::{f64_of, point, List, Point, TEXT};
use crate::outlines::{self, Head};
use crate::shading::Circle;

/// What the name of the sheet that was open last ends with.
const ACTIVE: &str = "-Active";
/// SolidWorks 2008. Older files can be read in part, but without the lines of
/// their views.
const FIRST: u32 = 3800;
/// SolidWorks 2009. Before that the outlines of a view come with it.
pub const WITH_OUTLINES_APART: u32 = 4100;
/// SolidWorks 2011. Views end with the name of a configuration from here on.
const WITH_NAMES: u32 = 4700;
/// SolidWorks 2020.
pub const WITH_MORE_COMMANDS: u32 = 13000;
/// More layers, sheets or views than this is a damaged file.
const MOST: u32 = 100_000;
/// Between the commands of an old view and its place on the sheet are only the
/// names of its parts.
const FARTHEST: usize = 1 << 20;
/// The others are wireframes, and with and without the hidden lines.
const SHADED: u32 = 3;

pub struct Document {
    /// The dashes of line styles by name; see `DASH_UNIT`.
    pub line_styles: HashMap<String, Vec<f64>>,
    /// Style and weight of each kind of line, such as `Visible`.
    pub line_fonts: HashMap<String, LineFont>,
    pub layers: Vec<Layer>,
    pub sheets: Vec<Sheet>,
    pub views: Vec<View>,
    /// The place after what was read of the last view.
    pub end: usize,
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
    /// From sketches on it to the sheet.
    pub to_sheet: Transform,
}

pub struct View {
    /// Missing for a view that waits beside the sheet.
    pub commands: Option<List>,
    /// Sketches and bend lines of the parts. `None` when they cannot be read.
    pub sketches: Option<List>,
    /// From the model to the view, and from there to the sheet.
    pub to_view: Transform,
    pub to_sheet: Transform,
    /// Its place in the list of sheets.
    pub sheet: usize,
    /// The edges, where they are in the same data.
    pub outlines: Vec<Head>,
    pub is_shaded: bool,
    /// Left, bottom, right and top of what it shows on the sheet, in metres.
    pub corners: [f64; 4],
    /// Which of the models that the drawing has it shows, if it is shaded.
    pub model: Option<usize>,
    /// What a detail shows of it.
    pub clip: Option<Circle>,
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

    pub fn none() -> Self {
        Self { axes: Self::UPRIGHT, offset: [0.0; 3], scale: 1.0 }
    }

    fn read(reader: &mut Reader) -> Option<Self> {
        let axes = match reader.u8()? {
            0 => Self::UPRIGHT,
            1 => [point(reader)?, point(reader)?, point(reader)?],
            _ => return None,
        };
        let (offset, scale) = (point(reader)?, f64_of(reader)?);
        reader.skip(1)?;
        (scale > 1e-6 && scale < 1e6).then_some(Self { axes, offset, scale })
    }

    /// Without the scale and the offset.
    pub fn turn(&self, p: Point) -> Point {
        [0, 1, 2].map(|i| p[0] * self.axes[0][i] + p[1] * self.axes[1][i] + p[2] * self.axes[2][i])
    }

    pub fn apply(&self, p: Point) -> Point {
        let turned = self.turn(p);
        [0, 1, 2].map(|i| self.scale * turned[i] + self.offset[i])
    }
}

impl Document {
    pub fn read(data: &[u8], version: u32) -> Option<Self> {
        if version < FIRST {
            return None;
        }
        let mut reader = after(data, b"uiLayerMgr_c")?;
        let layers = layers(&mut reader, version)?;
        let sheets = few(reader.u32()?)?.map(|_| sheet(&mut reader, version)).collect::<Option<Vec<_>>>()?;
        let count = reader.u32()?;
        let mut views = Vec::new();
        for i in few(count)? {
            let is_last = i + 1 == count;
            views.push(if version < WITH_OUTLINES_APART { old_view(&mut reader, version, is_last)? } else { view(&mut reader, version, is_last)? });
        }
        Some(Self {
            line_styles: line_styles(data).unwrap_or_default(),
            line_fonts: line_fonts(data).unwrap_or_default(),
            layers,
            sheets,
            views,
            end: reader.at,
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
        let dashes = (0..reader.u16()?).map(|_| f64_of(&mut reader)).collect::<Option<_>>()?;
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

fn layers(reader: &mut Reader, version: u32) -> Option<Vec<Layer>> {
    let count = |reader: &mut Reader| if version < 8000 { reader.u16().map(u32::from) } else { reader.u32() };
    let mut layers = Vec::new();
    for _ in few(count(reader)?)? {
        layers.push(Layer { id: reader.u32()? as i32, name: reader.text()?, visible: true });
    }
    for _ in few(count(reader)?)? {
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
    let to_sheet = match version {
        ..WITH_OUTLINES_APART => Transform::none(),
        _ => Transform::read(reader)?,
    };
    let size = 1e-6..1e4;
    if !size.contains(&width) || !size.contains(&height) {
        return None;
    }
    let (name, active) = match name.strip_suffix(ACTIVE) {
        Some(short) => (short.to_owned(), true),
        None => (name, false),
    };
    Some(Sheet { name, active, width, height, commands, to_sheet })
}

fn view(reader: &mut Reader, version: u32, is_last: bool) -> Option<View> {
    let mut view = start_of_view(reader, version)?;
    if is_last && version < WITH_MORE_COMMANDS {
        return Some(view);
    }
    // What follows differs from version to version, and from view to view.
    let is_next = |at: usize| is_last || start_of_view(&mut Reader::new(reader.data, at), version).is_some();
    let mut at = reader.at;
    if version < WITH_NAMES {
        let mut ends = (at..reader.data.len()).filter(|at| reader.data[..*at].ends_with(&[0; 8]) && reader.data[*at] < 2);
        reader.at = ends.find(|at| is_next(*at))?;
        return Some(view);
    }
    while let Some(text) = find(reader.data, &TEXT, at, reader.data.len()) {
        at = text + TEXT.len();
        let Some(numbers) = after_name(reader.data, text, version) else { continue };
        let mut end = Reader::new(reader.data, numbers);
        if version >= WITH_MORE_COMMANDS {
            if let Some(sketches) = List::read(&mut end, version).filter(|_| is_next(end.at)) {
                reader.at = end.at;
                view.sketches = Some(sketches);
                return Some(view);
            }
            view.sketches = None;
        }
        if !is_last && is_next(numbers) {
            reader.at = numbers;
            return Some(view);
        }
    }
    is_last.then_some(view)
}

fn start_of_view(reader: &mut Reader, version: u32) -> Option<View> {
    let commands = if reader.flag()? { Some(List::read(reader, version)?) } else { None };
    Some(View { commands, ..places_of_view(reader)? })
}

/// Where a view is, and how it shows the model.
fn places_of_view(reader: &mut Reader) -> Option<View> {
    let (to_view, to_sheet) = (Transform::read(reader)?, Transform::read(reader)?);
    // Whether it is on the sheet that was open last, and the box around it.
    reader.flag()?;
    let corners = [f64_of(reader)?, f64_of(reader)?, f64_of(reader)?, f64_of(reader)?];
    reader.skip(32)?;
    let (sheet, kind) = (reader.u32()?, reader.u32()?);
    let view = View { commands: None, sketches: Some(List::default()), to_view, to_sheet, sheet: sheet as usize, outlines: Vec::new(), is_shaded: kind == SHADED, corners, model: None, clip: None };
    (sheet <= MOST && kind < 10).then_some(view)
}

/// The place after the last text of a view, if it is the one at `at`: the name
/// of a configuration, with numbers. Sketches can come next.
fn after_name(data: &[u8], at: usize, version: u32) -> Option<usize> {
    let mut reader = Reader::new(data, at);
    reader.raw_text()?;
    let numbers = if version > 8000 { [reader.u32()?, reader.u32()?, reader.u32()?] } else { [reader.u32()?, 0, u32::MAX] };
    ((-1..5000).contains(&(numbers[0] as i32)) && numbers[1..] == [0, u32::MAX]).then_some(reader.at)
}

/// A view with its outlines before the commands. One that waits beside the
/// sheet has neither.
fn old_view(reader: &mut Reader, version: u32, is_last: bool) -> Option<View> {
    let data = reader.data;
    if !starts_old_view(data, reader.at) {
        return None;
    }
    let is_waiting = u16_at(data, reader.at) == Some(0);
    skip_class(reader)?;
    let (mut commands, mut outlines) = (None, Vec::new());
    if !is_waiting {
        let mut head = outlines::head(data, reader.at)?;
        reader.at = head.find_end(data, version)?;
        commands = Some(List::read(reader, version)?);
        outlines.push(head);
        // The names of the parts come before its places.
        let end = data.len().min(reader.at + FARTHEST);
        reader.at = (reader.at..end).find(|at| places_of_view(&mut Reader::new(data, *at)).is_some())?;
    }
    let view = places_of_view(reader)?;
    if !is_last {
        reader.at = (reader.at..data.len()).find(|at| starts_old_view(data, *at))?;
    }
    Some(View { commands, outlines, ..view })
}

fn starts_old_view(data: &[u8], at: usize) -> bool {
    let mut reader = Reader::new(data, at);
    match reader.u16() {
        Some(0) => places_of_view(&mut reader).is_some(),
        Some(tag) if tag & 0x8000 != 0 => {
            reader.at = at;
            skip_class(&mut reader).and_then(|()| outlines::head(data, reader.at)).is_some()
        }
        _ => false,
    }
}
