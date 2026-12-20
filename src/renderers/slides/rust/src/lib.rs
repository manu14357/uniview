//! Presentation engine of UniView: opens `.pptx` and `.ppt` files and turns
//! each slide into a display list when the page asks for it.

#![forbid(unsafe_code)]

mod deck;
mod ppt;
mod pptx;
#[cfg(target_arch = "wasm32")]
mod web;

pub use deck::{Deck, Info};
