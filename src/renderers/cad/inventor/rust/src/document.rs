//! What all sheets of a drawing share: its layers and fonts, and the list of
//! the sheets.

use std::collections::HashMap;

use crate::bytes::{u16_at, u32_at, utf16, Reader};
use crate::compound::Compound;
use crate::nodes::{gap, references, rgb, text_ending, GROUP};
use crate::segment::{self, Kind, Segment};

const FONTS: Kind = 0x0e419f3ed2118164;
const LAYER: Kind = 0xdd98abc1d84e1f5d;
const DOCUMENT: Kind = 0xcb907cd3d01116fa;
const SHEET: Kind = 0x76fb00a2d1110761;
const SHEET_LOOK: Kind = 0x6f2cf24622462994;

/// The ends of the names of the segments of a sheet: what is on it, and what its views show.
const OBJECTS: &str = "SMSegment";
const VIEWS: &str = "DLSegment";

pub struct Layer {
    pub name: String,
    /// Centimetres.
    pub weight: f64,
    /// The number of a line type, and whether its dashes are longer in heavier lines.
    pub line: u32,
    pub is_scaled: bool,
    pub rgb: [u8; 3],
}

#[derive(Debug, Clone, PartialEq)]
pub struct Font {
    pub name: String,
    pub bold: bool,
    pub italic: bool,
    /// The height of a capital letter in centimetres.
    pub height: f64,
    /// A factor for the width of the letters.
    pub width: f64,
}

pub struct Sheet {
    pub name: String,
    pub objects: Segment,
    pub views: Segment,
    /// The groups in the views, by the number that links have.
    pub groups: HashMap<(u32, u16), u32>,
}

pub struct Document {
    pub version: u8,
    pub layers: Vec<Layer>,
    /// The place of a layer in the list, by the segment it is in and its number.
    layer_links: HashMap<([u8; 16], (u32, u16)), usize>,
    pub fonts: HashMap<u32, Font>,
    pub sheets: Vec<Sheet>,
    /// The colour of the sheets.
    pub paper: Option<[u8; 3]>,
}

impl Document {
    /// `None` when a part of the drawing cannot be read.
    pub fn read(file: &Compound) -> Option<Self> {
        let only = |name: &str| segment::named(file, |other| other.starts_with(name)).pop().map(|(_, segment)| segment);
        let (settings, directory) = (only("DlApp")?, only("DlDirectory")?);
        let (layers, layer_links) = layers(&settings);
        let fonts = directory.records().find(|(kind, _)| *kind == FONTS).map(|(_, record)| fonts(record, gap(&directory)))?;
        let document = only("DlDocDC");
        let paper = document.as_ref().and_then(paper);
        Some(Self { version: settings.version, layers, layer_links, fonts, sheets: sheets(file, document.as_ref())?, paper })
    }

    /// The layer that a segment means with the number of a link.
    pub fn layer(&self, segment: &Segment, number: u32) -> Option<usize> {
        let link = segment.links.get((number as usize).checked_sub(1)?)?;
        self.layer_links.get(&(link.segment, link.record)).copied()
    }
}

/// The number that other segments know a record by.
fn number(record: &[u8]) -> Option<(u32, u16)> {
    Some((u32_at(record, 0)?, u16_at(record, 4)?))
}

type LayerLinks = HashMap<([u8; 16], (u32, u16)), usize>;

fn layers(settings: &Segment) -> (Vec<Layer>, LayerLinks) {
    let (mut layers, mut links) = (Vec::new(), HashMap::new());
    for (_, record) in settings.records().filter(|(kind, _)| *kind == LAYER) {
        let Some((layer, number)) = layer(record).zip(number(record)) else { continue };
        links.insert((settings.id, number), layers.len());
        layers.push(layer);
    }
    (layers, links)
}

fn layer(record: &[u8]) -> Option<Layer> {
    // Newer files have two bytes more in front, and the oldest have the places
    // of some values. The right start is the one from which everything to the
    // end of the record fits.
    const STARTS: [(usize, usize); 3] = [(25, 0), (27, 0), (29, 4)];
    const LEFT: usize = 28;
    STARTS.into_iter().find_map(|(start, gap)| {
        let mut reader = Reader::new(record, start);
        let name = reader.text()?;
        reader.text()?; // a comment
        reader.u16()?;
        reader.text()?; // the name it was made with
        reader.take(gap)?;
        let weight = reader.f64()?;
        let line = reader.u32()?;
        let rgb = rgb(record.get(reader.at..)?).unwrap_or_default();
        let is_sound = (0.0..10.0).contains(&weight) && reader.at + LEFT + gap == record.len();
        // The first of three marks at the end: "Scale by line weight".
        let is_scaled = record.get(record.len().checked_sub(3)?)? != &0;
        is_sound.then_some(Layer { name, weight, line, is_scaled, rgb })
    })
}

