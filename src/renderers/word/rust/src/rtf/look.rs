//! Control words that change how text and paragraphs look.

use crate::model::{LineNumbers, NoteRestart, Section, SectionStart, PageAlign};
use crate::numbers::format_of_code;
use crate::props::*;
use std::rc::Rc;
use uniview_text::Leader;

/// What text looks like. Files repeat all of it, also what its style says.
#[derive(Clone, Debug, Default)]
pub struct TextLook {
    pub props: RunProps,
    /// Number of the font in the file, whose letters bytes are.
    pub font: i32,
    /// The same for letters of East Asian fonts.
    pub font_east_asian: Option<i32>,
    /// Which letters the next font is for.
    slot: Slot,
    pub is_deleted: bool,
    /// Front colour and strength of the pattern behind the text.
    shade: Shade,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Slot {
    #[default]
    All,
    Low,
    High,
    EastAsian,
    /// For letters of the other direction of writing.
    Other,
}

/// A colour with a pattern over it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Shade {
    pub back: MaybeAuto,
    pub front: MaybeAuto,
    /// Strength of the pattern, in parts of ten thousand.
    pub part: i32,
}

impl Shade {
    pub fn color(&self) -> MaybeAuto {
        if self.part <= 0 {
            return self.back;
        }
        let part = (self.part as f32 / 10_000.0).min(1.0);
        Some(self.front.unwrap_or(Rgb::BLACK).over(self.back.unwrap_or(Rgb::WHITE), part))
    }
}

/// The fonts and colours that the file names by number.
#[derive(Default)]
pub struct Tables {
    pub fonts: std::collections::HashMap<i32, Font>,
    pub colors: Vec<MaybeAuto>,
}

#[derive(Clone, Debug, Default)]
pub struct Font {
    pub name: Rc<str>,
    pub code_page: Option<u16>,
    /// Its letters are signs.
    pub is_symbol: bool,
}

impl Tables {
    pub fn color(&self, number: i32) -> MaybeAuto {
        self.colors.get(usize::try_from(number).ok()?).copied().flatten()
    }

    fn font(&self, number: i32) -> Option<FontName> {
        self.fonts.get(&number).filter(|font| !font.name.is_empty()).map(|font| FontName::Name(font.name.clone()))
    }
}

pub fn twips(number: Option<i32>) -> f32 {
    (number.unwrap_or(0) as f32 / 20.0).clamp(-1584.0, 1584.0)
}

impl TextLook {
    /// Text in the font of the document, 12 points high.
    pub fn plain(font: i32, tables: &Tables) -> TextLook {
        let mut look = TextLook::default();
        look.props.size = Some(12.0);
        look.props.size_complex = Some(12.0);
        look.word("f", Some(font), tables);
        look
    }

