//! How outlines, areas and text are painted.

use crate::color::Color;
use crate::geometry::{Matrix, Point};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradientStop {
    /// 0 to 1, in rising order.
    pub offset: f32,
    pub color: Color,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Paint {
    Solid(Color),
    Linear { from: Point, to: Point, stops: Vec<GradientStop> },
    /// Between two circles (centre and radius), in coordinates that `matrix`
    /// maps to the page, so that it can be an ellipse.
    Radial { from: (Point, f32), to: (Point, f32), matrix: Matrix, stops: Vec<GradientStop> },
    Picture {
        /// The engine's number of the picture.
        picture: u32,
        /// Maps the unit square to where (the first tile of) the picture goes.
        matrix: Matrix,
        /// Repeat it in both directions.
        tile: bool,
        opacity: f32,
        effects: Vec<PictureEffect>,
    },
    /// Eight rows of eight dots, the top row first and the left dot in the
    /// highest bit. A dot is as large as a CSS pixel, whatever the transform.
    Pattern { rows: [u8; 8], front: Color, back: Color },
}

impl From<Color> for Paint {
    fn from(color: Color) -> Self {
        Self::Solid(color)
    }
}

impl Paint {
    /// Whether painting with it leaves no trace.
    pub fn is_invisible(&self) -> bool {
        match self {
            Self::Solid(color) => color.a == 0,
            Self::Linear { stops, .. } | Self::Radial { stops, .. } => stops.iter().all(|stop| stop.color.a == 0),
            Self::Picture { opacity, .. } => *opacity <= 0.0,
            Self::Pattern { front, back, .. } => front.a == 0 && back.a == 0,
        }
    }
}

/// Changes to the colours of a picture, done one after the other.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PictureEffect {
    Gray,
    /// Black and white, split at this brightness (0 to 1).
    BlackWhite(f32),
    /// Brightness and contrast, -1 to 1.
    Brightness(f32, f32),
    /// Dark parts take the first colour, bright parts the second.
    Duotone(Color, Color),
    /// This colour becomes another one, often a transparent one.
    Replace(Color, Color),
    Invert,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Cap {
    #[default]
    Flat,
    Round,
    Square,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Join {
    #[default]
    Miter,
    Round,
    Bevel,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stroke {
    pub paint: Paint,
    pub width: f32,
    pub cap: Cap,
    pub join: Join,
    /// Lengths of dashes and gaps in turn; empty for a solid line.
    pub dashes: Vec<f32>,
}

impl Stroke {
    pub fn new(paint: impl Into<Paint>, width: f32) -> Self {
        Self { paint: paint.into(), width, cap: Cap::Flat, join: Join::Miter, dashes: Vec::new() }
    }

    pub fn dashed(mut self, dashes: &[f32]) -> Self {
        self.dashes = dashes.to_vec();
        self
    }
}

/// A font the browser is asked for.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Font {
    /// Family names, the wanted one first, separated by commas; the last is
    /// best one of CSS's own (`serif`, `sans-serif`, `monospace`). Names are
    /// written as they are: the painter quotes them.
    pub families: String,
    /// 100 to 900; 400 is regular, 700 is bold.
    pub weight: u16,
    pub italic: bool,
}

/// Text on one line in one font and colour.
#[derive(Clone, Copy, Debug)]
pub struct TextRun<'a> {
    pub text: &'a str,
    pub font: &'a Font,
    /// Font size.
    pub size: f32,
    /// Left end of the run, also if it is read from right to left.
    pub x: f32,
    /// Where the letters stand.
    pub baseline: f32,
    /// Advance of the whole run, also used to select it.
    pub width: f32,
    pub rtl: bool,
    pub place: Place<'a>,
}

/// How to make a run as wide as the layout expects.
#[derive(Clone, Copy, Debug, Default)]
pub enum Place<'a> {
    /// The browser's own letter widths were measured, so nothing is needed.
    #[default]
    Natural,
    /// Stretch or squeeze the run to its width: for a font that is measured
    /// with built-in widths because this computer may not have it.
    Fit,
    /// The distance of every UTF-16 unit from `x`, for justified and spaced
    /// text. Units at the same distance belong together (an emoji, a letter
    /// and its accents) and are painted as one.
    Each(&'a [f32]),
}
