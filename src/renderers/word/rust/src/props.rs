//! Properties of text, paragraphs and tables. Everything is optional: a style
//! says only what it changes, and [`RunProps::over`] and its like lay one on
//! top of another.

use std::rc::Rc;

/// Red, green and blue. Automatic colours are `None` wherever a colour can be one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const BLACK: Rgb = Rgb(0, 0, 0);
    pub const WHITE: Rgb = Rgb(255, 255, 255);

    /// `part` of this colour over another.
    pub fn over(self, back: Rgb, part: f32) -> Rgb {
        let one = |a: u8, b: u8| (f32::from(a) * part + f32::from(b) * (1.0 - part)).round() as u8;
        Rgb(one(self.0, back.0), one(self.1, back.1), one(self.2, back.2))
    }

    /// Whether white text is easier to read on it than black.
    pub fn is_dark(self) -> bool {
        u32::from(self.0) * 299 + u32::from(self.1) * 587 + u32::from(self.2) * 114 < 60_000
    }
}

/// A colour that may be "automatic": black, or white on something dark.
pub type MaybeAuto = Option<Rgb>;

/// A font, or a place in the theme that names one.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum FontName {
    Name(Rc<str>),
    Theme(ThemeFont),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ThemeFont {
    /// For headings rather than for text.
    pub major: bool,
    pub script: FontSlot,
}