    /// `false`: the word has another meaning.
    pub fn word(&mut self, name: &str, number: Option<i32>, tables: &Tables) -> bool {
        let p = &mut self.props;
        let on = Some(number != Some(0));
        let line = |style, thick, words_only| (number != Some(0)).then_some(Underline { style, color: None, words_only, thick });
        let half = |usual: i32| number.unwrap_or(usual) as f32 / 2.0;
        match name {
            "b" => {
                p.bold = on;
                if p.rtl == Some(true) {
                    p.bold_complex = on;
                }
            }
            "i" => {
                p.italic = on;
                if p.rtl == Some(true) {
                    p.italic_complex = on;
                }
            }
            "ab" => p.bold_complex = on,
            "ai" => p.italic_complex = on,
            "f" | "af" => return self.change_font(name == "af", number.unwrap_or(0), tables),
            "fs" if half(24) > 0.0 => {
                p.size = Some(half(24).min(1638.0));
                if p.rtl == Some(true) {
                    p.size_complex = p.size;
                }
            }
            "afs" if half(24) > 0.0 => p.size_complex = Some(half(24).min(1638.0)),
            "loch" => self.slot = Slot::Low,
            "hich" => self.slot = Slot::High,
            "dbch" => self.slot = Slot::EastAsian,
            "ltrch" => (p.rtl, self.slot) = (Some(false), Slot::All),
            "rtlch" => (p.rtl, self.slot) = (Some(true), Slot::Other),
            "cf" => p.color = Some(tables.color(number.unwrap_or(0))),
            "highlight" => p.highlight = Some(tables.color(number.unwrap_or(0))),
            "cb" | "chcbpat" => self.shade.back = tables.color(number.unwrap_or(0)),
            "chcfpat" => self.shade.front = tables.color(number.unwrap_or(0)),
            "chshdng" => self.shade.part = number.unwrap_or(0),
            "caps" => p.caps = on,
            "scaps" => p.small_caps = on,
            "strike" => p.strike = on,
            "striked" => p.double_strike = on,
            "outl" => p.outline = on,
            "shad" => p.shadow = on,
            "embo" => p.emboss = on,
            "impr" => p.imprint = on,
            "v" => p.hidden = on,
            "deleted" => self.is_deleted = number != Some(0),
            "sub" => p.vertical = Some(VerticalAlign::Subscript),
            "super" => p.vertical = Some(VerticalAlign::Superscript),
            "nosupersub" => p.vertical = Some(VerticalAlign::Baseline),
            "up" => p.raise = Some(half(6).clamp(-1584.0, 1584.0)),
            "dn" => p.raise = Some(-half(6).clamp(-1584.0, 1584.0)),
            "expnd" => p.spacing = Some((number.unwrap_or(0) as f32 / 4.0).clamp(-1584.0, 1584.0)),
            "expndtw" => p.spacing = Some(twips(number)),
            "charscalex" => p.scale = Some((number.unwrap_or(100) as f32 / 100.0).clamp(0.01, 6.0)),
            "accdot" => p.emphasis = Some('・'),
            "acccomma" => p.emphasis = Some('、'),
            "acccircle" => p.emphasis = Some('゜'),
            "accunderdot" => p.emphasis = Some('．'),
            "ul" => p.underline = Some(line(LineStyle::Single, false, false)),
            "ulw" => p.underline = Some(line(LineStyle::Single, false, true)),
            "uld" => p.underline = Some(line(LineStyle::Dotted, false, false)),
            "uldb" => p.underline = Some(line(LineStyle::Double, false, false)),
            "uldash" => p.underline = Some(line(LineStyle::Dashed, false, false)),
            "uldashd" => p.underline = Some(line(LineStyle::DotDash, false, false)),
            "uldashdd" => p.underline = Some(line(LineStyle::DotDotDash, false, false)),
            "ulldash" => p.underline = Some(line(LineStyle::LongDash, false, false)),
            "ulwave" => p.underline = Some(line(LineStyle::Wave, false, false)),
            "ululdbwave" => p.underline = Some(line(LineStyle::DoubleWave, false, false)),
            "ulhwave" => p.underline = Some(line(LineStyle::Wave, true, false)),
            "ulth" => p.underline = Some(line(LineStyle::Single, true, false)),
            "ulthd" => p.underline = Some(line(LineStyle::Dotted, true, false)),
            "ulthdash" => p.underline = Some(line(LineStyle::Dashed, true, false)),
            "ulthldash" => p.underline = Some(line(LineStyle::LongDash, true, false)),
            "ulthdashd" => p.underline = Some(line(LineStyle::DotDash, true, false)),
            "ulthdashdd" => p.underline = Some(line(LineStyle::DotDotDash, true, false)),
            "ulnone" => p.underline = Some(None),
            "ulc" => {
                if let Some(Some(underline)) = &mut p.underline {
                    underline.color = tables.color(number.unwrap_or(0));
                }
            }
            _ => return false,
        }
        if matches!(name, "cb" | "chcbpat" | "chcfpat" | "chshdng") {
            p.shade = Some(self.shade.color());
        }
        true
    }

    /// The font that tells which letters bytes are.
    pub fn font_of_letters(&self) -> i32 {
        self.font_east_asian.filter(|_| self.slot == Slot::EastAsian).unwrap_or(self.font)
    }

    fn change_font(&mut self, is_associated: bool, number: i32, tables: &Tables) -> bool {
        let font = tables.font(number);
        let p = &mut self.props;
        match (self.slot, is_associated) {
            (Slot::High, _) => p.font_high = font,
            (Slot::EastAsian, _) => {
                p.font_east_asian = font;
                self.font_east_asian = Some(number);
            }
            (Slot::Low, _) => {
                p.font_latin = font;
                self.font = number;
            }
            (_, true) | (Slot::Other, _) => p.font_complex = font,
            (Slot::All, false) => {
                (p.font_latin, p.font_high, p.font_east_asian) = (font.clone(), font.clone(), font.clone());
                p.font_complex = p.font_complex.take().or(font);
                (self.font, self.font_east_asian) = (number, None);
            }
        }
        // The font for signs also counts where others are written right to left.
        if self.slot == Slot::Other && !is_associated {
            self.font = number;
        }
        true
    }
}

