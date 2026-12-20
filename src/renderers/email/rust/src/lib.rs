//! Email engine of UniView: `.eml` and `.msg`, and what is related to them:
//! `winmail.dat`, `.mbox`, `.emlx`, and the rich text of Outlook.

// Ranges are meant as ranges, also when a list has only one.
#![allow(clippy::single_range_in_vec_init)]

mod charset;
mod date;
mod header;
mod html;
mod json;
mod mailbox;
mod mapi;
mod message;
mod mime;
mod msg;
mod rtf;
mod smime;
mod tnef;
mod transfer;

pub use json::describe;
pub use mailbox::Mailbox;
pub use message::{Address, Attachment, Detail, Message};
pub use rtf::{convert as convert_rtf, Converted};

use std::cell::RefCell;

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(message: &str);
}

/// A panic ends the engine with no more than "unreachable" otherwise.
#[wasm_bindgen(start)]
pub fn report_panics() {
    std::panic::set_hook(Box::new(|info| console_error(&format!("UniView email engine: {info}"))));
}

thread_local! {
    /// Opened files; a closed one leaves its place to the next.
    static OPEN: RefCell<Vec<Option<Mailbox>>> = const { RefCell::new(Vec::new()) };
}

fn with<T>(file: usize, use_it: impl FnOnce(&mut Mailbox) -> T) -> Result<T, String> {
    OPEN.with_borrow_mut(|open| match open.get_mut(file) {
        Some(Some(mailbox)) => Ok(use_it(mailbox)),
        _ => Err("This email was closed.".to_owned()),
    })
}

/// Open a file and give its number, by which the other functions know it.
#[wasm_bindgen]
pub fn open(data: Vec<u8>) -> Result<usize, String> {
    let mailbox = Mailbox::open(data)?;
    Ok(OPEN.with_borrow_mut(|open| {
        let place = open.iter().position(Option::is_none).unwrap_or(open.len());
        if place == open.len() {
            open.push(None);
        }
        open[place] = Some(mailbox);
        place
    }))
}

/// How many messages the file has: one, except in an mbox file.
#[wasm_bindgen]
pub fn count(file: usize) -> Result<usize, String> {
    with(file, |mailbox| mailbox.count())
}

/// A message: its description as JSON, its HTML and its text.
#[wasm_bindgen]
pub fn message(file: usize, number: usize) -> Result<js_sys::Array, String> {
    with(file, |mailbox| {
        let message = mailbox.message(number);
        let text = |text: &Option<String>| text.as_deref().map_or(JsValue::UNDEFINED, JsValue::from_str);
        js_sys::Array::of3(&JsValue::from_str(&describe(message)), &text(&message.html), &text(&message.text))
    })
}

/// The bytes of an attachment.
#[wasm_bindgen]
pub fn attachment(file: usize, number: usize, index: usize) -> Result<Vec<u8>, String> {
    with(file, |mailbox| mailbox.message(number).attachments.get(index).map(|attachment| attachment.content.read()))?
        .ok_or_else(|| "This message has no such attachment.".to_owned())
}

/// A document in RTF as HTML.
#[wasm_bindgen]
pub fn rich_text(data: &[u8]) -> Result<String, String> {
    if !data.trim_ascii_start().starts_with(b"{\\rtf") {
        return Err("[damaged] This is not an RTF document.".to_owned());
    }
    Ok(match convert_rtf(data) {
        Converted::Html(html) => html,
        Converted::Text(text) => {
            let mut html = "<pre>".to_owned();
            html::push_escaped(&mut html, &text);
            html + "</pre>"
        }
    })
}

/// Forget a file.
#[wasm_bindgen]
pub fn close(file: usize) {
    OPEN.with_borrow_mut(|open| {
        if let Some(place) = open.get_mut(file) {
            *place = None;
        }
    });
}
