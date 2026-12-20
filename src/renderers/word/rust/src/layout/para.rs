//! Makes a paragraph ready for the layout: its text in fonts, the things that
//! stand in it, and the space and lines around it.

use super::cascade::{self, Cascade};
use super::math::{self, MathBox};
use crate::document::Document;
use crate::model::*;
use crate::numbers::format_number;
use crate::props::{self, Border, Edges, FontName, FontSlot, LineRule, LineStyle, Rgb, RunProps, Underline, VerticalAlign};
use crate::styles::PartProps;
use std::collections::HashMap;
use std::rc::Rc;
use uniview_text::{
    is_cjk, is_symbol_font, script_of, symbol_to_unicode, Align, Caps, FontId, Fonts, LineSpacing, ObjectBox,
    ParagraphBuilder, Script, StyleId, TextStyle,
};

/// How a run looks beyond its font: what the `tag` of a placed run means.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    /// `None`: black, or white on a dark background.
    pub color: Option<Rgb>,
    pub underline: Option<Underline>,
    pub strike: Option<LineStyle>,
    pub back: Option<Rgb>,
    pub border: Option<Border>,
    pub link: u32,
    pub emphasis: Option<char>,
    /// Drawn as an outline.
    pub hollow: bool,
    pub shadow: bool,
}

/// Something that stands in a line like a letter.
#[derive(Debug)]
pub enum Object {
    Drawing(Rc<Drawing>),
    Math(MathBox, Option<Rgb>),
    Ruby(Ruby),
    /// The picture of a bullet, with its side.
    Bullet(Rc<str>, f32),
}

/// Text with a small reading above it.
#[derive(Debug)]
pub struct Ruby {
    pub base: Rc<str>,
    pub reading: Rc<str>,
    pub font: FontId,
    pub size: f32,
    pub reading_size: f32,
    pub color: Option<Rgb>,
}

/// Something without a width at a place of the text.
#[derive(Clone, Debug)]
pub enum Mark {
    Anchor(Rc<Anchor>),
    Note { kind: NoteKind, id: i32 },
    Bookmark(Rc<str>),
    /// Where the program that saved the file started a new page.
    SavedPage,
}

pub struct Para {
    pub text: uniview_text::Paragraph,
    pub looks: Vec<Look>,
    /// With the link each is part of.
    pub objects: Vec<(Object, u32)>,
    /// By their position in the text, in bytes.
    pub marks: Vec<(usize, Mark)>,
    pub before: f32,
    pub after: f32,
    /// The space before, and the one after, was left to the program.
    pub auto_space: (bool, bool),
    /// The spaces are the ones of web pages, which do not add up.
    pub contextual: bool,
    pub style: Option<Rc<str>>,
    pub keep_next: bool,
    pub keep_lines: bool,
    pub page_break_before: bool,
    pub widow_control: bool,
    pub borders: Edges<Option<Border>>,
    pub border_between: Option<Border>,
    pub shade: Option<Rgb>,
    /// Left and right.
    pub indent: (f32, f32),
    pub first_line: f32,
    /// Positions of vertical lines.
    pub bars: Vec<f32>,
    pub frame: Option<props::Frame>,
    pub no_line_number: bool,
    /// Where in the text a page ends, in bytes.
    pub page_breaks: Vec<usize>,
    /// It says the number of its page, or how many pages there are.
    pub says_page: bool,
    pub says_total: bool,
    /// What it was made from, if it has to be made again.
    pub origin: Option<(Rc<Paragraph>, Context)>,
    pub ends_section: bool,
    /// Nothing of it shows, not even its mark.
    pub hidden: bool,
}

/// Numbers that the text of a paragraph may show.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Numbers {
    pub page: i64,
    pub page_format: NumberFormat,
    pub pages: i64,
    pub section_pages: i64,
}

/// What is around a paragraph.
#[derive(Clone, Default)]
pub struct Context {
    /// The part of a table style that counts for the cell.
    pub table: Option<Rc<PartProps>>,
    pub numbers: Numbers,
    /// Pitch of the page's grid, if lines snap to it.
    pub grid: Option<f32>,
    pub character_grid: f32,
    /// The number of the note that the paragraph is in.
    pub note: Option<Rc<str>>,
    /// East Asian text stands upright in lines that run from top to bottom.
    pub vertical: bool,
    /// Background behind the paragraph, for automatic colours.
    pub back: Option<Rgb>,
    /// Colour of text that names none, given by the style of a shape.
    pub ink: Option<Rgb>,
}

