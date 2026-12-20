//! Fonts, measuring and paragraph layout, shared by the Word, PowerPoint and
//! Excel engines.
//!
//! Every length is in points unless a name says otherwise.
//!
//! ```
//! use uniview_text::*;
//!
//! let mut fonts = Fonts::new(Box::new(FixedWidths));
//! let calibri = fonts.font("Calibri", false, false);
//! let props = ParaProps { align: Align::Justify, ..ParaProps::default() };
//! let mut builder = ParagraphBuilder::new(&mut fonts, props);
//! // `tag` is yours: colour, link, … come back with every placed run.
//! let body = builder.style(TextStyle { font: calibri, size: 11.0, tag: 7, ..TextStyle::default() });
//! builder.text("Some words that are long enough to need more than one line.", body);
//! let paragraph = builder.finish(body);
//!
//! let mut at = 0;
//! let mut y = 0.0;
//! let mut placed = Placed::default();
//! while let Some(line) = paragraph.line(at, 120.0) {
//!     placed.clear();
//!     paragraph.place(&line, 120.0, &mut placed);
//!     for run in &placed.runs {
//!         // Draw placed.text(run) in run.font at run.size, from x = run.x, baseline y + line.baseline.
//!         let _ = (placed.text(run), placed.clusters(run));
//!     }
//!     y += line.height;
//!     at = line.end;
//! }
//! assert!(y > 0.0);
//! ```
//!
//! Lines are made one at a time and each may have another width, so text can
//! flow around a picture.

mod breaks;
mod fonts;
mod known;
mod paragraph;
mod symbol;
#[cfg(target_arch = "wasm32")]
mod web;

pub use breaks::{is_cjk, is_rtl, script_of, Script};
pub use fonts::{FixedWidths, Font, FontId, Fonts, LineMetrics, Measurer};
pub use paragraph::{
    Align, Caps, Cluster, Leader, Line, LineEnd, LineSpacing, ObjectBox, ParaProps, Paragraph, ParagraphBuilder,
    Placed, PlacedRun, RunKind, StyleId, TabKind, TabStop, TextStyle,
};
pub use symbol::{is_symbol_font, symbol_to_unicode};
#[cfg(target_arch = "wasm32")]
pub use web::{BrowserFonts, JsMeasurer};
