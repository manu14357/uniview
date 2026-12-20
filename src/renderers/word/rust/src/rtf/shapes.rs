//! Pictures and shapes. RTF names the properties that `.doc` files number, so
//! both are kept, and painted, in the same way.

use super::look::twips;
use crate::model::*;
use crate::old::{self, alone, record, OldShape};
use std::rc::Rc;
use uniview_drawing::data::Data;
use uniview_drawing::escher::Record;
use uniview_drawing::media::probe;

/// Numbers in a list of points.
const MOST_NUMBERS: usize = 200_000;

/// What the text of a property means.
#[derive(Clone, Copy)]
enum Kind {
    Number,
    /// A bit of the property that says yes or no to several things.
    Flag(u32),
    List,
    Text,
}

/// The properties that count for how shapes look, by their names.
const NAMES: &[(&str, u16, Kind)] = &[
    ("rotation", 0x004, Kind::Number),
    ("dxTextLeft", 0x081, Kind::Number),
    ("dyTextTop", 0x082, Kind::Number),
    ("dxTextRight", 0x083, Kind::Number),
    ("dyTextBottom", 0x084, Kind::Number),
    ("WrapText", 0x085, Kind::Number),
    ("anchorText", 0x087, Kind::Number),
    ("txflTextFlow", 0x088, Kind::Number),
    ("fFitShapeToText", 0x0BF, Kind::Flag(0x2)),
    ("gtextUNICODE", 0x0C0, Kind::Text),
    ("gtextAlign", 0x0C2, Kind::Number),
    ("gtextSize", 0x0C3, Kind::Number),
    ("gtextSpacing", 0x0C4, Kind::Number),
    ("gtextFont", 0x0C5, Kind::Text),
    ("gtextFItalic", 0x0FF, Kind::Flag(0x10)),
    ("gtextFBold", 0x0FF, Kind::Flag(0x20)),
    ("gtextFBestFit", 0x0FF, Kind::Flag(0x100)),
    ("gtextFShrinkFit", 0x0FF, Kind::Flag(0x200)),
    ("gtextFStretch", 0x0FF, Kind::Flag(0x400)),
    ("gtextFVertical", 0x0FF, Kind::Flag(0x2000)),
    ("fGtext", 0x0FF, Kind::Flag(0x4000)),
    ("cropFromTop", 0x100, Kind::Number),
    ("cropFromBottom", 0x101, Kind::Number),
    ("cropFromLeft", 0x102, Kind::Number),
    ("cropFromRight", 0x103, Kind::Number),
    ("pictureTransparent", 0x107, Kind::Number),
    ("pictureContrast", 0x108, Kind::Number),
    ("pictureBrightness", 0x109, Kind::Number),
    ("fPictureGray", 0x13F, Kind::Flag(0x4)),
    ("fPictureBiLevel", 0x13F, Kind::Flag(0x2)),
    ("geoLeft", 0x140, Kind::Number),
    ("geoTop", 0x141, Kind::Number),
    ("geoRight", 0x142, Kind::Number),
    ("geoBottom", 0x143, Kind::Number),
    ("shapePath", 0x144, Kind::Number),
    ("pVertices", 0x145, Kind::List),
    ("pSegmentInfo", 0x146, Kind::List),
    ("adjustValue", 0x147, Kind::Number),
    ("adjust2Value", 0x148, Kind::Number),
    ("adjust3Value", 0x149, Kind::Number),
    ("adjust4Value", 0x14A, Kind::Number),
    ("adjust5Value", 0x14B, Kind::Number),
    ("adjust6Value", 0x14C, Kind::Number),
    ("adjust7Value", 0x14D, Kind::Number),
    ("adjust8Value", 0x14E, Kind::Number),
    ("fillType", 0x180, Kind::Number),
    ("fillColor", 0x181, Kind::Number),
    ("fillOpacity", 0x182, Kind::Number),
    ("fillBackColor", 0x183, Kind::Number),
    ("fillBackOpacity", 0x184, Kind::Number),
    ("fillAngle", 0x18B, Kind::Number),
    ("fillFocus", 0x18C, Kind::Number),
    ("fillToLeft", 0x18D, Kind::Number),
    ("fillToTop", 0x18E, Kind::Number),
    ("fillToRight", 0x18F, Kind::Number),
    ("fillToBottom", 0x190, Kind::Number),
    ("fillShadeColors", 0x197, Kind::List),
    ("fFilled", 0x1BF, Kind::Flag(0x10)),
    ("lineColor", 0x1C0, Kind::Number),
    ("lineOpacity", 0x1C1, Kind::Number),
    ("lineWidth", 0x1CB, Kind::Number),
    ("lineStyle", 0x1CD, Kind::Number),
    ("lineDashing", 0x1CE, Kind::Number),
    ("lineStartArrowhead", 0x1D0, Kind::Number),
    ("lineEndArrowhead", 0x1D1, Kind::Number),
    ("lineStartArrowWidth", 0x1D2, Kind::Number),
    ("lineStartArrowLength", 0x1D3, Kind::Number),
    ("lineEndArrowWidth", 0x1D4, Kind::Number),
    ("lineEndArrowLength", 0x1D5, Kind::Number),
    ("lineJoinStyle", 0x1D6, Kind::Number),
    ("lineEndCapStyle", 0x1D7, Kind::Number),
    ("fLine", 0x1FF, Kind::Flag(0x8)),
    ("shadowType", 0x200, Kind::Number),
    ("shadowColor", 0x201, Kind::Number),
    ("shadowOpacity", 0x204, Kind::Number),
    ("shadowOffsetX", 0x205, Kind::Number),
    ("shadowOffsetY", 0x206, Kind::Number),
    ("fShadow", 0x23F, Kind::Flag(0x2)),
    ("pWrapPolygonVertices", 0x383, Kind::List),
    ("dxWrapDistLeft", 0x384, Kind::Number),
    ("dyWrapDistTop", 0x385, Kind::Number),
    ("dxWrapDistRight", 0x386, Kind::Number),
    ("dyWrapDistBottom", 0x387, Kind::Number),
    ("posh", 0x38F, Kind::Number),
    ("posrelh", 0x390, Kind::Number),
    ("posv", 0x391, Kind::Number),
    ("posrelv", 0x392, Kind::Number),
    ("pctHR", 0x393, Kind::Number),
    ("alignHR", 0x394, Kind::Number),
    ("dxHeightHR", 0x395, Kind::Number),
    ("dxWidthHR", 0x396, Kind::Number),
    ("fHidden", 0x3BF, Kind::Flag(0x2)),
    ("fBehindDocument", 0x3BF, Kind::Flag(0x20)),
    ("fHorizRule", 0x3BF, Kind::Flag(0x800)),
    ("fNoshadeHR", 0x3BF, Kind::Flag(0x1000)),
    ("pctHoriz", 0x7C0, Kind::Number),
    ("pctVert", 0x7C1, Kind::Number),
    ("pctHorizPos", 0x7C2, Kind::Number),
    ("pctVertPos", 0x7C3, Kind::Number),
    ("sizerelh", 0x7C4, Kind::Number),
    ("sizerelv", 0x7C5, Kind::Number),
];

