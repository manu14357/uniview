//! Presentation engine of UniView: opens `.pptx` and `.ppt` files and turns
//! each slide into a display list when the page asks for it.

#![forbid(unsafe_code)]

mod deck;
mod ppt;
mod pptx;
#[cfg(target_arch = "wasm32")]
mod web;

pub use deck::{Deck, Info};

use uniview_text::{Fonts, Measurer};

/// Height of a line in parts of the font size, whatever the font: the boxes
/// that PowerPoint fits to their text grow by this much with every line.
const LINE: f32 = 1.2117;

/// The fonts for the text of slides.
pub fn fonts(measurer: Box<dyn Measurer>) -> Fonts {
    Fonts::new(measurer).with_line_height(LINE)
}
