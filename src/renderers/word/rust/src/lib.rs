//! Word document engine of UniView: opens documents and lays out their pages
//! one after the other, and turns each into a display list when the page asks
//! for it.

#![forbid(unsafe_code)]

mod document;
mod doc;
mod docx;
mod draw;
mod eq;
mod fields;
mod file;
mod inlines;
mod layout;
mod lists;
mod math;
mod model;
mod numbers;
mod old;
mod props;
mod rows;
mod rtf;
mod shapes;
mod styles;
#[cfg(test)]
mod tests;
#[cfg(target_arch = "wasm32")]
mod web;

pub use file::{PageInfo, WordFile};
pub use layout::SavedBreak;