#[derive(Default)]
struct Value {
    number: u32,
    data: Vec<u8>,
}

/// A shape as far as it was read.
#[derive(Default)]
pub struct Draft {
    /// Left, top, right and bottom, in twips.
    place: [i32; 4],
    /// Its edges in the group around it, and those of the shapes inside.
    inside: [i32; 4],
    inner: [i32; 4],
    /// The fields of its `Spa`.
    flags: u16,
    order: i32,
    kind: u16,
    is_group: bool,
    flip: u32,
    props: Vec<(u16, Value)>,
    /// The pictures it uses, with the property that names them.
    pictures: Vec<(u16, Vec<u8>)>,
    pub text: Option<Rc<Vec<Block>>>,
    pub children: Vec<Draft>,
    /// It is one of Word 6, whose `place` is its corner and size.
    is_old: bool,
    /// Where the ends of a line are, across and down.
    points: [Vec<i32>; 2],
}

impl Draft {
    pub fn new(is_group: bool) -> Draft {
        // Beside the column and the paragraph, unless it says something else.
        Draft { is_group, flags: 2 << 1 | 2 << 3, ..Draft::default() }
    }

    /// A control word of the shape itself.
    pub fn word(&mut self, name: &str, number: Option<i32>) -> bool {
        let value = number.unwrap_or(0);
        let mut bits = |at: u16, size: u16, value: i32| {
            let mask = (1 << size) - 1;
            self.flags = self.flags & !(mask << at) | (value.clamp(0, i32::from(mask)) as u16) << at;
        };
        match name {
            "shpleft" | "dpx" => self.place[0] = value,
            "shptop" | "dpy" => self.place[1] = value,
            "shpright" => self.place[2] = value,
            "shpbottom" => self.place[3] = value,
            "shpz" => self.order = value,
            "shpbxmargin" => bits(1, 2, 0),
            "shpbxpage" => bits(1, 2, 1),
            "shpbxcolumn" => bits(1, 2, 2),
            "shpbymargin" => bits(3, 2, 0),
            "shpbypage" => bits(3, 2, 1),
            "shpbypara" => bits(3, 2, 2),
            "shpwr" => bits(5, 4, value),
            "shpwrk" => bits(9, 4, value),
            "shpfblwtxt" => bits(14, 1, value),
            _ => return self.old_word(name, value),
        }
        true
    }

