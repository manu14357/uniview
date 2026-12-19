//! What the worker calls.

use crate::file::WordFile;
use js_sys::{Float32Array, Object, Reflect, Uint32Array, Uint8Array};
use std::collections::HashMap;
use uniview_drawing::Encoded;
use uniview_text::{BrowserFonts, Fonts, JsMeasurer};
use wasm_bindgen::prelude::*;

/// All open documents, and the fonts they share.
#[wasm_bindgen]
pub struct Word {
    fonts: Fonts,
    files: HashMap<u32, WordFile>,
    next: u32,
}

fn object(fields: &[(&str, JsValue)]) -> JsValue {
    let object = Object::new();
    for (name, value) in fields {
        // Setting a field of a new object cannot fail.
        let _ = Reflect::set(&object, &(*name).into(), value);
    }
    object.into()
}

fn gone() -> JsValue {
    "[closed] This document was closed.".into()
}

#[wasm_bindgen]
impl Word {
    #[wasm_bindgen(constructor)]
    pub fn new(measurer: JsMeasurer) -> Self {
        Self { fonts: Fonts::new(Box::new(BrowserFonts(measurer))), files: HashMap::new(), next: 1 }
    }

    /// Open a file and lay out its first page: `{ id, title, author, savedPages }`.
    pub fn open(&mut self, bytes: Vec<u8>, password: Option<String>) -> Result<JsValue, JsValue> {
        let mut file = WordFile::open(bytes, password.as_deref())?;
        file.next_page(&mut self.fonts);
        let id = self.next;
        self.next += 1;
        let opened = object(&[
            ("id", id.into()),
            ("title", file.title.as_str().into()),
            ("author", file.author.as_str().into()),
            ("savedPages", file.saved_pages().unwrap_or(0).into()),
        ]);
        self.files.insert(id, file);
        Ok(opened)
    }

    /// Lay out one more page. `false`: all pages are there.
    #[wasm_bindgen(js_name = nextPage)]
    pub fn next_page(&mut self, id: u32) -> Result<bool, JsValue> {
        let file = self.files.get_mut(&id).ok_or_else(gone)?;
        Ok(file.next_page(&mut self.fonts))
    }

    /// Width, height and version of the pages from `first` on, one after the other.
    pub fn pages(&self, id: u32, first: u32) -> Result<Float32Array, JsValue> {
        let file = self.files.get(&id).ok_or_else(gone)?;
        let numbers: Vec<f32> =
            file.pages(first as usize).flat_map(|page| [page.width, page.height, page.version as f32]).collect();
        Ok(Float32Array::from(&numbers[..]))
    }

    /// The display list of a page: `{ words, text }`.
    pub fn draw(&mut self, id: u32, index: u32) -> Result<JsValue, JsValue> {
        let file = self.files.get_mut(&id).ok_or_else(gone)?;
        let Encoded { words, text } = file.draw(index as usize, &mut self.fonts);
        Ok(object(&[("words", Uint32Array::from(&words[..]).into()), ("text", text.into())]))
    }

    /// `{ type, bytes, width, height }`, or `null` if it cannot be shown.
    pub fn picture(&self, id: u32, number: u32) -> Result<JsValue, JsValue> {
        let file = self.files.get(&id).ok_or_else(gone)?;
        let Some(file) = file.picture(number) else { return Ok(JsValue::NULL) };
        Ok(object(&[
            ("type", file.mime.into()),
            ("bytes", Uint8Array::from(&file.bytes[..]).into()),
            ("width", file.width.into()),
            ("height", file.height.into()),
        ]))
    }

    pub fn close(&mut self, id: u32) {
        self.files.remove(&id);
    }
}
