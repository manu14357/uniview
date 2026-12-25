//! What the viewer draws of a sheet; see `CadScene` in `protocol.ts`.

use wasm_bindgen::prelude::*;

use crate::curves::P;
use crate::json::Json;

/// Vertex flag: the colour follows the background, as black does.
pub const FLAG_ADAPTIVE: u8 = 1;
/// Vertex flag: keeps the same contrast to the background as the lines.
pub const FLAG_LINEWORK: u8 = 4;
/// How far slanted letters lean over, in radians.
const SLANT: f64 = 0.21;

/// One line segment as the GPU reads it.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Segment {
    pub start: [f32; 2],
    pub end: [f32; 2],
    /// Distance along the line at each end, in dash units.
    pub dash: [f32; 2],
    pub rgba: [u8; 4],
    pub layer: u16,
    /// 1-based row of the pattern table, 0 for a solid line.
    pub pattern: u16,
    pub flags: u8,
    /// Hundredths of a millimetre.
    pub weight: u8,
    /// How far a curve turns over this chord of it.
    pub bend: i16,
}

/// One corner of a fill triangle.
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vertex {
    pub position: [f32; 2],
    pub rgba: [u8; 4],
    pub layer: u16,
    pub flags: u8,
    pub padding: u8,
}

const _: () = assert!(size_of::<Segment>() == 36 && size_of::<Vertex>() == 16);

/// Text for the browser to write with a font of the computer.
#[derive(Debug, Clone, PartialEq)]
pub struct Label {
    pub text: String,
    pub font: String,
    pub bold: bool,
    pub italic: bool,
    /// The start of the base line.
    pub at: P,
    /// The directions along the text and up, both of the length 1.
    pub axes: [P; 2],
    /// The height of a capital letter, and the size of the font.
    pub height: f64,
    pub em: f64,
    /// A factor for the width the font gives the text.
    pub width: f64,
    pub rgb: [u8; 3],
    pub layer: u16,
}

pub struct Picture {
    /// Left, bottom, right and top.
    pub corners: [f32; 4],
    pub file: Vec<u8>,
}

/// A drawn sheet. Each buffer can be taken once.
#[wasm_bindgen]
#[derive(Default)]
pub struct SheetScene {
    /// Half the width and height of the sheet in millimetres.
    pub(crate) half: [f64; 2],
    pub(crate) segments: Vec<Segment>,
    pub(crate) fills: Vec<Vertex>,
    pub(crate) pattern_elements: Vec<f32>,
    pub(crate) pattern_offsets: Vec<u32>,
    pub(crate) labels: Vec<Label>,
    pub(crate) layers: Vec<String>,
    pub(crate) pictures: Vec<Picture>,
    pub(crate) lines: usize,
    pub(crate) skipped: usize,
    /// What someone who looks at the sheet has to know.
    pub(crate) notes: Vec<String>,
}

fn label_json(json: &mut Json, label: &Label) {
    let [x, y] = label.at.map(|v| v as f32);
    let direction = |json: &mut Json, v: f64| {
        json.value(v as f32);
    };
    json.key("t").string(&label.text).key("f").string(&label.font).key("em").value(label.em as f32);
    json.key("x").value(x).key("y").value(y);
    json.key("ax").list(label.axes[0], direction).key("ay").list(label.axes[1], direction);
    json.key("h").value(label.height as f32).key("w").value(label.width as f32);
    if label.bold {
        json.key("b").value(true);
    }
    json.key("ha").value(0).key("va").value(0).key("ob").value(if label.italic { SLANT as f32 } else { 0.0 });
    json.key("bk").value(false).key("ud").value(false);
    json.key("c").list(label.rgb, |json, v| {
        json.value(v);
    });
    json.key("a7").value(label.rgb == [0; 3]).key("op").value(1).key("l").value(label.layer);
}

fn texts_json(texts: &[String]) -> String {
    let mut json = Json::default();
    json.list(texts, |json, text| {
        json.string(text);
    });
    json.finish()
}

/// Plain data without gaps between its fields.
trait Packed: Copy {}
impl Packed for Segment {}
impl Packed for Vertex {}

/// Copy items to a JavaScript array with a buffer of its own.
fn to_js<T: Packed>(items: Vec<T>) -> js_sys::Uint8Array {
    // SAFETY: `Packed` types have no padding, so all the bytes are initialised.
    let bytes = unsafe { std::slice::from_raw_parts(items.as_ptr().cast::<u8>(), std::mem::size_of_val(&items[..])) };
    js_sys::Uint8Array::from(bytes)
}

/// The same names as those of a compiled DWG layout.
#[wasm_bindgen]
impl SheetScene {
    pub fn origin(&self) -> Vec<f64> {
        self.half.to_vec()
    }
    /// The sheet, also when something is beside it.
    pub fn bounds(&self) -> Vec<f32> {
        let [x, y] = self.half.map(|side| side as f32);
        vec![-x, -y, x, y]
    }
    pub fn paper(&self) -> Vec<f32> {
        self.bounds()
    }
    pub fn segments(&mut self) -> js_sys::Uint8Array {
        to_js(std::mem::take(&mut self.segments))
    }
    pub fn points(&mut self) -> js_sys::Uint8Array {
        to_js(Vec::<Vertex>::new())
    }
    pub fn fills(&mut self) -> js_sys::Uint8Array {
        to_js(std::mem::take(&mut self.fills))
    }
    pub fn pattern_elements(&mut self) -> Vec<f32> {
        std::mem::take(&mut self.pattern_elements)
    }
    pub fn pattern_offsets(&mut self) -> Vec<u32> {
        std::mem::take(&mut self.pattern_offsets)
    }
    pub fn layer_names(&self) -> String {
        texts_json(&self.layers)
    }
    pub fn labels(&self) -> String {
        let mut json = Json::default();
        json.list(&self.labels, |json, label| {
            json.nested(|json| label_json(json, label));
        });
        json.finish()
    }
    pub fn notes(&self) -> String {
        texts_json(&self.notes)
    }
    pub fn stats(&self) -> String {
        let mut json = Json::object();
        json.key("strokes").value(self.lines).key("fills").value(self.fills.len() / 3);
        json.key("skipped").value(self.skipped).key("truncated").value(false);
        json.finish()
    }
    /// Left, bottom, right and top of every picture.
    pub fn picture_boxes(&self) -> Vec<f32> {
        self.pictures.iter().flat_map(|picture| picture.corners).collect()
    }
    pub fn picture(&mut self, index: usize) -> Vec<u8> {
        self.pictures.get_mut(index).map(|picture| std::mem::take(&mut picture.file)).unwrap_or_default()
    }
}
