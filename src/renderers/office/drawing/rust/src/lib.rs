//! What Word, Excel and PowerPoint files have in common when they are shown:
//! shapes, pictures, charts, and the [display list](list) they are drawn into.
//!
//! An engine builds a [`List`] for a page; the page sends it to
//! `office/painter` in TypeScript, which paints it on a canvas. All lengths are
//! CSS pixels at 100 % (96 per inch), y grows downwards, and angles grow
//! clockwise.

#![forbid(unsafe_code)]

pub mod color;
pub mod geometry;
pub mod list;
pub mod outline;
pub mod paint;
pub mod theme;

pub use color::Color;
pub use geometry::{Matrix, Path, Point, Rect};
pub use list::{Encoded, List};
pub use outline::{Outline, Shade, EMU};
pub use paint::{Cap, Font, GradientStop, Join, Paint, PictureEffect, Stroke, TextRun};