    /// A drawing of Word 6, which other words describe.
    pub fn old() -> Draft {
        let mut draft = Draft::new(false);
        (draft.is_old, draft.kind) = (true, 1);
        // Beside the page, and text runs over it.
        draft.flags = 1 << 1 | 1 << 3 | 3 << 5;
        draft.property("fFilled", "0");
        draft
    }

    fn old_word(&mut self, name: &str, value: i32) -> bool {
        if !self.is_old {
            return false;
        }
        let mut bits = |at: u16, value: u16| self.flags = self.flags & !(3 << at) | value << at;
        let part = value.clamp(0, 255) as u32;
        match name {
            "dobxmargin" => bits(1, 0),
            "dobxpage" => bits(1, 1),
            "dobxcolumn" => bits(1, 2),
            "dobymargin" => bits(3, 0),
            "dobypage" => bits(3, 1),
            "dobypara" => bits(3, 2),
            "dodhgt" => self.order = value,
            "dprect" => self.kind = 1,
            "dproundr" => self.kind = 2,
            "dpellipse" => self.kind = 3,
            "dpline" => self.kind = 20,
            "dptxbx" => self.kind = 202,
            "dpxsize" => self.place[2] = value,
            "dpysize" => self.place[3] = value,
            // A line runs from its first point to the second one.
            "dpptx" => self.points[0].push(value),
            "dppty" => self.points[1].push(value),
            "dplinew" => self.set(0x1CB, value.clamp(0, 10_000) as u32 * 635),
            "dplinecor" => self.value(0x1C0).number |= part,
            "dplinecog" => self.value(0x1C0).number |= part << 8,
            "dplinecob" => self.value(0x1C0).number |= part << 16,
            "dplinehollow" => self.property("fLine", "0"),
            "dpfillbgcr" => self.value(0x181).number |= part,
            "dpfillbgcg" => self.value(0x181).number |= part << 8,
            "dpfillbgcb" => self.value(0x181).number |= part << 16,
            "dpfillpat" if value > 0 => self.property("fFilled", "1"),
            _ => return false,
        }
        true
    }

    /// The edges of a drawing of Word 6, which says where it starts and its size.
    fn settle(&mut self) {
        let [x, y, width, height] = self.place;
        self.place = [x, y, x.saturating_add(width), y.saturating_add(height)];
        if let ([x0, x1, ..], [y0, y1, ..]) = (&self.points[0][..], &self.points[1][..]) {
            if (x0 < x1) != (y0 < y1) && x0 != x1 && y0 != y1 {
                self.flip |= 0x80;
            }
        }
    }