/// Numbers of the notes, given in the order in which they are met.
#[derive(Default)]
pub struct NoteNumbers {
    known: HashMap<(NoteKind, i32), i64>,
    last: [i64; 2],
}

impl NoteNumbers {
    pub fn of(&mut self, kind: NoteKind, id: i32, format: &NoteFormat) -> i64 {
        let last = &mut self.last[usize::from(kind == NoteKind::Endnote)];
        *self.known.entry((kind, id)).or_insert_with(|| {
            *last = if *last == 0 { format.start.unwrap_or(1) } else { last.saturating_add(1) };
            *last
        })
    }

    /// Start at the first number again, for notes not met before.
    pub fn restart(&mut self, kind: NoteKind) {
        self.last[usize::from(kind == NoteKind::Endnote)] = 0;
    }

    /// The number as it is written.
    pub fn text(&mut self, kind: NoteKind, id: i32, section: &Section) -> String {
        let (format, usual) = match kind {
            NoteKind::Footnote => (section.footnote_format, NumberFormat::Decimal),
            NoteKind::Endnote => (section.endnote_format, NumberFormat::LowerRoman),
        };
        format_number(self.of(kind, id, &format), format.format.unwrap_or(usual))
    }
}

/// What "automatic" space before and after a paragraph comes to.
const AUTO_SPACE: f32 = 14.0;

pub struct ParaMaker<'a> {
    pub document: &'a Document,
    pub fonts: &'a mut Fonts,
    pub cascade: &'a mut Cascade,
    pub notes: &'a mut NoteNumbers,
    pub section: &'a Section,
}

impl ParaMaker<'_> {
    pub fn make(&mut self, p: &Paragraph, context: &Context) -> Para {
        let document = self.document;
        let base = self.cascade.paragraph(document, p, context.table.as_ref());
        let (para, base_run) = (&base.para, &base.run);
        let size = base_run.size.unwrap_or(10.0);
        let chars = |count: Option<f32>| count.map(|count| count * size);
        let mut indent_start = chars(para.indent_start_chars).or(para.indent_start).unwrap_or(0.0);
        let indent_end = chars(para.indent_end_chars).or(para.indent_end).unwrap_or(0.0);
        let mut first_line = chars(para.first_line_chars).or(para.first_line).unwrap_or(0.0);
        if let Some(hanging) = para.first_line_chars.filter(|c| *c < 0.0) {
            indent_start = indent_start.max(-hanging * size);
        }
        let rtl = para.rtl.unwrap_or(false);
        let mut align = text_align(para.align.unwrap_or_default());
        if is_equation(p) && matches!(align, Align::Start | Align::Justify) {
            align = Align::Center;
        }
        let label = p.label.as_ref();
        let label_run = label.map(|label| {
            let mut props = cascade::run(document, base_run, &p.mark);
            // Underlines and the like of the text do not reach the number.
            props.underline = None;
            props.over(&label.props);
            props
        });
        if let (Some(label), Some(props)) = (label, &label_run) {
            first_line -= self.label_before(label, props);
        }

        let snaps = para.snap_to_grid.unwrap_or(true);
        let text_props = uniview_text::ParaProps {
            align,
            rtl,
            indent_start,
            indent_end,
            first_line,
            tabs: base.tabs.iter().filter_map(tab_stop).collect(),
            default_tab: document.settings.default_tab,
            spacing: match para.line.unwrap_or(LineRule::Multiple(1.0)) {
                LineRule::Multiple(times) => LineSpacing::Multiple(times),
                LineRule::AtLeast(least) => LineSpacing::AtLeast(least),
                LineRule::Exactly(height) => LineSpacing::Exactly(height),
            },
            grid: context.grid.filter(|_| snaps),
            kinsoku: para.kinsoku.unwrap_or(true),
            whole_words: para.whole_words.unwrap_or(true),
            hanging_punctuation: para.hanging_punctuation.unwrap_or(true),
            // Since Word 2013 a word may still go on a justified line if its spaces can make room.
            shrink_spaces: if para.align == Some(props::Align::Justify) && document.settings.compatibility >= 15 { 0.25 } else { 0.0 },
            justify_breaks: document.settings.justify_breaks,
            vertical: context.vertical,
        };
        let mut made = Made::default();
        let mut runs = Runs {
            document,
            section: self.section,
            notes: self.notes,
            context,
            base: base_run,
            spacing: if snaps { context.character_grid } else { 0.0 },
            builder: ParagraphBuilder::new(self.fonts, text_props),
            made: &mut made,
            last: None,
        };
        if let (Some(label), Some(props)) = (label, &label_run) {
            runs.label(label, props);
        }
        let mut visible = label.is_some();
        for inline in &p.content {
            visible |= runs.inline(inline);
        }
        let mark = cascade::run(document, base_run, &p.mark);
        let end = runs.style(&mark, FontSlot::Latin, 0);
        let text = runs.builder.finish(end);

        let on = |switch: Option<bool>| switch == Some(true);
        let space = |auto: bool, given: Option<f32>| match auto {
            true if label.is_some() => 0.0,
            true => AUTO_SPACE,
            false => given.unwrap_or(0.0).max(0.0),
        };
        Para {
            text,
            looks: made.looks,
            objects: made.objects,
            marks: made.marks,
            before: space(on(para.space_before_auto), para.space_before),
            after: space(on(para.space_after_auto), para.space_after),
            auto_space: (on(para.space_before_auto), on(para.space_after_auto)),
            contextual: on(para.contextual_spacing),
            style: p.style.clone().or_else(|| document.styles.paragraph.clone()),
            keep_next: on(para.keep_next),
            keep_lines: on(para.keep_lines),
            page_break_before: on(para.page_break_before),
            widow_control: para.widow_control.unwrap_or(true),
            borders: Edges {
                top: para.border_top.flatten(),
                right: para.border_right.flatten(),
                bottom: para.border_bottom.flatten(),
                left: para.border_left.flatten(),
            },
            border_between: para.border_between.flatten(),
            shade: para.shade.flatten(),
            indent: if rtl { (indent_end, indent_start) } else { (indent_start, indent_end) },
            first_line,
            bars: base.tabs.iter().filter(|tab| tab.kind == props::TabKind::Bar).map(|tab| tab.position).collect(),
            frame: para.frame,
            no_line_number: on(para.suppress_line_numbers),
            page_breaks: made.page_breaks,
            says_page: made.says_page,
            says_total: made.says_total,
            origin: None,
            ends_section: p.ends_section,
            hidden: on(mark.hidden) && !visible,
        }
    }

    /// How far a number that ends or is centred at its position reaches in front of it.
    fn label_before(&mut self, label: &Label, props: &RunProps) -> f32 {
        let part = match label.align {
            props::Align::End | props::Align::Right => 1.0,
            props::Align::Center => 0.5,
            _ => return 0.0,
        };
        let (font, size) = font_of(self.document, self.fonts, props, FontSlot::Latin);
        self.fonts.text_width(font, size, &label.text) * part
    }
}

