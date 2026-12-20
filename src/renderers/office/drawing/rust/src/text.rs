//! Text in shapes, table cells and charts: what it says and how it looks.
//!
//! [`read`] finds out the looks of every piece, with all that is inherited;
//! [`Laid`] breaks it into lines and paints them.

use std::rc::Rc;

use crate::color::Color;
use crate::effects::Effects;
use crate::fill::{Fill, PictureFill};
use crate::line::LineStyle;

mod draw;
mod layout;
mod numbers;
mod read;
mod signs;
mod warp;

pub use draw::{body_bounds, draw_body};
pub use layout::Laid;
pub use numbers::number_text;
pub(crate) use signs::{is_sign_font, sign};
pub use read::{read_body, Counters, Host, Look, NoHost, TextLevels};
pub use warp::Warp;

/// Font sizes are given in points; everything else is in CSS pixels.
pub const POINT: f32 = 4.0 / 3.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Anchor {
    #[default]
    Top,
    Middle,
    Bottom,
}

/// Which way lines run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Direction {
    #[default]
    Across,
    /// Turned by 90 degrees to the right.
    Down,
    /// Turned by 90 degrees to the left.
    Up,
    /// From top to bottom with upright East Asian characters.
    EastAsian,
    /// One letter below the other.
    Stacked,
}

impl Direction {
    /// From the attribute `vert`.
    pub fn named(name: Option<&str>) -> Self {
        match name {
            Some("vert") => Self::Down,
            Some("vert270") => Self::Up,
            Some("eaVert" | "mongolianVert") => Self::EastAsian,
            Some("wordArtVert" | "wordArtVertRtl") => Self::Stacked,
            _ => Self::Across,
        }
    }
}

#[derive(Clone, Debug)]
pub struct TextBody {
    /// Left, top, right and bottom margins.
    pub insets: [f32; 4],
    pub anchor: Anchor,
    /// The lines as a block in the middle between left and right.
    pub centered: bool,
    pub wrap: bool,
    pub direction: Direction,
    pub columns: u8,
    pub column_gap: f32,
    /// In addition to the rotation of the shape, in degrees.
    pub rotation: f32,
    /// Stays upright when the shape is turned.
    pub upright: bool,
    /// What shrinking the text to its box did to sizes and line spacing.
    pub font_scale: f32,
    pub spacing_cut: f32,
    pub warp: Option<Warp>,
    pub paragraphs: Vec<Paragraph>,
}

impl Default for TextBody {
    fn default() -> Self {
        Self {
            insets: [9.6, 4.8, 9.6, 4.8],
            anchor: Anchor::Top,
            centered: false,
            wrap: true,
            direction: Direction::Across,
            columns: 1,
            column_gap: 0.0,
            rotation: 0.0,
            upright: false,
            font_scale: 1.0,
            spacing_cut: 0.0,
            warp: None,
            paragraphs: Vec::new(),
        }
    }
}

impl TextBody {
    /// One line of text for labels.
    pub fn plain(text: &str, style: Rc<CharStyle>, align: TextAlign) -> Self {
        let lines = text.split('\n').map(|line| Paragraph {
            style: Rc::new(ParaStyle { align, ..ParaStyle::default() }),
            bullet: None,
            pieces: vec![Inline::Text(line.to_string(), style.clone())],
            end: style.clone(),
        });
        Self { insets: [0.0; 4], paragraphs: lines.collect(), ..Self::default() }
    }

    pub fn is_empty(&self) -> bool {
        self.paragraphs.iter().all(|p| p.pieces.is_empty())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextAlign {
    #[default]
    Left,
    Center,
    Right,
    Justify,
    Distribute,
}

/// Room between lines and paragraphs.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Spacing {
    /// Times the height of a line.
    Lines(f32),
    Exactly(f32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Tab {
    pub position: f32,
    pub kind: uniview_text::TabKind,
}

#[derive(Clone, Debug)]
pub enum BulletKind {
    None,
    Char(Rc<str>),
    /// A scheme such as `arabicPeriod`, and where counting starts.
    Number(Rc<str>, u32),
    Picture(Rc<PictureFill>),
}

#[derive(Clone, Debug)]
pub struct ParaStyle {
    pub align: TextAlign,
    pub rtl: bool,
    pub left: f32,
    pub right: f32,
    /// Added to `left` in the first line.
    pub indent: f32,
    pub tabs: Rc<[Tab]>,
    pub default_tab: f32,
    pub line: Spacing,
    pub before: Spacing,
    pub after: Spacing,
    pub hanging_punctuation: bool,
    pub bullet: BulletKind,
    /// `None`: as the text after it.
    pub bullet_font: Option<Rc<str>>,
    pub bullet_color: Option<Color>,
    /// Share of the size of the text, or an exact one.
    pub bullet_size: Spacing,
}

impl Default for ParaStyle {
    fn default() -> Self {
        Self {
            align: TextAlign::Left,
            rtl: false,
            left: 0.0,
            right: 0.0,
            indent: 0.0,
            tabs: Rc::new([]),
            default_tab: 96.0,
            line: Spacing::Lines(1.0),
            before: Spacing::Exactly(0.0),
            after: Spacing::Exactly(0.0),
            hanging_punctuation: false,
            bullet: BulletKind::None,
            bullet_font: None,
            bullet_color: None,
            bullet_size: Spacing::Lines(1.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    Heavy,
    Dotted,
    Dashed,
    Wavy,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Strike {
    #[default]
    None,
    Single,
    Double,
}

/// How letters look.
#[derive(Clone, Debug)]
pub struct CharStyle {
    pub latin: Rc<str>,
    /// Empty: the Latin font, and what the computer has instead.
    pub east_asian: Rc<str>,
    pub complex: Rc<str>,
    pub symbol: Rc<str>,
    /// In points.
    pub size: f32,
    pub bold: bool,
    pub italic: bool,
    pub underline: Underline,
    /// `None`: in the colour of the text.
    pub underline_color: Option<Color>,
    pub strike: Strike,
    pub caps: uniview_text::Caps,
    /// Between letters.
    pub spacing: f32,
    /// Share of the size that letters are raised by; not 0: they are smaller.
    pub raise: f32,
    pub fill: Fill,
    pub outline: Option<Rc<LineStyle>>,
    pub effects: Rc<Effects>,
    pub highlight: Option<Color>,
    /// An address, or `#3` for the page with index 3.
    pub link: Option<Rc<str>>,
}

impl Default for CharStyle {
    fn default() -> Self {
        Self {
            latin: "Calibri".into(),
            east_asian: "".into(),
            complex: "".into(),
            symbol: "".into(),
            size: 18.0,
            bold: false,
            italic: false,
            underline: Underline::None,
            underline_color: None,
            strike: Strike::None,
            caps: uniview_text::Caps::None,
            spacing: 0.0,
            raise: 0.0,
            fill: Fill::Solid(Color::BLACK),
            outline: None,
            effects: Rc::default(),
            highlight: None,
            link: None,
        }
    }
}

#[derive(Clone, Debug)]
pub enum Inline {
    Text(String, Rc<CharStyle>),
    /// A new line in the same paragraph.
    Break(Rc<CharStyle>),
}

/// What stands before the first line of a paragraph.
#[derive(Clone, Debug)]
pub enum Bullet {
    Text(String),
    Picture(Rc<PictureFill>),
}

#[derive(Clone, Debug)]
pub struct Paragraph {
    pub style: Rc<ParaStyle>,
    pub bullet: Option<Bullet>,
    pub pieces: Vec<Inline>,
    /// Looks of the end of the paragraph, which an empty one is as high as.
    pub end: Rc<CharStyle>,
}
