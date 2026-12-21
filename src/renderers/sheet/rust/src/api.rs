//! What the worker of the viewer calls.

use std::collections::HashMap;

use js_sys::{Object, Reflect, Uint32Array, Uint8Array};
use uniview_text::{BrowserFonts, Fonts, JsMeasurer};
use wasm_bindgen::prelude::*;

use crate::document::Document;
use crate::grid::Range;
use crate::open::open;

fn object(fields: &[(&str, JsValue)]) -> JsValue {
    let object = Object::new();
    for (name, value) in fields {
        // Setting a field of a plain object cannot fail.
        let _ = Reflect::set(&object, &(*name).into(), value);
    }
    object.into()
}

#[wasm_bindgen]
pub struct Engine {
    fonts: Fonts,
    documents: HashMap<u32, Document>,
    /// A large file that is on its way.
    added: Vec<u8>,
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new(measurer: JsMeasurer) -> Engine {
        Engine { fonts: Fonts::new(Box::new(BrowserFonts(measurer))), documents: HashMap::new(), added: Vec::new() }
    }

    /// Open a file as the document with the number `doc`, which must be closed
    /// one day. `now` is the time as a serial number.
    pub fn open(&mut self, doc: u32, data: Vec<u8>, kind: &str, password: Option<String>, now: f64) -> Result<(), String> {
        let (book, source) = open(data, kind, password.as_deref())?;
        let document = Document::new(book, source, now, &mut self.fonts);
        self.documents.insert(doc, document);
        Ok(())
    }

    /// A file of so many bytes comes piece by piece; 0 when it does not come after all.
    pub fn expect(&mut self, size: usize) -> Result<(), String> {
        self.added = Vec::new();
        self.added.try_reserve_exact(size).map_err(|_| "There is not enough memory for this file.".into())
    }

    pub fn add(&mut self, piece: &[u8]) {
        self.added.extend_from_slice(piece);
    }

    /// Open the file that was added.
    pub fn open_added(&mut self, doc: u32, kind: &str, now: f64) -> Result<(), String> {
        let data = std::mem::take(&mut self.added);
        self.open(doc, data, kind, None, now)
    }

    pub fn close(&mut self, doc: u32) {
        self.documents.remove(&doc);
    }

    /// The sheet to show first when `wanted` is asked for.
    pub fn first(&self, doc: u32, wanted: u32) -> u32 {
        self.documents.get(&doc).map_or(0, |d| d.first(wanted as usize) as u32)
    }

    /// Names of the sheets, as JSON.
    pub fn sheets(&self, doc: u32) -> String {
        self.documents.get(&doc).map_or("[]".into(), Document::list)
    }

    /// Read a sheet's first rows if needed, and tell about it as JSON.
    pub fn head(&mut self, doc: u32, sheet: u32) -> String {
        let Some(document) = self.documents.get_mut(&doc) else { return "null".into() };
        document.head(sheet as usize, &mut self.fonts)
    }

    /// Read some more rows: about a millisecond. True when all are read.
    pub fn more(&mut self, doc: u32, sheet: u32) -> bool {
        self.documents.get_mut(&doc).is_none_or(|d| d.more(sheet as usize, &mut self.fonts))
    }

    /// Rows that are read by now; infinite when that is all of them.
    pub fn read_rows(&self, doc: u32, sheet: u32) -> f64 {
        self.documents.get(&doc).map_or(f64::INFINITY, |d| d.read_rows(sheet as usize))
    }

    /// Row heights: pairs of a first row and the pixels from there on.
    pub fn heights(&self, doc: u32, sheet: u32) -> Vec<u32> {
        self.documents.get(&doc).map_or(Vec::new(), |d| d.heights(sheet as usize))
    }

    /// Merged areas, four numbers each.
    pub fn merges(&self, doc: u32, sheet: u32) -> Vec<u32> {
        self.documents.get(&doc).map_or(Vec::new(), |d| d.merges(sheet as usize))
    }

    /// The cells from row `r0` and column `c0` to `r1` and `c1`; `known` looks
    /// are not sent again.
    #[allow(clippy::too_many_arguments)]
    pub fn tile(&mut self, doc: u32, sheet: u32, r0: u32, c0: u32, r1: u32, c1: u32, known: u32) -> Vec<u8> {
        let Some(document) = self.documents.get_mut(&doc) else { return Vec::new() };
        document.tile(sheet as usize, Range { r0, c0, r1, c1 }, known as usize, &mut self.fonts)
    }

    /// The complete text of a cell.
    pub fn cell(&mut self, doc: u32, sheet: u32, row: u32, col: u32) -> String {
        self.documents.get_mut(&doc).map_or(String::new(), |d| d.cell(sheet as usize, row, col))
    }

    /// A range as text with tabs between the cells.
    pub fn copy(&mut self, doc: u32, sheet: u32, r0: u32, c0: u32, r1: u32, c1: u32) -> String {
        self.documents.get_mut(&doc).map_or(String::new(), |d| d.copy(sheet as usize, Range { r0, c0, r1, c1 }))
    }

    /// The display list of a drawing of a sheet in a box of this size, in
    /// pixels at 100 %: `{ words, text }`.
    pub fn drawing(&mut self, doc: u32, sheet: u32, number: u32, width: f32, height: f32) -> JsValue {
        let drawn = self.documents.get_mut(&doc).map(|d| d.draw(sheet as usize, number as usize, (width, height), &mut self.fonts));
        let list = drawn.unwrap_or_default().finish();
        object(&[("words", Uint32Array::from(&list.words[..]).into()), ("text", list.text.into())])
    }

    /// A picture that a display list names: `{ type, bytes, width, height }`,
    /// or `null` if it cannot be shown.
    pub fn picture(&self, doc: u32, number: u32) -> JsValue {
        let Some(file) = self.documents.get(&doc).and_then(|document| document.picture(number)) else { return JsValue::NULL };
        object(&[
            ("type", file.mime.into()),
            ("bytes", Uint8Array::from(&file.bytes[..]).into()),
            ("width", file.width.into()),
            ("height", file.height.into()),
        ])
    }

    /// Sheet, rows and columns that a link within the workbook leads to.
    pub fn place(&self, doc: u32, text: &str, from: u32) -> Option<Vec<u32>> {
        self.documents.get(&doc)?.place(text, from as usize).map(|place| place.to_vec())
    }
}