/// How a paragraph looks. Its words come before or after its text, and count
/// at its end.
#[derive(Clone, Debug, Default)]
pub struct ParaLook {
    pub props: ParaProps,
    pub tabs: Vec<TabStop>,
    pub style: Option<i32>,
    pub in_table: bool,
    /// How many tables it is in, if it is in one.
    pub depth: i32,
    next_tab: TabStop,
    shade: Shade,
    frame: Frame,
    stands_alone: bool,
    has_frame: bool,
    /// Margins that know about the direction of writing win over the others.
    sides: (bool, bool),
}

impl ParaLook {
    pub fn word(&mut self, name: &str, number: Option<i32>, tables: &Tables) -> bool {
        let p = &mut self.props;
        let on = Some(number != Some(0));
        let length = twips(number);
        let chars = Some(number.unwrap_or(0) as f32 / 100.0);
        let frame = &mut self.frame;
        match name {
            "ql" => p.align = Some(Align::Left),
            "qr" => p.align = Some(Align::Right),
            "qc" => p.align = Some(Align::Center),
            "qj" | "qk" | "qt" => p.align = Some(Align::Justify),
            "qd" => p.align = Some(Align::Distribute),
            "li" if !self.sides.0 => p.indent_start = Some(length),
            "ri" if !self.sides.1 => p.indent_end = Some(length),
            "lin" => (p.indent_start, self.sides.0) = (Some(length), true),
            "rin" => (p.indent_end, self.sides.1) = (Some(length), true),
            "li" | "ri" => {}
            "fi" => p.first_line = Some(length),
            "culi" => p.indent_start_chars = chars,
            "curi" => p.indent_end_chars = chars,
            "cufi" => p.first_line_chars = chars,
            "sb" => p.space_before = Some(length.max(0.0)),
            "sa" => p.space_after = Some(length.max(0.0)),
            "sbauto" => p.space_before_auto = on,
            "saauto" => p.space_after_auto = on,
            "contextualspace" => p.contextual_spacing = on,
            "sl" => {
                p.line = Some(match length {
                    0.0 => LineRule::Multiple(1.0),
                    exact if exact < 0.0 => LineRule::Exactly(-exact),
                    least => LineRule::AtLeast(least),
                });
            }
            "slmult" => {
                if let (Some(1), Some(LineRule::AtLeast(line) | LineRule::Exactly(line))) = (number, p.line) {
                    p.line = Some(LineRule::Multiple(line / 12.0));
                }
            }
            "keep" => p.keep_lines = on,
            "keepn" => p.keep_next = on,
            "pagebb" => p.page_break_before = on,
            "widctlpar" => p.widow_control = Some(true),
            "nowidctlpar" => p.widow_control = Some(false),
            "rtlpar" => p.rtl = Some(true),
            "ltrpar" => p.rtl = Some(false),
            "noline" => p.suppress_line_numbers = Some(true),
            "indmirror" => p.mirror_indents = on,
            "nosnaplinegrid" => p.snap_to_grid = Some(false),
            "outlinelevel" => p.outline_level = Some(number.unwrap_or(9).clamp(0, 9) as u8),
            "nocwrap" => p.kinsoku = Some(false),
            "nooverflow" => p.hanging_punctuation = Some(false),
            "s" => self.style = number,
            "intbl" => self.in_table = number != Some(0),
            "itap" => self.depth = number.unwrap_or(0).clamp(0, 32),
            "cbpat" => self.shade.back = tables.color(number.unwrap_or(0)),
            "cfpat" => self.shade.front = tables.color(number.unwrap_or(0)),
            "shading" => self.shade.part = number.unwrap_or(0),
            "ls" => {
                let number = u32::try_from(number.unwrap_or(0)).unwrap_or(0);
                p.list = Some(ListRef { number: Some(number), ..p.list.unwrap_or_default() });
            }
            "ilvl" => p.list = Some(ListRef { level: Some(number.unwrap_or(0).clamp(0, 8) as u8), ..p.list.unwrap_or_default() }),
            "tqr" => self.next_tab.kind = TabKind::End,
            "tqc" => self.next_tab.kind = TabKind::Center,
            "tqdec" => self.next_tab.kind = TabKind::Decimal,
            "tldot" => self.next_tab.leader = Leader::Dot,
            "tlmdot" => self.next_tab.leader = Leader::MiddleDot,
            "tlhyph" => self.next_tab.leader = Leader::Hyphen,
            "tlul" | "tlth" => self.next_tab.leader = Leader::Underscore,
            "tx" | "tb" => {
                let mut tab = std::mem::take(&mut self.next_tab);
                if name == "tb" {
                    tab.kind = TabKind::Bar;
                }
                tab.position = length;
                merge_tabs(&mut self.tabs, &[tab]);
            }
            "absw" => frame.width = Some(length).filter(|width| *width > 0.0),
            "absh" => {
                frame.height = match length {
                    0.0 => None,
                    exact if exact < 0.0 => Some(RowHeight::Exactly(-exact)),
                    least => Some(RowHeight::AtLeast(least)),
                };
            }
            "phmrg" => frame.from_x = Origin::Margin,
            "phpg" => frame.from_x = Origin::Page,
            "phcol" => frame.from_x = Origin::Column,
            "pvmrg" => frame.from_y = Origin::Margin,
            "pvpg" => frame.from_y = Origin::Page,
            "pvpara" => frame.from_y = Origin::Paragraph,
            "posx" | "posnegx" => frame.x = Position::Offset(length),
            "posxl" => frame.x = Position::Start,
            "posxc" => frame.x = Position::Center,
            "posxr" => frame.x = Position::End,
            "posxi" => frame.x = Position::Inside,
            "posxo" => frame.x = Position::Outside,
            "posy" | "posnegy" => frame.y = Position::Offset(length),
            "posyt" => frame.y = Position::Start,
            "posyc" => frame.y = Position::Center,
            "posyb" => frame.y = Position::End,
            "dxfrtext" => (frame.space_x, frame.space_y) = (length.max(0.0), length.max(0.0)),
            "dfrmtxtx" => frame.space_x = length.max(0.0),
            "dfrmtxty" => frame.space_y = length.max(0.0),
            "dropcapli" => frame.drop = number.unwrap_or(0).clamp(0, 10) as u32,
            "dropcapt" => frame.drop_in_margin = number == Some(2),
            "nowrap" => self.stands_alone = true,
            _ => return false,
        }
        self.has_frame |= matches!(name, "absw" | "absh" | "dropcapli") || name.starts_with("pos") || name.starts_with("phpg") || name.starts_with("pvpg");
        if matches!(name, "cbpat" | "cfpat" | "shading") {
            p.shade = Some(self.shade.color());
        }
        true
    }