/// Whether the paragraph is nothing but an equation on a line of its own.
fn is_equation(p: &Paragraph) -> bool {
    let mut visible = p.content.iter().filter(|i| !matches!(i.content, Content::Bookmark(_)));
    let first = visible.next();
    visible.next().is_none() && matches!(first, Some(Inline { content: Content::Math(m), .. }) if m.display)
}

fn tab_stop(tab: &props::TabStop) -> Option<uniview_text::TabStop> {
    let kind = match tab.kind {
        props::TabKind::Start => uniview_text::TabKind::Start,
        props::TabKind::Center => uniview_text::TabKind::Center,
        props::TabKind::End => uniview_text::TabKind::End,
        props::TabKind::Decimal => uniview_text::TabKind::Decimal,
        props::TabKind::Bar | props::TabKind::Clear => return None,
    };
    Some(uniview_text::TabStop { position: tab.position, kind, leader: tab.leader })
}

fn text_align(align: props::Align) -> Align {
    match align {
        props::Align::Start => Align::Start,
        props::Align::End => Align::End,
        props::Align::Left => Align::Left,
        props::Align::Right => Align::Right,
        props::Align::Center => Align::Center,
        props::Align::Justify => Align::Justify,
        props::Align::Distribute => Align::Distribute,
    }
}

/// What comes out besides the text.
#[derive(Default)]
struct Made {
    looks: Vec<Look>,
    objects: Vec<(Object, u32)>,
    marks: Vec<(usize, Mark)>,
    page_breaks: Vec<usize>,
    says_page: bool,
    says_total: bool,
}

/// Breaks in the text, by the number that the layout gives back.
pub const BREAK_LINE: u8 = 0;
pub const BREAK_CLEAR: u8 = 1;
pub const BREAK_PAGE: u8 = 2;
pub const BREAK_COLUMN: u8 = 3;

