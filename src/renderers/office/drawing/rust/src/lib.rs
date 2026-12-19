//! What Word, Excel and PowerPoint files have in common when they are shown:
//! shapes, pictures, charts, and the [display list](list) they are drawn into.
//!
//! An engine builds a [`List`] for a page; the page sends it to
//! `office/painter` in TypeScript, which paints it on a canvas. All lengths are
//! CSS pixels at 100 % (96 per inch), y grows downwards, and angles grow
//! clockwise.

#![forbid(unsafe_code)]

pub mod chart;
pub mod color;
mod diagram;
pub mod data;
pub mod effects;
pub mod escher;
pub mod fill;
pub mod geometry;
pub mod line;
pub mod list;
pub mod media;
pub mod metafile;
pub mod outline;
pub mod paint;
pub mod shape;
pub mod table;
pub mod text;
pub mod theme;

pub use color::Color;
pub use effects::Effects;
pub use fill::{Fill, PartLinks};
pub use geometry::{Matrix, Path, Point, Rect};
pub use line::LineStyle;
pub use list::{Encoded, List};
pub use media::Media;
pub use outline::{Outline, Shade, EMU};
pub use shape::{Drawer, Inherited, Placing};
pub use paint::{Cap, Font, GradientStop, Join, Paint, PictureEffect, Stroke, TextRun};
pub use text::{Host, Look, NoHost, TextBody, TextLevels};
pub use theme::{ColorMap, Colors, Theme};