    /// A property: its name and what it is.
    pub fn property(&mut self, name: &str, text: &str) {
        let number = text.trim().parse::<i64>().unwrap_or(0).clamp(i64::from(i32::MIN), i64::from(u32::MAX));
        let place = number as i32;
        match name {
            "shapeType" => self.kind = u16::try_from(number).unwrap_or(0),
            "fFlipH" | "fRelFlipH" => self.flip |= if number == 1 { 0x40 } else { 0 },
            "fFlipV" | "fRelFlipV" => self.flip |= if number == 1 { 0x80 } else { 0 },
            "relLeft" => self.inside[0] = place,
            "relTop" => self.inside[1] = place,
            "relRight" => self.inside[2] = place,
            "relBottom" => self.inside[3] = place,
            "groupLeft" => self.inner[0] = place,
            "groupTop" => self.inner[1] = place,
            "groupRight" => self.inner[2] = place,
            "groupBottom" => self.inner[3] = place,
            // Shapes in a group turn on their own.
            "relRotation" => self.set(0x004, number as u32),
            _ => {
                let Some((_, id, kind)) = NAMES.iter().find(|(known, ..)| *known == name) else { return };
                match kind {
                    Kind::Number => self.set(*id, number as u32),
                    Kind::Flag(bit) => {
                        let value = self.value(*id);
                        value.number = value.number & !bit | if number != 0 { *bit } else { 0 } | bit << 16;
                    }
                    Kind::List => self.value(*id).data = list(text),
                    Kind::Text => {
                        self.value(*id).data = text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
                    }
                }
            }
        }
    }

    fn value(&mut self, id: u16) -> &mut Value {
        let at = self.props.iter().position(|(known, _)| *known == id).unwrap_or_else(|| {
            self.props.push((id, Value::default()));
            self.props.len() - 1
        });
        &mut self.props[at].1
    }

    fn set(&mut self, id: u16, number: u32) {
        self.value(id).number = number;
    }

    /// The picture in the property with this name.
    pub fn picture(&mut self, name: &str, picture: Vec<u8>) {
        let id = match name {
            "pib" => 0x104,
            "fillBlip" => 0x186,
            "lineFillBlip" => 0x1C5,
            _ => return,
        };
        self.pictures.push((id, picture));
    }

    /// The record of the shape. Its pictures go to `pictures`, its texts to
    /// `texts`, by the number that the shape gets.
    fn build(&mut self, inside: bool, pictures: &mut Vec<Vec<u8>>, texts: &mut Vec<(u32, Rc<Vec<Block>>)>, next: &mut u32) -> Vec<u8> {
        let id = *next;
        *next += 1;
        texts.extend(self.text.take().map(|text| (id, text)));
        for (property, picture) in std::mem::take(&mut self.pictures) {
            pictures.push(picture);
            self.set(property | 0x4000, pictures.len() as u32);
        }
        let rect = |edges: [i32; 4]| edges.map(i32::to_le_bytes).concat();
        let flags = self.flip | u32::from(self.is_group) | u32::from(inside) << 1 | 0xA00;
        let mut parts = Vec::new();
        if self.is_group {
            parts.extend(record(1, 0xF009, &rect(self.inner)));
        }
        parts.extend(record(self.kind << 4 | 2, 0xF00A, &[id.to_le_bytes(), flags.to_le_bytes()].concat()));
        let (mut heads, mut rest): (Vec<u8>, Vec<u8>) = Default::default();
        for (property, value) in &self.props {
            let is_long = !value.data.is_empty();
            let number = if is_long { value.data.len() as u32 } else { value.number };
            heads.extend((property | u16::from(is_long) << 15).to_le_bytes());
            heads.extend(number.to_le_bytes());
            rest.extend(&value.data);
        }
        heads.extend(rest);
        parts.extend(record((self.props.len() as u16) << 4 | 3, 0xF00B, &heads));
        if inside {
            parts.extend(record(0, 0xF00F, &rect(self.inside)));
        }
        let own = record(0xF, 0xF004, &parts);
        if !self.is_group {
            return own;
        }
        let mut all = own;
        for child in &mut self.children {
            all.extend(child.build(true, pictures, texts, next));
        }
        record(0xF, 0xF003, &all)
    }

    /// The shape beside the text. The bytes of its pictures go to `data`.
    pub fn anchor(mut self, data: &mut Vec<u8>) -> Option<Anchor> {
        if self.is_old {
            self.settle();
        }
        let (mut pictures, mut texts) = (Vec::new(), Vec::new());
        let built = self.build(false, &mut pictures, &mut texts, &mut 1);
        let shape = alone(Record::at(Data(&built), 0)?);
        let place = [&1u32.to_le_bytes()[..], &self.place.map(i32::to_le_bytes).concat(), &self.flags.to_le_bytes(), &[0; 4]].concat();
        let mut anchor = old::anchor(&shape, i64::from(self.order), Data(&place), &mut |shape| {
            let at = texts.iter().position(|(id, _)| *id == shape.id)?;
            Some(TextBox { blocks: texts.swap_remove(at).1, ..old::text_box(&shape.props) })
        })?;
        if let Graphic::Old(old) = &mut anchor.drawing.graphic {
            old.pictures = Some(stored(&pictures, data));
        }
        Some(anchor)
    }

