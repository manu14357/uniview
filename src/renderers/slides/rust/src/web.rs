//! What the worker calls.

use std::collections::HashMap;

use js_sys::{Object, Reflect, Uint32Array, Uint8Array};
use uniview_drawing::Encoded;
use uniview_text::{BrowserFonts, Fonts, JsMeasurer};
use wasm_bindgen::prelude::*;

use crate::deck::Deck;

/// All open presentations, and the fonts they share.
#[wasm_bindgen]
pub struct Slides {
    fonts: Fonts,
    decks: HashMap<u32, Deck>,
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
    "[closed] This presentation was closed.".into()
}

#[wasm_bindgen]
impl Slides {
    #[wasm_bindgen(constructor)]
    pub fn new(measurer: JsMeasurer) -> Self {
        Self { fonts: crate::fonts(Box::new(BrowserFonts(measurer))), decks: HashMap::new(), next: 1 }
    }

    /// Open a file: `{ id, slides, width, height, title, author }`.
    pub fn open(&mut self, bytes: Vec<u8>, password: Option<String>) -> Result<JsValue, JsValue> {
        let deck = Deck::open(bytes, password.as_deref())?;
        let info = deck.info();
        let id = self.next;
        self.next += 1;
        self.decks.insert(id, deck);
        Ok(object(&[
            ("id", id.into()),
            ("slides", (info.slides as u32).into()),
            ("width", info.width.into()),
            ("height", info.height.into()),
            ("title", info.title.into()),
            ("author", info.author.into()),
        ]))
    }

    /// The display list of a slide: `{ words, text }`.
    pub fn slide(&mut self, id: u32, index: u32) -> Result<JsValue, JsValue> {
        let deck = self.decks.get(&id).ok_or_else(gone)?;
        let Encoded { words, text } = deck.slide(index as usize, &mut self.fonts);
        Ok(object(&[("words", Uint32Array::from(&words[..]).into()), ("text", text.into())]))
    }

    /// `{ type, bytes, width, height }`, or `null` if it cannot be shown.
    pub fn picture(&self, id: u32, number: u32) -> Result<JsValue, JsValue> {
        let deck = self.decks.get(&id).ok_or_else(gone)?;
        let Some(file) = deck.picture(number) else { return Ok(JsValue::NULL) };
        Ok(object(&[
            ("type", file.mime.into()),
            ("bytes", Uint8Array::from(&file.bytes[..]).into()),
            ("width", file.width.into()),
            ("height", file.height.into()),
        ]))
    }

    pub fn notes(&self, id: u32, index: u32) -> Result<String, JsValue> {
        Ok(self.decks.get(&id).ok_or_else(gone)?.notes(index as usize))
    }

    pub fn close(&mut self, id: u32) {
        self.decks.remove(&id);
    }
}