struct Runs<'a> {
    document: &'a Document,
    section: &'a Section,
    notes: &'a mut NoteNumbers,
    context: &'a Context,
    base: &'a RunProps,
    /// Added to every character by the page's grid.
    spacing: f32,
    builder: ParagraphBuilder<'a>,
    made: &'a mut Made,
    /// The run before, as given and as worked out.
    last: Option<(Rc<RunProps>, Rc<RunProps>)>,
}

/// The font and size for characters of this kind.
fn font_of(document: &Document, fonts: &mut Fonts, props: &RunProps, slot: FontSlot) -> (FontId, f32) {
    let (bold, italic, size) = match slot {
        FontSlot::Complex => (props.bold_complex, props.italic_complex, props.size_complex.or(props.size)),
        _ => (props.bold, props.italic, props.size),
    };
    let family = |name: &Option<FontName>| {
        let name = match name.as_ref()? {
            FontName::Name(name) => name,
            FontName::Theme(font) => document.fonts.get(font)?,
        };
        Some(name.clone()).filter(|name| !name.trim().is_empty())
    };
    let name = match slot {
        FontSlot::Latin => &props.font_latin,
        FontSlot::EastAsian => &props.font_east_asian,
        FontSlot::Complex => &props.font_complex,
    };
    let name = family(name).or_else(|| family(&props.font_latin));
    let id = fonts.font(name.as_deref().unwrap_or("Times New Roman"), bold == Some(true), italic == Some(true));
    (id, size.unwrap_or(10.0).clamp(0.5, 1638.0))
}