    /// The fill of a shape that stands for the page.
    pub fn fill(&self) -> Option<crate::props::Rgb> {
        let (_, value) = self.props.iter().find(|(id, _)| *id == 0x181)?;
        let [red, green, blue, scheme] = value.number.to_le_bytes();
        (scheme == 0).then_some(crate::props::Rgb(red, green, blue))
    }
}

/// Keeps pictures together: where they are in `data`.
fn stored(pictures: &[Vec<u8>], data: &mut Vec<u8>) -> (usize, usize) {
    // Pictures are found by where they start, so no two start at one place.
    let at = data.len();
    pictures.iter().for_each(|picture| data.extend(picture));
    if data.len() == at {
        data.push(0);
        return (at, 0);
    }
    (at, data.len() - at)
}

/// `8;2;(0,1);(2,3)`: the size of an item in bytes, how many there are, and
/// the items.
fn list(text: &str) -> Vec<u8> {
    let mut parts = text.splitn(3, ';');
    let size = parts.next().and_then(|size| size.trim().parse::<usize>().ok()).unwrap_or(0);
    let items = parts.nth(1).unwrap_or_default();
    let mut count = 0usize;
    let mut out = vec![0; 6];
    for item in items.split(';').filter(|item| !item.trim().is_empty()).take(MOST_NUMBERS.min(0xFFFF)) {
        let numbers = item.trim().trim_matches(|c| c == '(' || c == ')').split(',');
        let numbers: Vec<i64> = numbers.map(|number| number.trim().parse().unwrap_or(0)).collect();
        let each = size / numbers.len();
        if !matches!(each, 2 | 4) {
            return Vec::new();
        }
        numbers.iter().for_each(|number| out.extend(&number.to_le_bytes()[..each]));
        count += 1;
    }
    for (at, number) in [count, count, size].into_iter().enumerate() {
        out[at * 2..at * 2 + 2].copy_from_slice(&(number as u16).to_le_bytes());
    }
    if count > 0 { out } else { Vec::new() }
}

/// A picture as far as it was read.
#[derive(Default)]
pub struct Picture {
    /// Kind of the record that holds it.
    kind: u16,
    bytes: Vec<u8>,
    half: Option<u8>,
    size: [i32; 2],
    goal: [i32; 2],
    scale: [i32; 2],
    /// Cut off at the left, top, right and bottom, in twips.
    crop: [i32; 4],
    pub draft: Draft,
}

impl Picture {
    pub fn new() -> Picture {
        Picture { scale: [100; 2], draft: Draft { kind: 75, ..Draft::new(false) }, ..Picture::default() }
    }

    pub fn word(&mut self, name: &str, number: Option<i32>) -> bool {
        let value = number.unwrap_or(0);
        match name {
            "pngblip" => self.kind = 0xF01E,
            "jpegblip" => self.kind = 0xF01D,
            "emfblip" => self.kind = 0xF01A,
            "wmetafile" => self.kind = 0xF01B,
            "dibitmap" => self.kind = 0xF01F,
            "picw" => self.size[0] = value,
            "pich" => self.size[1] = value,
            "picwgoal" => self.goal[0] = value,
            "pichgoal" => self.goal[1] = value,
            "picscalex" => self.scale[0] = value,
            "picscaley" => self.scale[1] = value,
            "piccropl" => self.crop[0] = value,
            "piccropt" => self.crop[1] = value,
            "piccropr" => self.crop[2] = value,
            "piccropb" => self.crop[3] = value,
            _ => return false,
        }
        true
    }

