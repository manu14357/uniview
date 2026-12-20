//! Paragraphs: text in styles goes in, lines of positioned runs come out.

use crate::breaks::{is_cjk, is_complex, is_space, may_hang, needs_dictionary, script_of, BreakRules, Script};
use crate::fonts::{FontId, Fonts};
use std::ops::Range;
use unicode_bidi::{BidiInfo, Level};
use unicode_segmentation::UnicodeSegmentation;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    /// Left, or right in a right-to-left paragraph.
    #[default]
    Start,
    End,
    Left,
    Right,
    Center,
    /// All lines but the last fill the width.
    Justify,
    /// All lines fill the width, also by spreading letters.
    Distribute,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum LineSpacing {
    /// Times the height of the line's fonts.
    Multiple(f32),
    AtLeast(f32),
    Exactly(f32),
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TabKind {
    #[default]
    Start,
    Center,
    End,
    /// The decimal point stands at the stop.
    Decimal,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Leader {
    #[default]
    None,
    Dot,
    Hyphen,
    Underscore,
    /// Dots in the middle of the line.
    MiddleDot,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct TabStop {
    /// From the start edge of the paragraph's area, not from its indent.
    pub position: f32,
    pub kind: TabKind,
    pub leader: Leader,
}

#[derive(Clone, Debug)]
pub struct ParaProps {
    pub align: Align,
    /// The paragraph runs from right to left.
    pub rtl: bool,
    pub indent_start: f32,
    pub indent_end: f32,
    /// Added to `indent_start` in the first line; negative for a hanging indent.
    pub first_line: f32,
    /// In any order.
    pub tabs: Vec<TabStop>,
    /// Distance of the stops after the last one of `tabs`.
    pub default_tab: f32,
    pub spacing: LineSpacing,
    /// Lines snap to a grid of this pitch (East Asian page grid).
    pub grid: Option<f32>,
    /// East Asian rules for characters that may not start or end a line.
    pub kinsoku: bool,
    /// Latin and Korean words are not split. Nearly always true.
    pub whole_words: bool,
    /// An East Asian full stop or comma may hang over the margin.
    pub hanging_punctuation: bool,
    /// Spaces of a justified line may lose this part of their width to fit one more word.
    pub shrink_spaces: f32,
    /// A line that ends with a line break is justified like any other.
    pub justify_breaks: bool,
    /// The text stands in a vertical (top to bottom) area: East Asian
    /// characters are to be drawn upright, see [`PlacedRun::upright`].
    pub vertical: bool,
}

impl Default for ParaProps {
    fn default() -> Self {
        ParaProps {
            align: Align::Start,
            rtl: false,
            indent_start: 0.0,
            indent_end: 0.0,
            first_line: 0.0,
            tabs: Vec::new(),
            default_tab: 36.0,
            spacing: LineSpacing::Multiple(1.0),
            grid: None,
            kinsoku: true,
            whole_words: true,
            hanging_punctuation: false,
            shrink_spaces: 0.0,
            justify_breaks: false,
            vertical: false,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Caps {
    #[default]
    None,
    All,
    /// Small letters become capitals of 80 % of the size.
    Small,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TextStyle {
    pub font: FontId,
    pub size: f32,
    /// Height of the baseline above that of the line; negative: below.
    pub raise: f32,
    /// Added after every character.
    pub spacing: f32,
    /// Width of the characters, 1 = as the font has them.
    pub h_scale: f32,
    pub caps: Caps,
    /// Comes back with every run: what it means is up to the caller.
    pub tag: u32,
}

impl Default for TextStyle {
    fn default() -> Self {
        TextStyle { font: FontId(0), size: 10.0, raise: 0.0, spacing: 0.0, h_scale: 1.0, caps: Caps::None, tag: 0 }
    }
}

/// A style given to [`ParagraphBuilder::style`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StyleId(u16);

/// Something that stands in a line like a character: a picture, an equation.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ObjectBox {
    pub id: u32,
    pub width: f32,
    /// Height above the baseline.
    pub ascent: f32,
    pub descent: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineEnd {
    /// The next line goes on with the same text.
    Wrapped,
    Paragraph,
    /// One of the `break_` calls of the builder, with its number.
    Break(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Char,
    Space,
    Tab,
    Object,
    Break(u8),
    /// Shown as a hyphen when the line ends here.
    SoftHyphen,
    /// The paragraph mark: no width, but it has a height.
    End,
}

/// What stays together: a character with its marks, or a word of a script
/// whose letters join.
#[derive(Clone, Copy, Debug)]
struct Piece {
    start: u32,
    style: u16,
    kind: Kind,
    /// A line may end after it.
    ends_line: bool,
    advance: f32,
}

/// A style as a run is drawn, with its part of the line's height.
#[derive(Clone, Copy, Debug)]
struct RunStyle {
    style: TextStyle,
    above: f32,
    below: f32,
    hyphen: f32,
}

pub struct ParagraphBuilder<'f> {
    fonts: &'f mut Fonts,
    props: ParaProps,
    text: String,
    pieces: Vec<Piece>,
    styles: Vec<RunStyle>,
    objects: Vec<(u32, ObjectBox)>,
    /// Tabs that lead to a place of the area.
    placed_tabs: Vec<(u32, TabStop)>,
    any_rtl: bool,
}

/// Longer paragraphs are cut: nobody reads them, and positions stay exact.
const MAX_TEXT: usize = 8 << 20;

impl<'f> ParagraphBuilder<'f> {
    pub fn new(fonts: &'f mut Fonts, props: ParaProps) -> Self {
        ParagraphBuilder {
            any_rtl: props.rtl,
            fonts,
            props,
            text: String::new(),
            pieces: Vec::new(),
            styles: Vec::new(),
            objects: Vec::new(),
            placed_tabs: Vec::new(),
        }
    }

    pub fn fonts(&mut self) -> &mut Fonts {
        self.fonts
    }

    /// Add a style. Equal ones are kept once.
    pub fn style(&mut self, style: TextStyle) -> StyleId {
        if let Some(i) = self.styles.iter().rposition(|s| s.style == style) {
            return StyleId(i as u16);
        }
        if self.styles.len() >= usize::from(u16::MAX) {
            return StyleId(u16::MAX - 1);
        }
        let line = self.fonts.get(style.font).line;
        self.styles.push(RunStyle {
            style,
            above: (line.ascent * style.size + style.raise).max(0.0),
            below: ((line.descent + line.gap) * style.size - style.raise).max(0.0),
            hyphen: f32::NAN,
        });
        StyleId((self.styles.len() - 1) as u16)
    }

    /// Add text. Control characters in it are ignored.
    pub fn text(&mut self, text: &str, style: StyleId) {
        match self.styles[usize::from(style.0)].style.caps {
            Caps::None => self.plain(text, style),
            Caps::All => {
                let upper = text.to_uppercase();
                self.plain(&upper, style);
            }
            Caps::Small => self.small_caps(text, style),
        }
    }

    fn small_caps(&mut self, text: &str, style: StyleId) {
        let full = self.styles[usize::from(style.0)];
        let small = self.style(TextStyle { size: full.style.size * 0.8, caps: Caps::None, ..full.style });
        // The line is as high as with the full size.
        let small_style = &mut self.styles[usize::from(small.0)];
        small_style.above = small_style.above.max(full.above);
        small_style.below = small_style.below.max(full.below);
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            let lower = first.is_lowercase();
            let end = rest.find(|c: char| c.is_lowercase() != lower).unwrap_or(rest.len());
            let (part, tail) = rest.split_at(end);
            if lower {
                let upper = part.to_uppercase();
                self.plain(&upper, small);
            } else {
                self.plain(part, style);
            }
            rest = tail;
        }
    }

    fn plain(&mut self, text: &str, id: StyleId) {
        if self.text.len() + text.len() > MAX_TEXT {
            return;
        }
        let RunStyle { style, .. } = self.styles[usize::from(id.0)];
        self.fonts.learn(style.font, text);
        self.pieces.reserve(text.len());
        if text.chars().any(is_complex) {
            self.joined(text, id, style);
            return;
        }
        let em = style.size * style.h_scale;
        for c in text.chars() {
            self.push_char(c, id, self.fonts.char_width(style.font, c) * em + style.spacing);
        }
    }

    fn push_char(&mut self, c: char, style: StyleId, advance: f32) {
        // A line separator in the text would be taken for one of `break_`.
        if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{fffc}') {
            return;
        }
        let kind = match c {
            '\u{ad}' => {
                self.learn_hyphen(style);
                Kind::SoftHyphen
            }
            _ if is_space(c) => Kind::Space,
            _ => Kind::Char,
        };
        let advance = if kind == Kind::SoftHyphen || c == '\u{200b}' { 0.0 } else { advance };
        self.push(c.encode_utf8(&mut [0; 4]), style, kind, advance);
    }

    fn push(&mut self, text: &str, style: StyleId, kind: Kind, advance: f32) {
        self.pieces.push(Piece { start: self.text.len() as u32, style: style.0, kind, ends_line: false, advance });
        self.text.push_str(text);
    }

    fn learn_hyphen(&mut self, style: StyleId) {
        let run = &mut self.styles[usize::from(style.0)];
        if run.hyphen.is_nan() {
            run.hyphen = self.fonts.text_width(run.style.font, run.style.size * run.style.h_scale, "-");
        }
    }

    /// Text with characters that change their shape next to others.
    fn joined(&mut self, text: &str, id: StyleId, style: TextStyle) {
        let em = style.size * style.h_scale;
        // Byte ranges of `text` that stay together.
        let mut parts: Vec<Range<usize>> = Vec::new();
        let mut word: Option<Range<usize>> = None;
        for (at, grapheme) in text.grapheme_indices(true) {
            let range = at..at + grapheme.len();
            if grapheme.chars().any(joins) {
                word = Some(word.map_or(at, |w| w.start)..range.end);
                continue;
            }
            if let Some(word) = word.take() {
                self.split_word(text, word, &mut parts);
            }
            parts.push(range);
        }
        if let Some(word) = word {
            self.split_word(text, word, &mut parts);
        }
        let single = |range: &Range<usize>| {
            let mut chars = text[range.clone()].chars();
            chars.next().filter(|c| chars.next().is_none() && !is_complex(*c))
        };
        let together: Vec<&str> = parts.iter().filter(|r| single(r).is_none()).map(|r| &text[r.clone()]).collect();
        let mut widths = self.fonts.text_widths(style.font, &together).into_iter();
        for range in &parts {
            if let Some(c) = single(range) {
                let advance = self.fonts.char_width(style.font, c) * em + style.spacing;
                self.push_char(c, id, advance);
                continue;
            }
            let part = &text[range.clone()];
            let width = widths.next().unwrap_or(0.5);
            if part.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}' | '\u{fffc}')) {
                continue;
            }
            let letters = if part.chars().any(joins) { part.graphemes(true).count() } else { 1 };
            self.any_rtl |= part.chars().any(|c| script_of(c) == Script::RightToLeft);
            self.push(part, id, Kind::Char, width * em + style.spacing * letters as f32);
        }
    }

    /// Cut a word where a line may end in it, and very long ones anywhere.
    fn split_word(&mut self, text: &str, word: Range<usize>, parts: &mut Vec<Range<usize>>) {
        let part = &text[word.clone()];
        let mut start = 0;
        let mut cut = |at: usize, parts: &mut Vec<Range<usize>>| {
            parts.push(word.start + start..word.start + at);
            start = at;
        };
        if part.chars().any(needs_dictionary) {
            let mut last = 0;
            for end in self.fonts.word_ends(part) {
                if end > last && end < part.len() && part.is_char_boundary(end) {
                    cut(end, parts);
                    last = end;
                }
            }
        } else {
            for (at, _) in part.grapheme_indices(true).step_by(40).skip(1) {
                cut(at, parts);
            }
        }
        cut(part.len(), parts);
    }

    pub fn tab(&mut self, style: StyleId) {
        self.push("\t", style, Kind::Tab, 0.0);
    }

    /// A tab to the start, middle or end of the area, whatever the stops are.
    pub fn placed_tab(&mut self, kind: TabKind, leader: Leader, style: StyleId) {
        self.placed_tabs.push((self.pieces.len() as u32, TabStop { position: 0.0, kind, leader }));
        self.tab(style);
    }

    pub fn object(&mut self, object: ObjectBox, style: StyleId) {
        self.objects.push((self.pieces.len() as u32, object));
        self.push("\u{fffc}", style, Kind::Object, object.width.max(0.0));
    }

    /// End the line here. `number` comes back in [`LineEnd::Break`], to tell a
    /// line break from a page or column break.
    pub fn break_(&mut self, number: u8, style: StyleId) {
        self.push("\u{2028}", style, Kind::Break(number), 0.0);
    }

    /// Length of the text so far, in bytes. [`PlacedRun::source`] counts the same.
    pub fn position(&self) -> usize {
        self.text.len()
    }

    /// `mark` is the style of the paragraph mark: an empty paragraph is as high as that.
    pub fn finish(mut self, mark: StyleId) -> Paragraph {
        self.props.tabs.sort_by(|a, b| a.position.total_cmp(&b.position));
        self.mark_line_ends();
        self.push("", mark, Kind::End, 0.0);
        let levels = if self.any_rtl { self.levels() } else { Vec::new() };
        Paragraph {
            props: self.props,
            text: self.text,
            pieces: self.pieces,
            styles: self.styles,
            objects: self.objects,
            placed_tabs: self.placed_tabs,
            levels,
        }
    }

    fn mark_line_ends(&mut self) {
        let rules = BreakRules { kinsoku: self.props.kinsoku, whole_words: self.props.whole_words };
        let mut before = None;
        for i in 0..self.pieces.len() {
            let next = self.pieces.get(i + 1).map(|p| p.start as usize);
            let piece = &self.pieces[i];
            let text = &self.text[piece.start as usize..next.unwrap_or(self.text.len())];
            let last = text.chars().next_back();
            let following = next.and_then(|at| self.text[at..].chars().next());
            self.pieces[i].ends_line = match (piece.kind, last, following) {
                (Kind::Space | Kind::Tab | Kind::SoftHyphen, ..) => true,
                (_, _, None) => false,
                (Kind::Object, _, Some(b)) => !matches!(b, '\u{a0}' | '\u{2060}' | ',' | '.' | ')'),
                (_, Some(a), Some('\u{fffc}')) => !matches!(a, '\u{a0}' | '\u{2060}' | '('),
                (Kind::Char, Some(a), Some(b)) => {
                    needs_dictionary(a) && needs_dictionary(b) || rules.between(before, a, b)
                }
                _ => false,
            };
            before = last;
        }
    }

    /// Bidirectional level of every piece.
    fn levels(&self) -> Vec<Level> {
        let base = if self.props.rtl { Level::rtl() } else { Level::ltr() };
        let info = BidiInfo::new(&self.text, Some(base));
        self.pieces.iter().map(|p| info.levels.get(p.start as usize).copied().unwrap_or(base)).collect()
    }
}

fn joins(c: char) -> bool {
    matches!(script_of(c), Script::RightToLeft | Script::Complex) || needs_dictionary(c)
}

/// A paragraph that is ready to be broken into lines of any width.
pub struct Paragraph {
    props: ParaProps,
    text: String,
    pieces: Vec<Piece>,
    styles: Vec<RunStyle>,
    objects: Vec<(u32, ObjectBox)>,
    /// Tabs that lead to a place of the area.
    placed_tabs: Vec<(u32, TabStop)>,
    /// Empty when everything runs from left to right.
    levels: Vec<Level>,
}

/// One line. Give `end` to [`Paragraph::line`] for the next one.
#[derive(Clone, Debug)]
pub struct Line {
    pub start: usize,
    pub end: usize,
    pub height: f32,
    /// From the top of the line.
    pub baseline: f32,
    /// What the fonts and objects of the line need above and below the baseline.
    pub ascent: f32,
    pub descent: f32,
    /// Width of the text without the spaces at its end.
    pub width: f32,
    pub ends_with: LineEnd,
    /// Start edge of the text, and where it has to end.
    from: f32,
    limit: f32,
    /// End of the last piece that is not white space.
    visible: usize,
    /// The line ends with a hyphen that is not in the text.
    hyphen: bool,
    tabs: Vec<PlacedTab>,
}

#[derive(Clone, Copy, Debug)]
struct PlacedTab {
    piece: usize,
    width: f32,
    leader: Leader,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RunKind {
    Text,
    /// The object with this id.
    Object(u32),
    /// Empty space: draw nothing but underlines and backgrounds.
    Tab,
    /// The dots of a tab; not part of the text.
    Leader,
    /// A hyphen that only stands at the end of the line; not part of the text.
    Hyphen,
}

/// Characters that stay together when text is drawn.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cluster {
    /// In UTF-16 units, as JavaScript counts.
    pub len: u16,
    /// To the next cluster, with letter spacing and justification.
    pub advance: f32,
}

#[derive(Clone, Debug)]
pub struct PlacedRun {
    pub kind: RunKind,
    /// Left edge, from the left edge of the paragraph's area.
    pub x: f32,
    pub width: f32,
    /// The text runs from right to left: the first cluster is the rightmost.
    pub rtl: bool,
    /// Turn every character back by 90 degrees (see [`ParaProps::vertical`]).
    pub upright: bool,
    pub font: FontId,
    pub size: f32,
    pub raise: f32,
    pub h_scale: f32,
    pub tag: u32,
    /// The characters do not stand where the font puts them: the line is
    /// justified or the letters are spaced.
    pub spread: bool,
    /// Where the run starts in the text given to the builder, in bytes.
    pub source: u32,
    text: Range<u32>,
    clusters: Range<u32>,
}

/// The runs of one or more lines, from left to right within a line.
#[derive(Default)]
pub struct Placed {
    pub runs: Vec<PlacedRun>,
    text: String,
    clusters: Vec<Cluster>,
}

impl Placed {
    pub fn clear(&mut self) {
        self.runs.clear();
        self.text.clear();
        self.clusters.clear();
    }

    pub fn text(&self, run: &PlacedRun) -> &str {
        &self.text[run.text.start as usize..run.text.end as usize]
    }

    pub fn clusters(&self, run: &PlacedRun) -> &[Cluster] {
        &self.clusters[run.clusters.start as usize..run.clusters.end as usize]
    }

    fn here(&self) -> (Range<u32>, Range<u32>) {
        let (text, cluster) = (self.text.len() as u32, self.clusters.len() as u32);
        (text..text, cluster..cluster)
    }
}

/// Rounding errors must not push a word to the next line.
const EPSILON: f32 = 0.02;

/// The text after the last tab, while a line is filled.
#[derive(Clone, Copy)]
struct Segment {
    /// End of the text before the tab.
    from: f32,
    stop: Option<TabStop>,
    /// Width of the text after the tab.
    width: f32,
    /// Width up to the decimal point, once there is one.
    point: Option<f32>,
    /// Width of the spaces after the tab.
    spaces: f32,
}

impl Segment {
    fn new(from: f32, stop: Option<TabStop>) -> Self {
        Segment { from, stop, width: 0.0, point: None, spaces: 0.0 }
    }

    fn tab_width(&self) -> f32 {
        let Some(stop) = self.stop else { return 0.0 };
        let taken = match stop.kind {
            TabKind::Start => 0.0,
            TabKind::Center => self.width / 2.0,
            TabKind::End => self.width,
            TabKind::Decimal => self.point.unwrap_or(self.width),
        };
        (stop.position - self.from - taken).max(0.0)
    }

    fn end(&self) -> f32 {
        self.from + self.tab_width() + self.width
    }
}

/// A place where the line can end.
#[derive(Clone, Copy)]
struct End {
    piece: usize,
    /// End of the visible text, and the first piece after it.
    x: f32,
    visible: usize,
    tabs: usize,
    tab_width: f32,
    hyphen: bool,
}

impl Paragraph {
    pub fn props(&self) -> &ParaProps {
        &self.props
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// What [`Line::end`] is for the last line.
    pub fn len(&self) -> usize {
        self.pieces.len()
    }

    /// Nothing but the paragraph mark.
    pub fn is_empty(&self) -> bool {
        self.pieces.len() == 1
    }

    /// Where in the text given to the builder a line starts or ends, in bytes.
    pub fn position(&self, at: usize) -> usize {
        self.pieces.get(at).map_or(self.text.len(), |piece| piece.start as usize)
    }

    /// The line that starts at `at` (0, or `end` of the line before) in an
    /// area `width` wide. `None` at the end of the paragraph.
    pub fn line(&self, at: usize, width: f32) -> Option<Line> {
        self.line_between(at, width, 0.0, width)
    }

    /// As [`Paragraph::line`], for a line that has less room than the area,
    /// for example next to a picture: from `left` to `right`.
    pub fn line_between(&self, at: usize, width: f32, left: f32, right: f32) -> Option<Line> {
        if at >= self.pieces.len() {
            return None;
        }
        let props = &self.props;
        let (near, far) = if props.rtl { (width - right, width - left) } else { (left, right) };
        let first = if at == 0 { props.first_line } else { 0.0 };
        let mut from = props.indent_start + first;
        if near > 0.0 {
            from = from.max(near);
        }
        let mut limit = (width - props.indent_end).min(far).max(from);

        let mut segment = Segment::new(from, None);
        let mut tabs: Vec<PlacedTab> = Vec::new();
        let (mut visible, mut visible_end) = (at, from);
        // Width of the spaces within the visible text, for the line that could end at `last`.
        let (mut inner_spaces, mut last_spaces) = (0.0, 0.0);
        let mut last: Option<End> = None;
        let mut end: Option<End> = None;
        let here = |piece, x, visible, tabs, tab_width| End { piece, x, visible, tabs, tab_width, hyphen: false };
        let mut i = at;
        while let Some(piece) = self.pieces.get(i) {
            match piece.kind {
                Kind::Space => {
                    self.find_point(piece, &mut segment);
                    segment.width += piece.advance;
                    segment.spaces += piece.advance;
                }
                Kind::Tab => {
                    let x = segment.end();
                    let (stop, custom) = match self.placed_stop(i, width).filter(|stop| stop.position > x) {
                        Some(stop) => (stop, true),
                        None => self.next_stop(x),
                    };
                    if stop.position > limit + EPSILON {
                        if custom {
                            limit = stop.position;
                        } else if i > at {
                            // The tab itself goes to the next line.
                            let tab_width = segment.tab_width();
                            end = Some(here(i, visible_end, visible, tabs.len(), tab_width));
                            break;
                        }
                    }
                    if let Some(tab) = tabs.last_mut() {
                        tab.width = segment.tab_width();
                    }
                    segment = Segment::new(x, Some(stop));
                    tabs.push(PlacedTab { piece: i, width: 0.0, leader: stop.leader });
                    (visible, visible_end) = (i + 1, segment.end());
                }
                Kind::Break(_) | Kind::End => {
                    let tab_width = segment.tab_width();
                    end = Some(here(i + 1, visible_end, visible, tabs.len(), tab_width));
                    break;
                }
                Kind::Char | Kind::Object | Kind::SoftHyphen => {
                    self.find_point(piece, &mut segment);
                    let mut next = segment;
                    next.width += piece.advance;
                    // Letter spacing after the last character does not count.
                    let spacing = self.styles[usize::from(piece.style)].style.spacing.max(0.0);
                    let x = next.end() - spacing;
                    let room = limit + EPSILON + props.shrink_spaces * segment.spaces;
                    let hangs = || props.hanging_punctuation && x - piece.advance <= limit && self.hangs(piece);
                    // What is wider than the line has to go somewhere.
                    if x > room && i > at && !hangs() {
                        break;
                    }
                    segment = next;
                    if piece.kind != Kind::SoftHyphen {
                        (visible, visible_end) = (i + 1, x);
                        inner_spaces = segment.spaces;
                    }
                }
            }
            if piece.ends_line {
                let mut here = here(i + 1, visible_end, visible, tabs.len(), segment.tab_width());
                if piece.kind == Kind::SoftHyphen {
                    here.x = segment.end() + self.styles[usize::from(piece.style)].hyphen;
                    (here.visible, here.hyphen) = (i + 1, true);
                }
                let fits = here.x <= limit + EPSILON;
                // Narrower spaces are only better than wider ones when they change less.
                let better = |last: End| (here.x - limit) * last_spaces <= (limit - last.x) * inner_spaces;
                if fits || !here.hyphen && last.is_none_or(better) {
                    last = Some(here);
                    last_spaces = inner_spaces;
                }
            }
            i += 1;
        }
        // Without a place to break, the line ends in the middle of a word.
        let end = end
            .or(last)
            .unwrap_or_else(|| here(i.max(at + 1), visible_end, visible, tabs.len(), segment.tab_width()));
        tabs.truncate(end.tabs);
        if let Some(tab) = tabs.last_mut() {
            tab.width = end.tab_width;
        }
        let mut line = Line {
            start: at,
            end: end.piece,
            height: 0.0,
            baseline: 0.0,
            ascent: 0.0,
            descent: 0.0,
            width: end.x - from,
            ends_with: match self.pieces[end.piece - 1].kind {
                Kind::End => LineEnd::Paragraph,
                Kind::Break(number) => LineEnd::Break(number),
                _ => LineEnd::Wrapped,
            },
            from,
            limit,
            visible: end.visible,
            hyphen: end.hyphen,
            tabs,
        };
        self.measure_height(&mut line);
        Some(line)
    }

    /// Note where the decimal point is, which is also the end of a number without one.
    fn find_point(&self, piece: &Piece, segment: &mut Segment) {
        let decimal = segment.stop.is_some_and(|stop| stop.kind == TabKind::Decimal);
        if !decimal || segment.point.is_some() || segment.width == 0.0 {
            return;
        }
        let mut rest = self.text[piece.start as usize..].chars().take_while(|c| !c.is_whitespace());
        let ends = match rest.next() {
            Some('0'..='9') => false,
            // A comma groups thousands when a point or another comma follows.
            Some(',') => !rest.any(|c| c == '.' || c == ','),
            _ => true,
        };
        if ends {
            segment.point = Some(segment.width);
        }
    }

    fn hangs(&self, piece: &Piece) -> bool {
        self.text[piece.start as usize..].chars().next().is_some_and(may_hang)
    }

    fn placed_stop(&self, piece: usize, width: f32) -> Option<TabStop> {
        let at = self.placed_tabs.binary_search_by_key(&(piece as u32), |(i, _)| *i).ok()?;
        let stop = self.placed_tabs[at].1;
        let position = match stop.kind {
            TabKind::Start => 0.0,
            TabKind::Center => width / 2.0,
            TabKind::End | TabKind::Decimal => width,
        };
        Some(TabStop { position, ..stop })
    }

    /// The next tab stop after `x`, and whether the document set it.
    fn next_stop(&self, x: f32) -> (TabStop, bool) {
        let props = &self.props;
        let custom = props.tabs.iter().find(|stop| stop.position > x + EPSILON).copied();
        // A hanging indent is a tab stop too.
        let hanging = (props.first_line < 0.0 && props.indent_start > x + EPSILON)
            .then_some(TabStop { position: props.indent_start, ..TabStop::default() });
        match (custom, hanging) {
            (Some(a), Some(b)) => return (if b.position < a.position { b } else { a }, true),
            (Some(stop), None) | (None, Some(stop)) => return (stop, true),
            _ => {}
        }
        let step = if props.default_tab > 0.5 { props.default_tab } else { 36.0 };
        let position = ((x + EPSILON) / step).floor() * step + step;
        (TabStop { position, ..TabStop::default() }, false)
    }

    fn measure_height(&self, line: &mut Line) {
        let (mut above, mut below) = (0.0f32, 0.0f32);
        let (mut text_above, mut text_below) = (0.0f32, 0.0f32);
        let mut style = u16::MAX;
        for i in line.start..line.end {
            let piece = &self.pieces[i];
            if piece.kind == Kind::Object {
                if let Some(object) = self.object_at(i) {
                    above = above.max(object.ascent);
                    below = below.max(object.descent);
                }
            } else if piece.style != style {
                style = piece.style;
                let run = &self.styles[usize::from(style)];
                text_above = text_above.max(run.above);
                text_below = text_below.max(run.below);
            }
        }
        above = above.max(text_above);
        below = below.max(text_below);
        (line.ascent, line.descent) = (above, below);
        let mut natural = above + below;
        if let Some(pitch) = self.props.grid.filter(|pitch| *pitch > 1.0) {
            let cells = (natural / pitch - 0.01).ceil().max(1.0) * pitch;
            above += (cells - natural) / 2.0;
            natural = cells;
        }
        (line.height, line.baseline) = match self.props.spacing {
            // Room is added below the text, and taken away above it.
            LineSpacing::Multiple(times) => {
                let has_objects = line.ascent > text_above || line.descent > text_below;
                let text = if has_objects { text_above + text_below } else { natural };
                let extra = text * (times.clamp(0.06, 132.0) - 1.0);
                (natural + extra, above + extra.min(0.0))
            }
            LineSpacing::AtLeast(least) => (natural.max(least), above + (least - natural).max(0.0)),
            LineSpacing::Exactly(height) => (height, height * 0.8),
        };
    }

    fn object_at(&self, piece: usize) -> Option<ObjectBox> {
        let at = self.objects.binary_search_by_key(&(piece as u32), |(i, _)| *i).ok()?;
        Some(self.objects[at].1)
    }

    /// Position the runs of `line`, appending to `out`. `width` is that of the area.
    pub fn place(&self, line: &Line, width: f32, out: &mut Placed) {
        let mut advances: Vec<f32> = Vec::with_capacity(line.end - line.start);
        let mut tabs = line.tabs.iter();
        let slack = line.limit - line.from - line.width;
        for (i, piece) in self.pieces[line.start..line.end].iter().enumerate() {
            advances.push(match piece.kind {
                Kind::Tab => tabs.next().map_or(0.0, |tab| tab.width),
                Kind::Space if line.start + i >= line.visible => 0.0,
                _ => piece.advance,
            });
        }
        let (offset, mut room) = self.align(line, slack, &mut advances);
        // Spaces at the end take what is left of the line at most.
        for i in line.visible.max(line.start)..line.end {
            if self.pieces[i].kind == Kind::Space {
                advances[i - line.start] = self.pieces[i].advance.min(room);
                room -= advances[i - line.start];
            }
        }
        let total: f32 = advances.iter().sum();
        let left = if self.props.rtl { width - line.from - offset - total } else { line.from + offset };
        let mut x = left;
        for group in self.visual_order(line) {
            let advances = &advances[group.pieces.start - line.start..group.pieces.end - line.start];
            let group_width: f32 = advances.iter().sum();
            self.emit(line, &group, x, group_width, advances, out);
            x += group_width;
        }
        if line.hyphen {
            self.emit_hyphen(line, left, x, out);
        }
    }

    /// Spread the room that is left. Returns how far the text moves from its
    /// start, and the room after it.
    fn align(&self, line: &Line, slack: f32, advances: &mut [f32]) -> (f32, f32) {
        let last = match line.ends_with {
            LineEnd::Wrapped => false,
            LineEnd::Paragraph => true,
            LineEnd::Break(_) => !self.props.justify_breaks,
        };
        let (align, rtl) = (self.props.align, self.props.rtl);
        let slack_after = slack.max(0.0);
        match align {
            Align::Center => return (slack_after / 2.0, slack_after / 2.0),
            Align::End => return (slack_after, 0.0),
            Align::Left if rtl => return (slack_after, 0.0),
            Align::Right if !rtl => return (slack_after, 0.0),
            Align::Start | Align::Left | Align::Right => return (0.0, slack_after),
            Align::Justify if last && slack >= 0.0 => return (0.0, slack_after),
            Align::Justify | Align::Distribute => {}
        }
        let from = line.tabs.last().map_or(line.start, |tab| tab.piece + 1);
        let to = line.visible.max(from);
        let stretches = |i: usize| {
            self.pieces[i].kind == Kind::Space
                || slack > 0.0
                    && i + 1 < to
                    && (align == Align::Distribute || self.is_east_asian(i) || self.is_east_asian(i + 1))
        };
        let gaps = (from..to).filter(|i| stretches(*i)).count();
        if gaps == 0 {
            return (0.0, slack_after);
        }
        for i in (from..to).filter(|i| stretches(*i)) {
            advances[i - line.start] += slack / gaps as f32;
        }
        (0.0, 0.0)
    }

    fn is_east_asian(&self, piece: usize) -> bool {
        let piece = &self.pieces[piece];
        piece.kind == Kind::Char && self.text[piece.start as usize..].chars().next().is_some_and(is_cjk)
    }

    /// The pieces of a line in groups that are drawn together, from left to right.
    fn visual_order(&self, line: &Line) -> Vec<Group> {
        let base = if self.props.rtl { Level::rtl() } else { Level::ltr() };
        let mut groups: Vec<Group> = Vec::new();
        for i in line.start..line.end {
            let piece = &self.pieces[i];
            if matches!(piece.kind, Kind::Break(_) | Kind::End) {
                continue;
            }
            let outside = piece.kind == Kind::Tab || i >= line.visible;
            let level = if outside { base } else { self.levels.get(i).copied().unwrap_or(base) };
            let text = matches!(piece.kind, Kind::Char | Kind::Space | Kind::SoftHyphen);
            let upright = self.props.vertical && self.is_east_asian(i);
            match groups.last_mut() {
                Some(group)
                    if text
                        && group.text
                        && (group.style, group.level, group.upright) == (piece.style, level, upright) =>
                {
                    group.pieces.end = i + 1;
                }
                _ => groups.push(Group { pieces: i..i + 1, style: piece.style, level, text, upright }),
            }
        }
        // Rule L2 of UAX #9: turn around every stretch of at least this level.
        let highest = groups.iter().map(|g| g.level.number()).max().unwrap_or(0);
        for level in (1..=highest).rev() {
            let mut i = 0;
            while i < groups.len() {
                let end = groups[i..].iter().position(|g| g.level.number() < level).map_or(groups.len(), |n| i + n);
                groups[i..end].reverse();
                i = end + 1;
            }
        }
        groups
    }

    fn emit(&self, line: &Line, group: &Group, x: f32, width: f32, advances: &[f32], out: &mut Placed) {
        let first = group.pieces.start;
        let piece = &self.pieces[first];
        let TextStyle { font, size, raise, h_scale, tag, spacing, .. } = self.styles[usize::from(piece.style)].style;
        let (text, clusters) = out.here();
        let mut run = PlacedRun {
            kind: RunKind::Text,
            x,
            width,
            rtl: group.level.is_rtl(),
            upright: group.upright,
            font,
            size,
            raise,
            h_scale,
            tag,
            spread: spacing != 0.0,
            source: piece.start,
            text,
            clusters,
        };
        match piece.kind {
            Kind::Object => run.kind = RunKind::Object(self.object_at(first).map_or(0, |object| object.id)),
            Kind::Tab => {
                let leader = line.tabs.iter().find(|tab| tab.piece == first).map_or(Leader::None, |tab| tab.leader);
                emit_leader(leader, &run, out);
                run.kind = RunKind::Tab;
                (run.text, run.clusters) = out.here();
            }
            _ => {
                for (i, advance) in group.pieces.clone().zip(advances) {
                    if self.pieces[i].kind == Kind::SoftHyphen {
                        continue;
                    }
                    run.spread |= *advance != self.pieces[i].advance;
                    let text = self.piece_text(i);
                    out.clusters.push(Cluster { len: text.encode_utf16().count() as u16, advance: *advance });
                    out.text.push_str(text);
                }
                (run.text.end, run.clusters.end) = (out.text.len() as u32, out.clusters.len() as u32);
                if run.text.is_empty() {
                    return;
                }
            }
        }
        out.runs.push(run);
    }

    fn piece_text(&self, i: usize) -> &str {
        let end = self.pieces.get(i + 1).map_or(self.text.len(), |next| next.start as usize);
        &self.text[self.pieces[i].start as usize..end]
    }

    fn emit_hyphen(&self, line: &Line, left: f32, right: f32, out: &mut Placed) {
        let piece = &self.pieces[line.end - 1];
        let RunStyle { style, hyphen, .. } = self.styles[usize::from(piece.style)];
        let (mut text, mut clusters) = out.here();
        out.text.push('-');
        out.clusters.push(Cluster { len: 1, advance: hyphen });
        text.end += 1;
        clusters.end += 1;
        out.runs.push(PlacedRun {
            kind: RunKind::Hyphen,
            x: if self.props.rtl { left - hyphen } else { right },
            width: hyphen,
            rtl: false,
            upright: false,
            font: style.font,
            size: style.size,
            raise: style.raise,
            h_scale: style.h_scale,
            tag: style.tag,
            spread: false,
            source: piece.start,
            text,
            clusters,
        });
    }

    /// Width of the paragraph on one line, and of its widest unbreakable
    /// part: what a table column needs at most and at least.
    pub fn widths(&self) -> (f32, f32) {
        let props = &self.props;
        let indent = props.indent_start + props.indent_end;
        let (mut widest, mut unbreakable) = (0.0f32, 0.0f32);
        let (mut line, mut word, mut spaces) = (props.first_line, props.first_line.max(0.0), 0.0);
        for piece in &self.pieces {
            match piece.kind {
                Kind::Space => spaces += piece.advance,
                Kind::Tab => {
                    let (stop, _) = self.next_stop(props.indent_start + line + spaces);
                    line = stop.position - props.indent_start;
                    (spaces, word) = (0.0, 0.0);
                }
                Kind::Break(_) | Kind::End => {
                    widest = widest.max(line);
                    (line, word, spaces) = (0.0, 0.0, 0.0);
                }
                _ => {
                    line += spaces + piece.advance;
                    word += piece.advance;
                    spaces = 0.0;
                    unbreakable = unbreakable.max(word);
                }
            }
            if piece.ends_line {
                word = 0.0;
            }
        }
        (widest.max(0.0) + indent, unbreakable + indent)
    }
}

/// Dots that stand below each other in all lines.
fn emit_leader(leader: Leader, tab: &PlacedRun, out: &mut Placed) {
    let (c, em) = match leader {
        Leader::None => return,
        Leader::Dot => ('.', 0.25),
        Leader::Hyphen => ('-', 0.333),
        Leader::Underscore => ('_', 0.5),
        Leader::MiddleDot => ('·', 0.25),
    };
    let step = (em * tab.size).max(0.5);
    let first = (tab.x / step).ceil() * step;
    let count = ((tab.x + tab.width - first) / step).floor().clamp(0.0, 5000.0) as usize;
    if count == 0 {
        return;
    }
    let (mut text, mut clusters) = out.here();
    out.text.extend(std::iter::repeat_n(c, count));
    out.clusters.extend(std::iter::repeat_n(Cluster { len: 1, advance: step }, count));
    (text.end, clusters.end) = (out.text.len() as u32, out.clusters.len() as u32);
    let width = step * count as f32;
    let run = PlacedRun { kind: RunKind::Leader, x: first, width, rtl: false, spread: true, text, clusters, ..tab.clone() };
    out.runs.push(run);
}

/// Neighbouring pieces that are drawn as one run.
struct Group {
    pieces: Range<usize>,
    style: u16,
    level: Level,
    text: bool,
    upright: bool,
}

#[cfg(test)]
mod tests;