    /// How many tables the paragraph is in.
    pub fn table_depth(&self) -> usize {
        if self.in_table { self.depth.max(1) as usize } else { 0 }
    }

    pub fn finished(&self) -> ParaProps {
        let mut props = self.props.clone();
        if self.has_frame && !self.in_table {
            let mut frame = self.frame;
            frame.wrap = !self.stands_alone;
            props.frame = Some(frame);
        }
        props
    }
}

/// The shape of all pages, for sections that do not say it.
pub fn page_word(page: &mut Section, name: &str, number: Option<i32>) {
    let length = twips(number);
    match name {
        "paperw" if length >= 10.0 => page.width = length,
        "paperh" if length >= 10.0 => page.height = length,
        "margl" => page.margins.left = length,
        "margr" => page.margins.right = length,
        "margt" => page.margins.top = length,
        "margb" => page.margins.bottom = length,
        "gutter" => page.gutter = length.max(0.0),
        "rtlgutter" => page.gutter_right = true,
        _ => {}
    }
}

/// Columns of a section, which are complete at its end.
#[derive(Clone, Debug)]
pub struct SectionLook {
    pub section: Section,
    columns: usize,
    space: f32,
    own: Vec<crate::model::Column>,
    current: usize,
    numbers: LineNumbers,
    restarts: bool,
}

