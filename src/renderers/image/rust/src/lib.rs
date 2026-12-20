//! TIFF engine of UniView: everything scanners, plotters and cameras put into
//! TIFF files, drawn in pieces and in smaller sizes so that large scans show at once.

mod color;
mod document;
mod fax;
mod fax_codes;
mod file;
mod image;
mod jpeg;
mod lzw;
mod packbits;
mod shrink;
mod turn;

pub use document::{Document, Page, Picture};
pub use turn::Area;

use std::cell::RefCell;

use wasm_bindgen::prelude::*;

const DAMAGED: &str = "[damaged] This TIFF file is damaged and cannot be displayed.";

#[wasm_bindgen]
extern "C" {
    #[wasm_bindgen(js_namespace = console, js_name = error)]
    fn console_error(message: &str);
}

/// A panic ends the engine with no more than "unreachable" otherwise.
#[wasm_bindgen(start)]
pub fn report_panics() {
    std::panic::set_hook(Box::new(|info| console_error(&format!("UniView TIFF engine: {info}"))));
}

thread_local! {
    /// Opened files; a closed one leaves its place to the next.
    static OPEN: RefCell<Vec<Option<Document>>> = const { RefCell::new(Vec::new()) };
}

fn with<T>(file: usize, use_it: impl FnOnce(&mut Document) -> Result<T, String>) -> Result<T, String> {
    OPEN.with_borrow_mut(|open| match open.get_mut(file) {
        Some(Some(document)) => use_it(document),
        _ => Err("This image was closed.".to_owned()),
    })
}

/// Open a file and give its number, by which the other functions know it.
#[wasm_bindgen]
pub fn open(data: Vec<u8>) -> Result<usize, String> {
    let document = Document::open(data)?;
    Ok(OPEN.with_borrow_mut(|open| {
        let place = open.iter().position(Option::is_none).unwrap_or(open.len());
        if place == open.len() {
            open.push(None);
        }
        open[place] = Some(document);
        place
    }))
}

/// Title, author and pages as JSON.
#[wasm_bindgen]
pub fn describe(file: usize) -> Result<String, String> {
    with(file, |document| Ok(document.describe()))
}

/// Draw a piece of a page: `[width, height, rgba, damaged]`.
#[wasm_bindgen]
pub fn draw(file: usize, page: usize, x: usize, y: usize, width: usize, height: usize, shrink: usize) -> Result<js_sys::Array, String> {
    with(file, |document| {
        let picture = document.draw(page, Area { x, y, width, height }, shrink)?;
        Ok(js_sys::Array::of4(
            &picture.width.into(),
            &picture.height.into(),
            &js_sys::Uint8Array::from(&picture.rgba[..]).into(),
            &picture.damaged.into(),
        ))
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