    /// Two digits for each byte; spaces and lines do not count.
    pub fn digits(&mut self, text: &[u8]) {
        self.bytes.reserve(text.len() / 2);
        for digit in text.iter().filter_map(|byte| super::token::hex(*byte)) {
            match self.half.take() {
                Some(high) => self.bytes.push(high << 4 | digit),
                None => self.half = Some(digit),
            }
        }
    }

    pub fn binary(&mut self, bytes: &[u8]) {
        self.bytes.extend(bytes);
    }

    /// The picture as a record, as `.doc` files keep it.
    pub fn record(&mut self) -> Option<Vec<u8>> {
        let bytes = std::mem::take(&mut self.bytes);
        if bytes.is_empty() {
            return None;
        }
        // Some programs name another kind than the one that follows.
        let kind = match &bytes[..] {
            [0x89, b'P', b'N', b'G', ..] => 0xF01E,
            [0xFF, 0xD8, 0xFF, ..] => 0xF01D,
            _ => self.kind,
        };
        Some(match kind {
            0xF01A | 0xF01B => {
                let mut head = vec![0; 50];
                head[44..48].copy_from_slice(&(bytes.len() as u32).to_le_bytes());
                (head[48], head[49]) = (0xFE, 0xFE); // not packed
                record(if kind == 0xF01A { 0x3D40 } else { 0x2160 }, kind, &[head, bytes].concat())
            }
            0xF01D | 0xF01E | 0xF01F => {
                let head = match kind {
                    0xF01D => 0x46A0,
                    0xF01E => 0x6E00,
                    _ => 0x7A80,
                };
                record(head, kind, &[&[0; 17][..], &bytes].concat())
            }
            _ => return None,
        })
    }

    /// The picture that stands in the line.
    pub fn drawing(mut self, data: &mut Vec<u8>) -> Option<Drawing> {
        let is_metafile = matches!(self.kind, 0xF01A | 0xF01B);
        let dots = probe(&self.bytes);
        let natural = |side: usize| match (self.goal[side], self.size[side]) {
            (goal, _) if goal > 0 => goal as f32,
            // In hundredths of a millimetre, or in dots.
            (_, size) if size > 0 && is_metafile => size as f32 / 2540.0 * 1440.0,
            (_, size) if size > 0 => size as f32 * 15.0,
            _ => [dots.width, dots.height][side] as f32 * 15.0,
        };
        let whole = [natural(0), natural(1)];
        let picture = self.record()?;
        let mut size = [0.0; 2];
        for side in 0..2 {
            let crop = [self.crop[side], self.crop[side + 2]].map(|crop| crop as f32 / whole[side].max(1.0));
            for (id, crop) in [[0x102, 0x103], [0x100, 0x101]][side].into_iter().zip(crop) {
                if crop != 0.0 {
                    self.draft.set(id, (crop * 65536.0) as i32 as u32);
                }
            }
            let shown = (1.0 - crop[0] - crop[1]).max(0.0);
            size[side] = (whole[side] / 20.0 * shown * self.scale[side] as f32 / 100.0).clamp(0.0, 10_000.0);
        }
        self.draft.picture("pib", picture);
        let mut pictures = Vec::new();
        let built = self.draft.build(false, &mut pictures, &mut Vec::new(), &mut 1);
        let old = OldShape {
            record: alone(Record::at(Data(&built), 0)?),
            pictures: Some(stored(&pictures, data)),
            texts: Vec::new(),
        };
        let [width, height] = size;
        (width > 0.0 && height > 0.0).then(|| Drawing { width, height, graphic: Graphic::Old(old), ..Drawing::default() })
    }

    /// A line across the page is written as a picture without a picture.
    pub fn rule(&self) -> Option<Drawing> {
        let value = |id| self.draft.props.iter().find(|(known, _)| *known == id).map(|(_, value)| value.number);
        if value(0x3BF)? & 0x800 == 0 {
            return None;
        }
        let height = value(0x395).map_or(1.5, |height| twips(Some(height as i32))).clamp(0.75, 1000.0);
        let color = self.draft.fill().filter(|_| value(0x3BF).is_some_and(|flags| flags & 0x1000 != 0));
        let width = value(0x396).filter(|_| value(0x393).unwrap_or(0) == 0).map_or(0.0, |width| twips(Some(width as i32)));
        Some(Drawing { width, height, graphic: Graphic::Rule { color, height }, ..Drawing::default() })
    }
}