fn fonts(record: &[u8], gap: usize) -> HashMap<u32, Font> {
    const BOLD: u16 = 600;
    /// The list says so for the width of a font that is not made narrower.
    const USUAL: f32 = 0.0;
    let mut fonts = HashMap::new();
    let mut reader = Reader::new(record, 6 + gap);
    let mut read = || {
        let count = { reader.take(4)?; reader.count()? };
        reader.take(8)?;
        for _ in 0..count {
            let id = reader.u32()?;
            reader.u16()?;
            let (weight, italic) = (reader.u16()?, reader.u16()?);
            let (height, width) = (f32::from_bits(reader.u32()?), f32::from_bits(reader.u32()?));
            let name = reader.text()?;
            reader.take(8)?;
            // Three or four marks; the number of the next font shows it.
            let is_next = |at: usize| u32_at(record, at) == id.checked_add(1);
            reader.take(if gap > 0 || is_next(reader.at + 3) { 3 + 2 * gap } else { 4 })?;
            let width = if width == USUAL { 1.0 } else { f64::from(width) };
            fonts.insert(id, Font { name, bold: weight >= BOLD, italic: italic != 0, height: f64::from(height), width });
        }
        Some(())
    };
    read().unwrap_or_default();
    fonts
}

fn paper(document: &Segment) -> Option<[u8; 3]> {
    let (_, record) = document.records().find(|(kind, _)| *kind == SHEET_LOOK)?;
    let mut reader = Reader::new(record, 6 + gap(document));
    reader.text()?; // what sheets are called
    reader.take(8)?;
    rgb(record.get(reader.at..)?)
}

/// The sheets in the order of their tabs. `None` if one cannot be read.
fn sheets(file: &Compound, document: Option<&Segment>) -> Option<Vec<Sheet>> {
    let mut segments: HashMap<String, Segment> =
        segment::named(file, |name| name.ends_with(OBJECTS) || name.ends_with(VIEWS)).into_iter().collect();
    let mut names: Vec<(String, String)> = Vec::new();
    if let Some(document) = document {
        for (_, record) in listed(document) {
            let objects = text_ending(record, OBJECTS)?;
            names.push((objects, title(record).unwrap_or_else(|| "Sheet".into())));
        }
    } else {
        names.extend(segments.keys().filter(|name| name.ends_with(OBJECTS)).map(|name| (name.clone(), "Sheet".into())));
        names.sort();
    }
    let sheets = names.into_iter().enumerate().map(|(i, (objects, title))| {
        let views = segments.remove(&objects.replace(OBJECTS, VIEWS))?;
        let objects = segments.remove(&objects)?;
        let groups = (1..).zip(views.records()).filter(|(_, (kind, _))| *kind == GROUP);
        let groups = groups.filter_map(|(i, (_, record))| Some((number(record)?, i))).collect();
        // Inventor shows it like this; the names alone are often all the same.
        Some(Sheet { name: format!("{title}:{}", i + 1), objects, views, groups })
    });
    sheets.collect::<Option<Vec<_>>>().filter(|sheets| !sheets.is_empty())
}

/// The records of the sheets, as the document lists them.
fn listed(document: &Segment) -> Vec<(Kind, &[u8])> {
    let all: Vec<_> = document.records().filter(|(kind, _)| *kind == SHEET).collect();
    let is_list = |numbers: &Vec<u32>| {
        numbers.len() == all.len() && numbers.iter().all(|number| document.record(*number).is_some_and(|(kind, _)| kind == SHEET))
    };
    let lists = document.records().filter(|(kind, _)| *kind == DOCUMENT).flat_map(|(_, record)| {
        (0..record.len()).filter_map(|at| references(&mut Reader::new(record, at)))
    });
    match lists.into_iter().find(|numbers| !numbers.is_empty() && is_list(numbers)) {
        Some(numbers) => numbers.into_iter().filter_map(|number| document.record(number)).collect(),
        None => all,
    }
}

/// The name of a sheet, which is the last text of its record.
fn title(record: &[u8]) -> Option<String> {
    const LONGEST: usize = 255;
    // What follows depends on the version.
    [8, 4].into_iter().find_map(|after| {
        let end = record.len().checked_sub(after)?;
        let start = (1..=LONGEST).filter_map(|length| end.checked_sub(2 * length)).find(|start| {
            start.checked_sub(4).and_then(|at| u32_at(record, at)).is_some_and(|length| length as usize == (end - start) / 2)
        })?;
        Some(utf16(&record[start..end])).filter(|name| !name.chars().any(char::is_control))
    })
}

