//! Measuring through the browser (see ../../measure.ts).

use crate::fonts::{LineMetrics, Measurer};
use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    /// `TextMeasurer` of measure.ts.
    pub type JsMeasurer;

    #[wasm_bindgen(method)]
    fn advances(this: &JsMeasurer, css: &str, bold: bool, italic: bool, texts: &str) -> Vec<f32>;

    #[wasm_bindgen(method, js_name = lineMetrics)]
    fn line_metrics(this: &JsMeasurer, css: &str, bold: bool, italic: bool) -> Vec<f32>;

    #[wasm_bindgen(method, js_name = wordEnds)]
    fn word_ends(this: &JsMeasurer, text: &str) -> Vec<u32>;
}

/// The fonts of the computer the page runs on.
pub struct BrowserFonts(pub JsMeasurer);

impl Measurer for BrowserFonts {
    fn advances(&mut self, css: &str, bold: bool, italic: bool, texts: &str, out: &mut Vec<f32>) {
        out.extend(self.0.advances(css, bold, italic, texts));
    }

    fn line_metrics(&mut self, css: &str, bold: bool, italic: bool) -> Option<LineMetrics> {
        match self.0.line_metrics(css, bold, italic)[..] {
            [ascent, descent] => Some(LineMetrics { ascent, descent, gap: 0.0 }),
            _ => None,
        }
    }

    fn word_ends(&mut self, text: &str) -> Vec<usize> {
        // JavaScript counts UTF-16 units.
        let mut ends = self.0.word_ends(text).into_iter().peekable();
        let mut units = 0;
        let mut found = Vec::new();
        for (at, c) in text.char_indices() {
            units += c.len_utf16() as u32;
            while ends.next_if(|end| *end <= units).is_some() {
                found.push(at + c.len_utf8());
            }
        }
        found.dedup();
        found
    }
}