impl Runs<'_> {
    fn props(&mut self, own: &Rc<RunProps>) -> Rc<RunProps> {
        if let Some((_, all)) = self.last.as_ref().filter(|(given, _)| Rc::ptr_eq(given, own)) {
            return all.clone();
        }
        let all = Rc::new(cascade::run(self.document, self.base, own));
        self.last = Some((own.clone(), all.clone()));
        all
    }

    fn look(&mut self, props: &RunProps, link: u32) -> u32 {
        let on = |switch: Option<bool>| switch == Some(true);
        let look = Look {
            color: props.color.unwrap_or(self.context.ink),
            underline: props.underline.flatten(),
            strike: match (on(props.double_strike), on(props.strike)) {
                (true, _) => Some(LineStyle::Double),
                (_, true) => Some(LineStyle::Single),
                _ => None,
            },
            back: props.highlight.flatten().or(props.shade.flatten()),
            border: props.border.flatten(),
            link,
            emphasis: props.emphasis,
            hollow: on(props.outline),
            shadow: on(props.shadow),
        };
        let looks = &mut self.made.looks;
        match looks.iter().rposition(|known| *known == look) {
            Some(at) => at as u32,
            None => {
                looks.push(look);
                looks.len() as u32 - 1
            }
        }
    }

    fn style(&mut self, props: &RunProps, slot: FontSlot, link: u32) -> StyleId {
        let (font, size) = font_of(self.document, self.builder.fonts(), props, slot);
        self.style_with(props, font, size, link)
    }

    fn style_with(&mut self, props: &RunProps, font: FontId, size: f32, link: u32) -> StyleId {
        let raise = props.raise.unwrap_or(0.0);
        let (size, raise) = match props.vertical.unwrap_or_default() {
            VerticalAlign::Baseline => (size, raise),
            VerticalAlign::Superscript => (size * 0.65, raise + size * 0.35),
            VerticalAlign::Subscript => (size * 0.65, raise - size * 0.14),
        };
        let tag = self.look(props, link);
        self.builder.style(TextStyle {
            font,
            size,
            raise,
            spacing: props.spacing.unwrap_or(0.0) + self.spacing,
            h_scale: props.scale.unwrap_or(1.0).clamp(0.01, 6.0),
            caps: match (props.caps, props.small_caps) {
                (Some(true), _) => Caps::All,
                (_, Some(true)) => Caps::Small,
                _ => Caps::None,
            },
            tag,
        })
    }

    fn mark(&mut self, mark: Mark) {
        self.made.marks.push((self.builder.position(), mark));
    }

    fn object(&mut self, object: Object, link: u32, bounds: ObjectBox, style: StyleId) {
        let id = self.made.objects.len() as u32;
        self.made.objects.push((object, link));
        self.builder.object(ObjectBox { id, ..bounds }, style);
    }

    /// Adds a piece of content. Returns whether it shows.
    fn inline(&mut self, inline: &Inline) -> bool {
        let link = inline.link;
        match &inline.content {
            Content::Bookmark(name) => {
                self.mark(Mark::Bookmark(name.clone()));
                return false;
            }
            Content::RenderedPageBreak => {
                self.mark(Mark::SavedPage);
                return false;
            }
            _ => {}
        }
        let props = self.props(&inline.props);
        if props.hidden == Some(true) {
            return false;
        }
        match &inline.content {
            Content::Text(text) => self.text(text, &props, link),
            Content::Tab => {
                let style = self.style(&props, FontSlot::Latin, link);
                self.builder.tab(style);
            }
            Content::PlacedTab(kind, leader) => {
                let style = self.style(&props, FontSlot::Latin, link);
                self.builder.placed_tab(*kind, *leader, style);
            }
            Content::Break(kind) => {
                let style = self.style(&props, FontSlot::Latin, link);
                if *kind == Break::Page {
                    self.made.page_breaks.push(self.builder.position());
                }
                let number = match kind {
                    Break::Line => BREAK_LINE,
                    Break::LineClear => BREAK_CLEAR,
                    Break::Page => BREAK_PAGE,
                    Break::Column => BREAK_COLUMN,
                };
                self.builder.break_(number, style);
            }
            Content::Symbol(font, code) => self.symbol(font, *code, &props, link),
            Content::Field(field) => self.field(field, &props, link),
            Content::Note { kind, id, custom } => {
                self.mark(Mark::Note { kind: *kind, id: *id });
                if !custom {
                    let number = self.notes.text(*kind, *id, self.section);
                    self.text(&number, &props, link);
                }
            }
            Content::NoteNumber => {
                if let Some(number) = self.context.note.clone() {
                    self.text(&number, &props, link);
                }
            }
            Content::Drawing(drawing) => self.drawing(drawing, &props, link),
            Content::Anchor(anchor) => self.mark(Mark::Anchor(anchor.clone())),
            Content::Math(equation) => {
                let (_, size) = font_of(self.document, self.builder.fonts(), &props, FontSlot::Latin);
                let laid = math::lay_out(equation, size, self.builder.fonts());
                let style = self.style(&props, FontSlot::Latin, link);
                let bounds = ObjectBox { id: 0, width: laid.width, ascent: laid.ascent, descent: laid.descent };
                self.object(Object::Math(laid, props.color.flatten()), link, bounds, style);
            }
            Content::Ruby { base, reading, reading_size } => self.ruby(base, reading, *reading_size, &props, link),
            Content::Bookmark(_) | Content::RenderedPageBreak => {}
        }
        true
    }

    fn field(&mut self, field: &Field, props: &RunProps, link: u32) {
        let numbers = &self.context.numbers;
        let (value, format) = match field {
            Field::Page(format) => {
                self.made.says_page = true;
                (numbers.page, format.unwrap_or(numbers.page_format))
            }
            Field::Pages(format) => {
                self.made.says_total = true;
                (numbers.pages, format.unwrap_or_default())
            }
            Field::SectionPages(format) => {
                self.made.says_total = true;
                (numbers.section_pages, format.unwrap_or_default())
            }
        };
        self.text(&format_number(value, format), props, link);
    }

    /// Text, cut where its characters need another font.
    fn text(&mut self, text: &str, props: &RunProps, link: u32) {
        let complex = props.complex == Some(true) || props.rtl == Some(true);
        let hint = props.hint_east_asian == Some(true);
        let mut rest = text;
        while let Some(first) = rest.chars().next() {
            let slot = slot_of(first, complex, hint);
            let ends = |c: char| !matches!(c, ' ' | '\u{a0}') && slot_of(c, complex, hint) != slot;
            let (part, tail) = rest.split_at(rest.find(ends).unwrap_or(rest.len()));
            let (font, size) = match slot {
                // Letters such as é may have a font of their own.
                Slot::High if props.font_high.is_some() && props.font_high != props.font_latin => {
                    let high = RunProps { font_latin: props.font_high.clone(), ..props.clone() };
                    font_of(self.document, self.builder.fonts(), &high, FontSlot::Latin)
                }
                Slot::High => font_of(self.document, self.builder.fonts(), props, FontSlot::Latin),
                Slot::Font(slot) => font_of(self.document, self.builder.fonts(), props, slot),
            };
            let family = self.builder.fonts().get(font).family.clone();
            if is_symbol_font(&family) {
                part.chars().for_each(|c| self.symbol(&family, c, props, link));
            } else {
                let style = self.style_with(props, font, size, link);
                self.builder.text(part, style);
            }
            rest = tail;
        }
    }

    /// A character of a font such as Wingdings, shown with the same sign of Unicode.
    fn symbol(&mut self, family: &str, code: char, props: &RunProps, link: u32) {
        let (_, size) = font_of(self.document, self.builder.fonts(), props, FontSlot::Latin);
        let plain = match u32::from(code) {
            number @ 0xf000..=0xf0ff => char::from_u32(number - 0xf000).unwrap_or(' '),
            _ => code,
        };
        let (family, c) = match symbol_to_unicode(family, code) {
            Some(c) => ("Segoe UI Symbol", c),
            None => (family, plain),
        };
        let font = self.builder.fonts().font(family, props.bold == Some(true), props.italic == Some(true));
        let style = self.style_with(props, font, size, link);
        self.builder.text(c.encode_utf8(&mut [0; 4]), style);
    }

    fn label(&mut self, label: &Label, props: &RunProps) {
        if props.hidden != Some(true) {
            if let Some(picture) = &label.picture {
                let style = self.style(props, FontSlot::Latin, 0);
                let (_, size) = font_of(self.document, self.builder.fonts(), props, FontSlot::Latin);
                let side = size * 0.8;
                let bounds = ObjectBox { id: 0, width: side, ascent: side, descent: 0.0 };
                self.object(Object::Bullet(picture.clone(), side), 0, bounds, style);
            } else {
                self.text(&label.text, props, 0);
            }
        }
        let style = self.style(props, FontSlot::Latin, 0);
        match label.suffix {
            Suffix::Tab => self.builder.tab(style),
            Suffix::Space => self.builder.text(" ", style),
            Suffix::Nothing => {}
        }
    }

    fn drawing(&mut self, drawing: &Rc<Drawing>, props: &RunProps, link: u32) {
        let style = self.style(props, FontSlot::Latin, link);
        let extent = drawing.extent;
        let raise = props.raise.unwrap_or(0.0);
        let width = match drawing.graphic {
            // A line across the page; what stands beside it would break it.
            Graphic::Rule { .. } if drawing.width <= 0.0 => {
                self.section.columns.first().map_or(400.0, |column| column.width) - 0.1
            }
            _ => drawing.width + extent.left + extent.right,
        };
        let bounds = ObjectBox {
            id: 0,
            width,
            ascent: (drawing.height + extent.top + extent.bottom + raise).max(0.0),
            descent: (-raise).max(0.0),
        };
        let link = if drawing.link > 0 { drawing.link } else { link };
        self.object(Object::Drawing(drawing.clone()), link, bounds, style);
    }

    fn ruby(&mut self, base: &Rc<str>, reading: &Rc<str>, reading_size: f32, props: &RunProps, link: u32) {
        let (font, size) = font_of(self.document, self.builder.fonts(), props, FontSlot::EastAsian);
        let style = self.style_with(props, font, size, link);
        let fonts = self.builder.fonts();
        let bounds = ObjectBox {
            id: 0,
            width: fonts.text_width(font, size, base).max(fonts.text_width(font, reading_size, reading)),
            ascent: size * 0.88 + reading_size * 1.1,
            descent: fonts.get(font).line.descent * size,
        };
        let (base, reading) = (base.clone(), reading.clone());
        let ruby = Ruby { base, reading, font, size, reading_size, color: props.color.flatten() };
        self.object(Object::Ruby(ruby), link, bounds, style);
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Slot {
    Font(FontSlot),
    /// Letters beyond ASCII that are neither East Asian nor complex.
    High,
}

/// Which of the run's fonts shows the character.
fn slot_of(c: char, complex: bool, hint: bool) -> Slot {
    if complex {
        return Slot::Font(FontSlot::Complex);
    }
    if c.is_ascii() {
        return Slot::Font(FontSlot::Latin);
    }
    if is_cjk(c) {
        return Slot::Font(FontSlot::EastAsian);
    }
    if matches!(script_of(c), Script::RightToLeft | Script::Complex) {
        return Slot::Font(FontSlot::Complex);
    }
    // Signs that both kinds of fonts have, as wide as an ideograph in East Asian ones.
    let shared = matches!(c, '\u{2010}'..='\u{2027}' | '\u{2030}'..='\u{2046}' | '\u{2100}'..='\u{2bff}'
        | '\u{a7}' | '\u{a8}' | '\u{b0}' | '\u{b1}' | '\u{b4}' | '\u{b6}' | '\u{d7}' | '\u{f7}');
    if hint && shared {
        return Slot::Font(FontSlot::EastAsian);
    }
    Slot::High
}