impl SectionLook {
    /// The shape that the document gives to all its pages.
    pub fn new(page: &Section) -> SectionLook {
        SectionLook {
            section: page.clone(),
            columns: 1,
            space: 36.0,
            own: Vec::new(),
            current: 0,
            numbers: LineNumbers { start: 1, distance: 18.0, restart: NoteRestart::Page, ..LineNumbers::default() },
            restarts: false,
        }
    }

    fn column(&mut self) -> Option<&mut crate::model::Column> {
        let at = self.current;
        if at >= 45 {
            return None;
        }
        self.own.resize(self.own.len().max(at + 1), Default::default());
        self.own.get_mut(at)
    }

    pub fn word(&mut self, name: &str, number: Option<i32>) -> bool {
        let length = twips(number);
        let s = &mut self.section;
        match name {
            "sbknone" => s.start = SectionStart::Continuous,
            "sbkcol" => s.start = SectionStart::NextColumn,
            "sbkpage" => s.start = SectionStart::NextPage,
            "sbkeven" => s.start = SectionStart::EvenPage,
            "sbkodd" => s.start = SectionStart::OddPage,
            "pgwsxn" if length >= 10.0 => s.width = length,
            "pghsxn" if length >= 10.0 => s.height = length,
            "marglsxn" => s.margins.left = length,
            "margrsxn" => s.margins.right = length,
            "margtsxn" => s.margins.top = length,
            "margbsxn" => s.margins.bottom = length,
            "guttersxn" => s.gutter = length.max(0.0),
            "headery" => s.header_distance = length.max(0.0),
            "footery" => s.footer_distance = length.max(0.0),
            "titlepg" => s.title_page = true,
            "cols" => self.columns = number.unwrap_or(1).clamp(1, 45) as usize,
            "colsx" => self.space = length.max(0.0),
            "colno" => self.current = (number.unwrap_or(1).max(1) - 1) as usize,
            "colw" => {
                if let Some(column) = self.column() {
                    column.width = length.max(0.0);
                }
            }
            "colsr" => {
                if let Some(column) = self.column() {
                    column.space = length.max(0.0);
                }
            }
            "linebetcol" => s.column_line = true,
            "pgbrdropt" => {
                let options = number.unwrap_or(0);
                s.borders.first_page = options & 7 != 2;
                s.borders.other_pages = options & 7 != 1;
                s.borders.behind = options >> 3 & 3 == 1;
                s.borders.from_page = options >> 5 & 7 == 1;
            }
            "pgnstarts" => s.page_start = Some(i64::from(number.unwrap_or(1))),
            "pgnrestart" => self.restarts = true,
            "pgncont" => self.restarts = false,
            "pgndec" => s.page_format = Some(format_of_code(0)),
            "pgnucrm" => s.page_format = Some(format_of_code(1)),
            "pgnlcrm" => s.page_format = Some(format_of_code(2)),
            "pgnucltr" => s.page_format = Some(format_of_code(3)),
            "pgnlcltr" => s.page_format = Some(format_of_code(4)),
            "vertalt" => s.align = PageAlign::Top,
            "vertalc" => s.align = PageAlign::Center,
            "vertalj" => s.align = PageAlign::Justify,
            "vertalb" => s.align = PageAlign::Bottom,
            "rtlsect" => s.rtl = true,
            "linemod" => self.numbers.every = number.unwrap_or(1).clamp(0, 100) as u32,
            "linex" if length > 0.0 => self.numbers.distance = length,
            "linestarts" => self.numbers.start = number.unwrap_or(1).max(0) as u32,
            "linerestart" => self.numbers.restart = NoteRestart::Section,
            "lineppage" => self.numbers.restart = NoteRestart::Page,
            "linecont" => self.numbers.restart = NoteRestart::Never,
            "sectlinegrid" if length > 1.0 => s.grid = Some(length),
            "sectdefaultcl" => s.grid = None,
            _ => return false,
        }
        true
    }

    pub fn finished(&self) -> Section {
        let mut section = self.section.clone();
        section.set_columns(self.own.is_empty(), self.columns, self.space, self.own.clone());
        if !self.restarts {
            section.page_start = None;
        }
        section.line_numbers = (self.numbers.every > 0).then_some(self.numbers);
        section
    }
}
