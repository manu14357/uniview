//! A document as the layout sees it, whichever file format it came from.

use crate::props::{
    Align, CellProps, Edges, Origin, ParaProps, Position, Rgb, RowProps, RunProps, TabStop, TableProps, Width,
};
use std::collections::HashMap;
use std::rc::Rc;

/// Parts of the body one after the other.
#[derive(Clone, Debug)]
pub enum Block {
    Paragraph(Rc<Paragraph>),
    Table(Rc<Table>),
}

#[derive(Debug, Default)]
pub struct Paragraph {
    pub style: Option<Rc<str>>,
    pub props: ParaProps,
    pub tabs: Vec<TabStop>,
    pub content: Vec<Inline>,
    /// Properties of the paragraph mark: an empty paragraph is as high as that.
    pub mark: RunProps,
    /// The section ends after this paragraph.
    pub ends_section: bool,
    /// The mark of this paragraph was deleted: the next one goes on in it.
    pub joins_next: bool,
    /// The number or bullet, made when the paragraph was read.
    pub label: Option<Rc<Label>>,
}

/// A number or bullet in front of a paragraph.
#[derive(Debug, Default)]
pub struct Label {
    pub text: String,
    pub props: RunProps,
    pub picture: Option<Rc<str>>,
    /// Part of the label's width that stands before the position of the number.
    pub align: Align,
    pub suffix: Suffix,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Suffix {
    #[default]
    Tab,
    Space,
    Nothing,
}

#[derive(Clone, Debug)]
pub struct Inline {
    pub props: Rc<RunProps>,
    pub content: Content,
    /// Position in the document's list of links, plus one.
    pub link: u32,
}

#[derive(Clone, Debug)]
pub enum Content {
    Text(Rc<str>),
    Tab,
    /// A tab to a place of the page, whatever the tab stops are.
    PlacedTab(uniview_text::TabKind, uniview_text::Leader),
    Break(Break),
    /// A character of a symbol font.
    Symbol(Rc<str>, char),
    /// Number of the page, and so on: filled in when the page is laid out.
    Field(Field),
    /// Stands in the line like a letter.
    Drawing(Rc<Drawing>),
    /// Stands beside the text.
    Anchor(Rc<Anchor>),
    /// Mark of a footnote or endnote; an empty text means its number.
    Note { kind: NoteKind, id: i32, custom: bool },
    /// The number at the start of the note itself.
    NoteNumber,
    Math(Rc<crate::math::Math>),
    Bookmark(Rc<str>),
    /// Text with a small reading above it.
    Ruby { base: Rc<str>, reading: Rc<str>, reading_size: f32 },
    /// Where Word started a new page when it saved the file; only compared with.
    RenderedPageBreak,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Break {
    Line,
    /// Goes on below what stands beside the text.
    LineClear,
    Page,
    Column,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum NoteKind {
    Footnote,
    Endnote,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Field {
    Page(Option<NumberFormat>),
    Pages(Option<NumberFormat>),
    SectionPages(Option<NumberFormat>),
}

/// How numbers are written.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NumberFormat {
    #[default]
    Decimal,
    DecimalZero,
    UpperRoman,
    LowerRoman,
    UpperLetter,
    LowerLetter,
    Ordinal,
    CardinalText,
    OrdinalText,
    Hex,
    Chicago,
    Bullet,
    None,
    NumberInDash,
    Circled,
    InParentheses,
    WithStop,
    FullWidth,
    Aiueo,
    Iroha,
    /// 一, 二, … 十, 十一
    Ideographs,
    /// 一〇二
    IdeographDigits,
    /// 壹, 貳, …
    IdeographLegal,
    /// 甲, 乙, …
    HeavenlyStems,
    /// 子, 丑, …
    EarthlyBranches,
    Ganada,
    Chosung,
    KoreanDigits,
    Hebrew,
    ArabicAlpha,
    ArabicAbjad,
    Hindi,
    Thai,
    LowerCyrillic,
    UpperCyrillic,
}

/// Something drawn: a picture, shape, chart or diagram.
#[derive(Debug, Default)]
pub struct Drawing {
    pub width: f32,
    pub height: f32,
    /// Room that effects and outlines need around it.
    pub extent: Edges<f32>,
    pub graphic: Graphic,
    pub link: u32,
}

#[derive(Debug)]
pub enum Graphic {
    /// DrawingML (`a:graphicData`), kept as text until the page is drawn. The
    /// part it is in tells what its relationships mean.
    Xml { xml: Rc<str>, part: Rc<str> },
    /// A picture of the file, shown whole or cropped.
    Picture(Picture),
    /// A shape of an older file.
    Shape(Shape),
    /// Anything of a file from before 2007, as it is written there.
    Old(crate::old::OldShape),
    Group(Vec<(Frame, Drawing)>),
    /// A line across the page, such as the ones web pages have.
    Rule { color: Option<Rgb>, height: f32 },
}

impl Default for Graphic {
    fn default() -> Self {
        Graphic::Group(Vec::new())
    }
}

/// Place of a drawing in its group, in points from the group's corner.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
}

#[derive(Clone, Debug, Default)]
pub struct Picture {
    /// Name of the picture in the document's store: a part of the package, or a number.
    pub source: Rc<str>,
    /// Parts cut off at each side.
    pub crop: Edges<f32>,
    pub gray: bool,
    pub rotation: f32,
    pub flip_h: bool,
    pub flip_v: bool,
}

#[derive(Debug, Default)]
pub struct Shape {
    pub kind: ShapeKind,
    pub fill: Option<Rgb>,
    pub fill_opacity: f32,
    pub line: Option<(Rgb, f32)>,
    pub dashes: Vec<f32>,
    pub rotation: f32,
    pub flip_h: bool,
    pub flip_v: bool,
    pub picture: Option<Picture>,
    pub text: Option<TextBox>,
    /// Text along the shape, as of a watermark: text, font, bold, italic.
    pub word_art: Option<(Rc<str>, Rc<str>, bool, bool)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum ShapeKind {
    #[default]
    Rect,
    /// Radius as part of the shorter side.
    RoundRect(f32),
    Ellipse,
    /// From the top left to the bottom right corner.
    Line,
    /// Only holds text.
    None,
    /// One of DrawingML's shapes by its name.
    Preset(Rc<str>),
    /// Outline in parts of the width and height; see [`PathStep`].
    Path(Vec<PathStep>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PathStep {
    Move(f32, f32),
    Line(f32, f32),
    Cubic([f32; 6]),
    Close,
}

#[derive(Clone, Debug, Default)]
pub struct TextBox {
    pub blocks: Rc<Vec<Block>>,
    pub margins: Edges<f32>,
    pub vertical: crate::props::CellAlign,
    pub direction: crate::props::TextDirection,
    /// The shape grows with its text.
    pub fits: bool,
    pub no_wrap: bool,
}

/// How text goes around a drawing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Wrap {
    /// Text runs over or under it.
    #[default]
    None,
    Square,
    /// Along its outline.
    Tight,
    TopAndBottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WrapSide {
    #[default]
    Both,
    Left,
    Right,
    Largest,
}

/// A drawing that stands beside the text.
#[derive(Debug, Default)]
pub struct Anchor {
    pub drawing: Drawing,
    pub x: Position,
    pub y: Position,
    pub from_x: Origin,
    pub from_y: Origin,
    /// Sizes given as a part of the page or margin: width and height.
    pub relative_width: Option<(Origin, f32)>,
    pub relative_height: Option<(Origin, f32)>,
    pub wrap: Wrap,
    pub side: WrapSide,
    pub distance: Edges<f32>,
    /// Outline for [`Wrap::Tight`], in parts of the size.
    pub polygon: Vec<(f32, f32)>,
    pub behind: bool,
    /// Higher ones are in front.
    pub order: i64,
}

#[derive(Debug, Default)]
pub struct Table {
    pub style: Option<Rc<str>>,
    pub props: TableProps,
    /// Widths of the columns as the file gives them; may be too few.
    pub grid: Vec<f32>,
    pub rows: Vec<Row>,
    /// Which parts of the style apply.
    pub look: Look,
    pub float: Option<TableFloat>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    pub first_row: bool,
    pub last_row: bool,
    pub first_column: bool,
    pub last_column: bool,
    pub row_bands: bool,
    pub column_bands: bool,
}

impl Look {
    /// From the number that older files give.
    pub fn from_bits(bits: u32) -> Look {
        Look {
            first_row: bits & 0x20 != 0,
            last_row: bits & 0x40 != 0,
            first_column: bits & 0x80 != 0,
            last_column: bits & 0x100 != 0,
            row_bands: bits & 0x200 == 0,
            column_bands: bits & 0x400 == 0,
        }
    }
}

impl Default for Look {
    fn default() -> Self {
        Look {
            first_row: true,
            last_row: false,
            first_column: true,
            last_column: false,
            row_bands: true,
            column_bands: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TableFloat {
    pub x: Position,
    pub y: Position,
    pub from_x: Origin,
    pub from_y: Origin,
    pub distance: Edges<f32>,
}

#[derive(Debug, Default)]
pub struct Row {
    pub props: RowProps,
    pub cells: Vec<Cell>,
    /// Columns left empty before the first and after the last cell.
    pub before: u32,
    pub after: u32,
    pub before_width: Width,
    /// Exceptions to the table's own properties.
    pub table: Option<Box<TableProps>>,
}

#[derive(Debug, Default)]
pub struct Cell {
    pub props: CellProps,
    pub span: u32,
    pub merge: Merge,
    pub blocks: Rc<Vec<Block>>,
}

/// Cells merged over rows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Merge {
    #[default]
    None,
    Start,
    Continue,
}

/// Shape of the pages from one section break to the next.
#[derive(Clone, Debug)]
pub struct Section {
    pub start: SectionStart,
    pub width: f32,
    pub height: f32,
    pub margins: Edges<f32>,
    pub gutter: f32,
    pub gutter_right: bool,
    pub header_distance: f32,
    pub footer_distance: f32,
    pub columns: Vec<Column>,
    /// A line between the columns.
    pub column_line: bool,
    pub headers: Furniture,
    pub footers: Furniture,
    /// The first page has a header and footer of its own.
    pub title_page: bool,
    pub page_start: Option<i64>,
    pub page_format: Option<NumberFormat>,
    pub borders: PageBorders,
    pub align: PageAlign,
    /// Distance of lines, if they snap to a grid.
    pub grid: Option<f32>,
    /// Extra width of each character, if characters snap too.
    pub character_grid: f32,
    pub rtl: bool,
    pub direction: crate::props::TextDirection,
    pub line_numbers: Option<LineNumbers>,
    pub footnote_format: NoteFormat,
    pub endnote_format: NoteFormat,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct NoteFormat {
    pub format: Option<NumberFormat>,
    pub start: Option<i64>,
    pub restart: NoteRestart,
    /// Endnotes at the end of the section, footnotes right below the text.
    pub near: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NoteRestart {
    #[default]
    Never,
    Section,
    Page,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LineNumbers {
    pub every: u32,
    pub start: u32,
    pub distance: f32,
    pub restart: NoteRestart,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Column {
    pub width: f32,
    /// Between it and the next one.
    pub space: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SectionStart {
    #[default]
    NextPage,
    Continuous,
    EvenPage,
    OddPage,
    NextColumn,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PageAlign {
    #[default]
    Top,
    Center,
    Bottom,
    Justify,
}

/// Headers or footers: names of their stories.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Furniture {
    pub default: Option<Rc<str>>,
    pub first: Option<Rc<str>>,
    pub even: Option<Rc<str>>,
}

impl Furniture {
    /// What a section does not have is that of the section before.
    pub fn inherit(&mut self, before: &Furniture) {
        for (own, before) in
            [(&mut self.default, &before.default), (&mut self.first, &before.first), (&mut self.even, &before.even)]
        {
            if own.is_none() {
                own.clone_from(before);
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct PageBorders {
    pub edges: Edges<Option<crate::props::Border>>,
    /// Distances are from the edge of the page, not from the text.
    pub from_page: bool,
    pub first_page: bool,
    pub other_pages: bool,
    pub behind: bool,
}

impl Default for Section {
    /// US Letter with an inch on every side, as Word starts out.
    fn default() -> Self {
        Section {
            start: SectionStart::NextPage,
            width: 612.0,
            height: 792.0,
            margins: Edges { top: 72.0, right: 72.0, bottom: 72.0, left: 72.0 },
            gutter: 0.0,
            gutter_right: false,
            header_distance: 36.0,
            footer_distance: 36.0,
            columns: Vec::new(),
            column_line: false,
            headers: Furniture::default(),
            footers: Furniture::default(),
            title_page: false,
            page_start: None,
            page_format: None,
            borders: PageBorders::default(),
            align: PageAlign::Top,
            grid: None,
            character_grid: 0.0,
            rtl: false,
            direction: crate::props::TextDirection::Horizontal,
            line_numbers: None,
            footnote_format: NoteFormat::default(),
            endnote_format: NoteFormat::default(),
        }
    }
}

impl Section {
    /// One column as wide as the page allows, if there is none yet.
    pub fn with_columns(mut self) -> Section {
        if self.columns.is_empty() {
            self.columns.push(Column { width: self.room(), space: 0.0 });
        }
        self
    }

    /// Columns that fit between the margins.
    pub fn set_columns(&mut self, equal: bool, count: usize, space: f32, given: Vec<Column>) {
        let room = self.room();
        let given: Vec<Column> = given.into_iter().filter(|c| c.width > 0.0).take(45).collect();
        if !equal && !given.is_empty() {
            self.columns = given;
            return;
        }
        let space = space.min(room / count as f32 / 2.0);
        let width = (room - space * (count - 1) as f32) / count as f32;
        self.columns = vec![Column { width, space }; count];
    }

    /// Width between the margins.
    pub fn room(&self) -> f32 {
        (self.width - self.margins.left - self.margins.right - self.gutter).max(12.0)
    }
}

/// Settings of the whole document that change the layout.
#[derive(Clone, Debug)]
pub struct Settings {
    pub default_tab: f32,
    pub even_and_odd: bool,
    pub mirror_margins: bool,
    /// Version of Word whose layout rules count: 11, 12, 14 or 15.
    pub compatibility: u32,
    pub justify_breaks: bool,
    /// Space before and after touching paragraphs adds up.
    pub no_html_spacing: bool,
    pub gutter_at_top: bool,
    /// Background of the pages.
    pub background: Option<Rgb>,
    pub shows_background: bool,
    pub footnote_format: NoteFormat,
    pub endnote_format: NoteFormat,
    /// Lines of East Asian text in table cells snap to the grid as well.
    pub grid_in_tables: bool,
    pub split_pages_with_rules: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            default_tab: 36.0,
            even_and_odd: false,
            mirror_margins: false,
            compatibility: 12,
            justify_breaks: true,
            no_html_spacing: false,
            gutter_at_top: false,
            background: None,
            shows_background: false,
            footnote_format: NoteFormat::default(),
            endnote_format: NoteFormat::default(),
            grid_in_tables: false,
            split_pages_with_rules: false,
        }
    }
}

/// What a link leads to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Link {
    Address(Rc<str>),
    Bookmark(Rc<str>),
}

/// The addresses that links lead to, each once.
#[derive(Debug, Default)]
pub struct Links {
    pub all: Vec<Link>,
    known: HashMap<Link, u32>,
}

impl Links {
    /// Number of the link, counted from 1; 0 for addresses that are not opened.
    pub fn add(&mut self, link: Link) -> u32 {
        if matches!(&link, Link::Address(address) if !uniview_opc::relationships::is_safe_link(address)) {
            return 0;
        }
        if let Some(number) = self.known.get(&link) {
            return *number;
        }
        self.all.push(link.clone());
        self.known.insert(link, self.all.len() as u32);
        self.all.len() as u32
    }
}