/// A run has a font for each kind of character.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum FontSlot {
    Latin,
    EastAsian,
    /// Arabic, Hebrew, Thai and the like.
    Complex,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LineStyle {
    Single,
    Thick,
    Double,
    Dotted,
    Dashed,
    LongDash,
    DotDash,
    DotDotDash,
    Wave,
    DoubleWave,
    /// Three lines.
    Triple,
    /// A thin and a thick line.
    ThinThick,
    ThickThin,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Underline {
    pub style: LineStyle,
    pub color: MaybeAuto,
    /// Skips the spaces.
    pub words_only: bool,
    pub thick: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum VerticalAlign {
    #[default]
    Baseline,
    Superscript,
    Subscript,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Border {
    pub style: LineStyle,
    /// Width in points of one of its lines.
    pub width: f32,
    /// Distance from the text.
    pub space: f32,
    pub color: MaybeAuto,
}

impl Border {
    /// How much room all its lines take together.
    pub fn thickness(&self) -> f32 {
        match self.style {
            LineStyle::Double => self.width * 3.0,
            LineStyle::Triple => self.width * 5.0,
            LineStyle::ThinThick | LineStyle::ThickThin => self.width + 1.5,
            LineStyle::DoubleWave => self.width * 4.0,
            _ => self.width,
        }
    }
}

/// `None`: not said. `Some(None)`: said to have no border.
pub type BorderChoice = Option<Option<Border>>;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Edges<T> {
    pub top: T,
    pub right: T,
    pub bottom: T,
    pub left: T,
}

/// Write `over` for a struct of options: what `top` says wins.
macro_rules! layered {
    ($($(#[$doc:meta])* pub struct $name:ident { $($(#[$field_doc:meta])* pub $field:ident: $type:ty,)* })*) => {$(
        $(#[$doc])*
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct $name { $($(#[$field_doc])* pub $field: Option<$type>,)* }

        impl $name {
            /// Change what `top` says something about.
            pub fn over(&mut self, top: &$name) {
                $(if let Some(value) = &top.$field { self.$field = Some(value.clone()); })*
            }
        }
    )*};
}

layered! {
    /// Properties of text.
    pub struct RunProps {
        /// Character style.
        pub style: Rc<str>,
        pub font_latin: FontName,
        /// For characters beyond ASCII that are neither East Asian nor complex.
        pub font_high: FontName,
        pub font_east_asian: FontName,
        pub font_complex: FontName,
        /// Characters that could be either (such as quotes) are East Asian.
        pub hint_east_asian: bool,
        pub bold: bool,
        pub italic: bool,
        pub bold_complex: bool,
        pub italic_complex: bool,
        pub caps: bool,
        pub small_caps: bool,
        pub strike: bool,
        pub double_strike: bool,
        pub outline: bool,
        pub shadow: bool,
        pub emboss: bool,
        pub imprint: bool,
        pub hidden: bool,
        pub rtl: bool,
        /// Use the complex script font and size whatever the characters are.
        pub complex: bool,
        pub color: MaybeAuto,
        pub underline: Option<Underline>,
        pub size: f32,
        pub size_complex: f32,
        pub highlight: MaybeAuto,
        pub shade: MaybeAuto,
        pub vertical: VerticalAlign,
        pub spacing: f32,
        /// Width of the letters, 1 is normal.
        pub scale: f32,
        pub raise: f32,
        pub border: Option<Border>,
        /// Exact width the run is stretched to.
        pub fit_width: f32,
        /// A dot or comma above every East Asian character.
        pub emphasis: char,
    }

    /// Properties of a paragraph.
    pub struct ParaProps {
        pub align: Align,
        /// Runs from right to left.
        pub rtl: bool,
        pub indent_start: f32,
        pub indent_end: f32,
        /// Negative for a hanging indent.
        pub first_line: f32,
        /// The same in hundredths of a character, which win over the lengths.
        pub indent_start_chars: f32,
        pub indent_end_chars: f32,
        pub first_line_chars: f32,
        pub space_before: f32,
        pub space_after: f32,
        pub space_before_auto: bool,
        pub space_after_auto: bool,
        /// No space between paragraphs of the same style.
        pub contextual_spacing: bool,
        pub line: LineRule,
        pub keep_next: bool,
        pub keep_lines: bool,
        pub page_break_before: bool,
        pub widow_control: bool,
        pub border_top: Option<Border>,
        pub border_bottom: Option<Border>,
        pub border_left: Option<Border>,
        pub border_right: Option<Border>,
        pub border_between: Option<Border>,
        pub shade: MaybeAuto,
        pub list: ListRef,
        pub outline_level: u8,
        pub snap_to_grid: bool,
        pub kinsoku: bool,
        pub whole_words: bool,
        pub hanging_punctuation: bool,
        /// Left and right indents swap on even pages.
        pub mirror_indents: bool,
        pub suppress_line_numbers: bool,
        pub frame: Frame,
    }

    /// Properties of a table that a style may give.
    pub struct TableProps {
        pub align: Align,
        pub indent: f32,
        pub width: Width,
        /// Columns keep the widths of the grid.
        pub fixed: bool,
        pub cell_spacing: f32,
        pub margin_top: f32,
        pub margin_bottom: f32,
        pub margin_left: f32,
        pub margin_right: f32,
        pub border_top: Option<Border>,
        pub border_bottom: Option<Border>,
        pub border_left: Option<Border>,
        pub border_right: Option<Border>,
        pub inside_h: Option<Border>,
        pub inside_v: Option<Border>,
        pub row_band: u32,
        pub column_band: u32,
        pub rtl: bool,
        pub shade: MaybeAuto,
    }

    /// Properties of a cell.
    pub struct CellProps {
        pub width: Width,
        pub border_top: Option<Border>,
        pub border_bottom: Option<Border>,
        pub border_left: Option<Border>,
        pub border_right: Option<Border>,
        pub inside_h: Option<Border>,
        pub inside_v: Option<Border>,
        /// Falling and rising.
        pub diagonal_down: Option<Border>,
        pub diagonal_up: Option<Border>,
        pub shade: MaybeAuto,
        pub margin_top: f32,
        pub margin_bottom: f32,
        pub margin_left: f32,
        pub margin_right: f32,
        pub align: CellAlign,
        pub direction: TextDirection,
        pub no_wrap: bool,
        pub fit_text: bool,
        /// The end mark does not count for the height of the row.
        pub hide_mark: bool,
    }

    pub struct RowProps {
        pub height: RowHeight,
        pub cant_split: bool,
        pub header: bool,
        pub align: Align,
    }
}

impl RunProps {
    /// Lay a character style over a paragraph style. Switches such as bold
    /// turn each other off there: bold text in a bold heading is not bold.
    pub fn over_style(&mut self, top: &RunProps) {
        let below = self.clone();
        self.over(top);
        macro_rules! toggle {
            ($($field:ident)*) => {$(
                if top.$field == Some(true) && below.$field == Some(true) {
                    self.$field = Some(false);
                } else if top.$field == Some(false) {
                    self.$field = below.$field;
                }
            )*};
        }
        toggle!(bold italic bold_complex italic_complex caps small_caps strike double_strike outline shadow emboss imprint hidden);
    }
}

impl ParaProps {
    /// Lay `top` over these, with the rules for measures that replace each other.
    pub fn over_para(&mut self, top: &ParaProps) {
        // A length replaces an inherited number of characters and the other way round.
        if top.indent_start.is_some() && top.indent_start_chars.is_none() {
            self.indent_start_chars = None;
        }
        if top.indent_end.is_some() && top.indent_end_chars.is_none() {
            self.indent_end_chars = None;
        }
        if top.first_line.is_some() && top.first_line_chars.is_none() {
            self.first_line_chars = None;
        }
        if top.space_before.is_some() && top.space_before_auto.is_none() {
            self.space_before_auto = None;
        }
        if top.space_after.is_some() && top.space_after_auto.is_none() {
            self.space_after_auto = None;
        }
        self.over(top);
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    End,
    Left,
    Right,
    Center,
    Justify,
    Distribute,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineRule {
    /// Times the height of a single line.
    Multiple(f32),
    AtLeast(f32),
    Exactly(f32),
}

/// Which list a paragraph is an item of. Number 0 takes it out of a list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ListRef {
    pub number: Option<u32>,
    pub level: Option<u8>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Width {
    #[default]
    Auto,
    Points(f32),
    /// 1 is the whole width.
    Part(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RowHeight {
    AtLeast(f32),
    Exactly(f32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CellAlign {
    #[default]
    Top,
    Center,
    Bottom,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextDirection {
    #[default]
    Horizontal,
    /// Lines from right to left, read from top to bottom.
    Down,
    /// Read from bottom to top.
    Up,
}

/// What a position is measured from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Origin {
    Page,
    #[default]
    Margin,
    /// Horizontal only.
    Column,
    /// Vertical only.
    Paragraph,
    Line,
    Character,
    /// The area outside of the margins.
    LeftMargin,
    RightMargin,
    TopMargin,
    BottomMargin,
    InsideMargin,
    OutsideMargin,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Position {
    Offset(f32),
    /// Part of the size of what it is measured from.
    Part(f32),
    /// Left or top.
    Start,
    Center,
    End,
    Inside,
    Outside,
}

impl Default for Position {
    fn default() -> Self {
        Position::Offset(0.0)
    }
}

/// A paragraph that stands in a frame of its own, or whose first letter is dropped.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub width: Option<f32>,
    pub height: Option<RowHeight>,
    pub x: Position,
    pub y: Position,
    pub from_x: Origin,
    pub from_y: Origin,
    pub space_x: f32,
    pub space_y: f32,
    /// Number of lines of a dropped capital.
    pub drop: u32,
    pub drop_in_margin: bool,
    /// Text flows around it.
    pub wrap: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TabStop {
    pub position: f32,
    pub kind: TabKind,
    pub leader: uniview_text::Leader,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabKind {
    #[default]
    Start,
    Center,
    End,
    Decimal,
    /// A vertical line through the paragraph; no stop.
    Bar,
    /// Removes an inherited stop.
    Clear,
}

/// Lay tab stops over inherited ones.
pub fn merge_tabs(below: &mut Vec<TabStop>, top: &[TabStop]) {
    for tab in top {
        below.retain(|old| (old.position - tab.position).abs() > 0.5);
        if tab.kind != TabKind::Clear {
            below.push(tab.clone());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn switches_of_styles_turn_each_other_off() {
        let bold = RunProps { bold: Some(true), ..RunProps::default() };
        let mut heading = bold.clone();
        heading.over_style(&bold);
        assert_eq!(heading.bold, Some(false));
        let mut plain = RunProps::default();
        plain.over_style(&bold);
        assert_eq!(plain.bold, Some(true));
        // Directly on the text, a switch means what it says.
        let mut direct = bold.clone();
        direct.over(&bold);
        assert_eq!(direct.bold, Some(true));
    }

    #[test]
    fn a_length_replaces_characters() {
        let mut below = ParaProps { first_line_chars: Some(2.0), space_before_auto: Some(true), ..ParaProps::default() };
        below.over_para(&ParaProps { first_line: Some(0.0), space_before: Some(6.0), ..ParaProps::default() });
        assert_eq!((below.first_line_chars, below.first_line), (None, Some(0.0)));
        assert_eq!(below.space_before_auto, None);
    }

    #[test]
    fn tabs_replace_and_clear() {
        let at = |position, kind| TabStop { position, kind, ..TabStop::default() };
        let mut tabs = vec![at(10.0, TabKind::Start), at(20.0, TabKind::Start)];
        merge_tabs(&mut tabs, &[at(10.1, TabKind::Clear), at(20.0, TabKind::End), at(30.0, TabKind::Bar)]);
        assert_eq!(tabs, [at(20.0, TabKind::End), at(30.0, TabKind::Bar)]);
    }
}
