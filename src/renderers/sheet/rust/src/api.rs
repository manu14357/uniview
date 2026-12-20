//! What the worker of the viewer calls.

use std::collections::HashMap;

use uniview_text::{BrowserFonts, Fonts, JsMeasurer};
use wasm_bindgen::prelude::*;

use crate::document::Document;
use crate::grid::Range;
use crate::open::open;

#[wasm_bindgen]
pub struct Engine {
    fonts: Fonts,
    documents: HashMap<u32, Document>,
    next: u32,
}

#[wasm_bindgen]
impl Engine {
    #[wasm_bindgen(constructor)]
    pub fn new(measurer: JsMeasurer) -> Engine {
        Engine { fonts: Fonts::new(Box::new(BrowserFonts(measurer))), documents: HashMap::new(), next: 1 }
    }

    /// Open a file. `now` is the time as a serial number. Gives the number of
    /// the document, which must be closed one day.
    pub fn open(&mut self, data: Vec<u8>, kind: &str, now: f64) -> Result<u32, String> {
        let (book, source) = open(data, kind)?;
        let document = Document::new(book, source, now, &mut self.fonts);
        let id = self.next;
        self.next += 1;
        self.documents.insert(id, document);
        Ok(id)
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

    /// The file of a picture.
    pub fn image(&self, doc: u32, number: u32) -> Option<Vec<u8>> {
        self.documents.get(&doc)?.image(number).map(|bytes| bytes.into_owned())
    }

    /// Sheet, rows and columns that a link within the workbook leads to.
    pub fn place(&self, doc: u32, text: &str, from: u32) -> Option<Vec<u32>> {
        self.documents.get(&doc)?.place(text, from as usize).map(|place| place.to_vec())
    }
}
