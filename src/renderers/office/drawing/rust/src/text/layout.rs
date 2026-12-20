//! Breaks text into lines.

use std::rc::Rc;

use uniview_text::{
    script_of, Align, Caps, Fonts, Line, LineSpacing, ObjectBox, ParaProps,
    Paragraph as Letters, ParagraphBuilder, Script, StyleId, TabStop, TextStyle,
};

use super::*;

/// Letters that are raised or lowered are this much smaller.
const SMALL: f32 = 2.0 / 3.0;
/// More lines than this are not laid out: nobody can see them.
const MOST_LINES: usize = 50_000;

/// Text in lines, ready to be painted in a box of the width it was made for.
pub struct Laid {
    pub(super) lines: Vec<LaidLine>,
    pub(super) paragraphs: Vec<LaidParagraph>,
    /// Of all lines together.
    pub width: f32,
    pub height: f32,
    /// How far all lines are from the left edge of the box.
    pub(super) shift: f32,
    pub(super) anchor: Anchor,
    pub(super) warp: Option<Warp>,
}

pub(super) struct LaidParagraph {
    pub letters: Letters,
    /// What the tags of the runs stand for.
    pub styles: Vec<Rc<CharStyle>>,
    pub align: TextAlign,
    pub picture: Option<Rc<PictureFill>>,
}

pub(super) struct LaidLine {
    pub paragraph: usize,
    pub line: Line,
    pub x: f32,
    pub y: f32,
    /// Width of the column.
    pub area: f32,
}

impl Laid {
    /// Lay out `body` in an area of this size, margins not included. With more
    /// than one column, `height` decides where they end.
    pub fn new(body: &TextBody, fonts: &mut Fonts, width: f32, height: f32) -> Self {
        // Wider would lose the exact places of letters.
        let width = width.clamp(1.0, 1e5);
        let prepare = |paragraph| prepare(paragraph, body, fonts);
        let paragraphs: Vec<LaidParagraph> = body.paragraphs.iter().map(prepare).collect();
        let wrap = body.wrap && body.warp.is_none() && body.direction != Direction::Stacked;
        let columns = f32::from(body.columns);
        let mut wider = 0.0;
        let area = if wrap {
            let area = ((width - body.column_gap * (columns - 1.0)) / columns).max(1.0);
            // PowerPoint moves some letters closer together (kerning), which is
            // not measured here: a word that just does not fit fits there.
            let word = paragraphs.iter().map(|p| p.letters.widths().1).fold(0.0, f32::max) + 0.1;
            wider = if word > area && word < area * 1.04 { word - area } else { 0.0 };
            area + wider
        } else {
            paragraphs.iter().map(|p| p.letters.widths().0).fold(0.0, f32::max) + 0.5
        };
        let mut laid = Self {
            lines: Vec::new(),
            width: 0.0,
            height: 0.0,
            shift: 0.0,
            anchor: body.anchor,
            warp: body.warp.clone(),
            paragraphs,
        };
        laid.break_lines(body, area, if wrap { height } else { f32::INFINITY });
        laid.shift = if !wrap || body.centered {
            let align = body.paragraphs.first().map_or(TextAlign::Left, |p| p.style.align);
            let block = if wrap { laid.width } else { area };
            match align {
                _ if body.centered => (width - block) / 2.0,
                TextAlign::Center => (width - block) / 2.0,
                TextAlign::Right => width - block,
                _ => 0.0,
            }
        } else {
            match body.paragraphs.first().map(|p| p.style.align) {
                Some(TextAlign::Center) => -wider / 2.0,
                Some(TextAlign::Right) => -wider,
                _ => 0.0,
            }
        };
        if body.centered && wrap {
            // The widest line touches both sides of the block.
            let left = laid.lines.iter().map(|l| l.left(&laid.paragraphs)).fold(f32::INFINITY, f32::min);
            laid.shift -= if left.is_finite() { left } else { 0.0 };
        }
        laid
    }

    fn break_lines(&mut self, body: &TextBody, area: f32, height: f32) {
        let (mut column, mut y, mut tallest) = (0, 0.0f32, 0.0f32);
        let mut after = 0.0;
        for (number, (laid, paragraph)) in self.paragraphs.iter().zip(&body.paragraphs).enumerate() {
            let mut at = 0;
            let mut last = 0.0;
            while let Some(line) = laid.letters.line(at, area) {
                if self.lines.len() >= MOST_LINES {
                    break;
                }
                last = line.ascent + line.descent;
                if at == 0 && y > 0.0 {
                    y += after + room(paragraph.style.before, last);
                }
                if y > 0.0 && y + line.height > height + 0.5 && column + 1 < body.columns {
                    column += 1;
                    y = 0.0;
                }
                at = line.end;
                let x = f32::from(column) * (area + body.column_gap);
                let bottom = y + line.height;
                self.width = self.width.max(x + line.width.min(area));
                self.lines.push(LaidLine { paragraph: number, line, x, y, area });
                y = bottom;
                tallest = tallest.max(y);
            }
            after = room(paragraph.style.after, last);
        }
        self.height = tallest;
    }
}

impl LaidLine {
    /// Where the letters of the line begin.
    fn left(&self, paragraphs: &[LaidParagraph]) -> f32 {
        let props = paragraphs[self.paragraph].letters.props();
        let free = (self.area - self.line.width).max(0.0);
        self.x
            + match props.align {
                Align::Center => free / 2.0,
                Align::Right => free,
                _ => 0.0,
            }
    }
}

fn room(spacing: Spacing, line: f32) -> f32 {
    match spacing {
        Spacing::Lines(times) => times * line,
        Spacing::Exactly(height) => height,
    }
}

fn prepare(paragraph: &Paragraph, body: &TextBody, fonts: &mut Fonts) -> LaidParagraph {
    let style = &*paragraph.style;
    // Behind a bullet the text begins at the margin, whatever stops come before it.
    let hangs = paragraph.bullet.is_some() && style.indent < 0.0;
    let tabs = style.tabs.iter().filter(|tab| !hangs || tab.position > style.left);
    let tabs = tabs.map(|tab| TabStop { position: tab.position, kind: tab.kind, ..TabStop::default() });
    let props = ParaProps {
        align: match style.align {
            TextAlign::Left => Align::Left,
            TextAlign::Center => Align::Center,
            TextAlign::Right => Align::Right,
            TextAlign::Justify => Align::Justify,
            TextAlign::Distribute => Align::Distribute,
        },
        rtl: style.rtl,
        indent_start: style.left,
        indent_end: style.right,
        first_line: style.indent.max(-style.left),
        tabs: tabs.collect(),
        default_tab: style.default_tab,
        spacing: match style.line {
            Spacing::Lines(times) => LineSpacing::Multiple((times - body.spacing_cut).max(0.1)),
            Spacing::Exactly(height) => LineSpacing::Exactly(height.max(1.0)),
        },
        hanging_punctuation: style.hanging_punctuation,
        vertical: body.direction == Direction::EastAsian,
        ..ParaProps::default()
    };
    let mut writer = Writer {
        builder: ParagraphBuilder::new(fonts, props),
        styles: Vec::new(),
        scale: body.font_scale,
        stacked: body.direction == Direction::Stacked,
    };
    let picture = paragraph.bullet.as_ref().and_then(|bullet| writer.bullet(bullet, paragraph));
    for piece in &paragraph.pieces {
        match piece {
            Inline::Text(text, style) => writer.text(text, style),
            Inline::Break(style) => {
                let style = writer.style(style, &style.latin);
                writer.builder.break_(0, style);
            }
        }
    }
    let end = writer.style(&paragraph.end, &paragraph.end.latin);
    LaidParagraph {
        letters: writer.builder.finish(end),
        styles: writer.styles,
        align: style.align,
        picture,
    }
}

/// A font that most computers have and that knows most signs.
const SIGNS: &str = "Segoe UI Symbol";

struct Writer<'f> {
    builder: ParagraphBuilder<'f>,
    styles: Vec<Rc<CharStyle>>,
    scale: f32,
    stacked: bool,
}

impl Writer<'_> {
    fn style(&mut self, style: &Rc<CharStyle>, family: &str) -> StyleId {
        let known = self.styles.iter().rposition(|other| Rc::ptr_eq(other, style));
        let tag = known.unwrap_or_else(|| {
            self.styles.push(style.clone());
            self.styles.len() - 1
        });
        let font = self.builder.fonts().font(family, style.bold, style.italic);
        let size = style.size * POINT * self.scale;
        self.builder.style(TextStyle {
            font,
            size: if style.raise == 0.0 { size } else { size * SMALL },
            raise: style.raise * size,
            spacing: style.spacing * self.scale,
            caps: style.caps,
            tag: tag as u32,
            ..TextStyle::default()
        })
    }

    fn text(&mut self, text: &str, style: &Rc<CharStyle>) {
        for (i, line) in text.split(['\n', '\u{b}', '\u{2028}']).enumerate() {
            if i > 0 {
                let id = self.style(style, &style.latin);
                self.builder.break_(0, id);
            }
            for (i, part) in line.split('\t').enumerate() {
                if i > 0 {
                    let id = self.style(style, &style.latin);
                    self.builder.tab(id);
                }
                if self.stacked {
                    self.stack(part, style);
                } else {
                    self.by_font(part, style);
                }
            }
        }
    }

    /// Every letter on a line of its own.
    fn stack(&mut self, text: &str, style: &Rc<CharStyle>) {
        let mut buffer = [0; 4];
        for c in text.chars().take(2000) {
            let id = self.style(style, &style.latin);
            if self.builder.position() > 0 {
                self.builder.break_(0, id);
            }
            self.by_font(c.encode_utf8(&mut buffer), style);
        }
    }

    /// Give each part of `text` the font that the style has for its script.
    fn by_font(&mut self, text: &str, style: &Rc<CharStyle>) {
        if text.is_ascii() && !is_sign_font(&style.latin) {
            if !text.is_empty() {
                let id = self.style(style, &style.latin);
                self.builder.text(text, id);
            }
            return;
        }
        let mut start = 0;
        let mut family = None;
        for (at, c) in text.char_indices() {
            let found = family_of(c, style, family);
            if family != Some(found) {
                self.part(&text[start..at], style, family.unwrap_or(Family::Latin));
                (start, family) = (at, Some(found));
            }
        }
        self.part(&text[start..], style, family.unwrap_or(Family::Latin));
    }

    fn part(&mut self, text: &str, style: &Rc<CharStyle>, family: Family) {
        if text.is_empty() {
            return;
        }
        let name = match family {
            Family::EastAsian if !style.east_asian.is_empty() => &style.east_asian,
            Family::Complex if !style.complex.is_empty() => &style.complex,
            Family::Symbol if !style.symbol.is_empty() => &style.symbol,
            _ => &style.latin,
        };
        if is_sign_font(name) {
            self.symbols(text, style, name);
        } else {
            let id = self.style(style, name);
            self.builder.text(text, id);
        }
    }

    /// Signs of a font that this computer may not have, as Unicode has them.
    fn symbols(&mut self, text: &str, style: &Rc<CharStyle>, name: &str) {
        let letters: String = text.chars().map(|c| sign(name, c)).collect();
        let id = self.style(style, SIGNS);
        self.builder.text(&letters, id);
    }

    /// A sign as bullet. The font it was made for may have had a narrower
    /// one, so it is made smaller where it does not fit in front of the text.
    fn sign_bullet(&mut self, text: &str, style: &Rc<CharStyle>, name: &str, room: f32) {
        let letters: String = text.chars().map(|c| sign(name, c)).collect();
        let fonts = self.builder.fonts();
        let font = fonts.font(SIGNS, style.bold, style.italic);
        let width = fonts.text_width(font, style.size * POINT * self.scale, &letters);
        let mut style = style.clone();
        let room = room * 0.95;
        if room > 0.0 && width > room {
            Rc::make_mut(&mut style).size *= (room / width).max(0.5);
        }
        self.symbols(text, &style, name);
    }

    /// The bullet, and the way from there to the text. Returns it if it is a picture.
    fn bullet(&mut self, bullet: &Bullet, paragraph: &Paragraph) -> Option<Rc<PictureFill>> {
        let first = paragraph.pieces.iter().find_map(|piece| match piece {
            Inline::Text(_, style) => Some(style),
            Inline::Break(_) => None,
        });
        let first = first.unwrap_or(&paragraph.end);
        let para = &*paragraph.style;
        let size = match para.bullet_size {
            Spacing::Lines(share) => first.size * share,
            Spacing::Exactly(pixels) => pixels / POINT,
        };
        let style = Rc::new(CharStyle {
            size,
            fill: para.bullet_color.map_or_else(|| first.fill.clone(), Fill::Solid),
            latin: first.latin.clone(),
            east_asian: first.east_asian.clone(),
            complex: first.complex.clone(),
            bold: first.bold,
            italic: first.italic,
            caps: Caps::None,
            ..CharStyle::default()
        });
        let picture = match bullet {
            Bullet::Text(text) => {
                match &para.bullet_font {
                    Some(font) if is_sign_font(font) => {
                        self.sign_bullet(text, &style, font, -para.indent);
                    }
                    Some(font) if !font.is_empty() => {
                        let id = self.style(&style, font);
                        self.builder.text(text, id);
                    }
                    _ => self.by_font(text, &style),
                }
                None
            }
            Bullet::Picture(picture) => {
                let height = size * POINT * self.scale;
                let id = self.style(&style, &style.latin);
                let ascent = height * 0.8;
                let object = ObjectBox { id: 0, width: height, ascent, descent: height - ascent };
                self.builder.object(object, id);
                Some(picture.clone())
            }
        };
        if para.indent < 0.0 && !self.stacked {
            let id = self.style(&style, &style.latin);
            self.builder.tab(id);
        }
        picture
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Latin,
    EastAsian,
    Complex,
    Symbol,
}

fn family_of(c: char, style: &CharStyle, before: Option<Family>) -> Family {
    match c {
        '\u{f000}'..='\u{f0ff}' => Family::Symbol,
        // Quotes, dashes and dots are in both kinds of fonts.
        '\u{2010}'..='\u{2026}' | '\u{b7}' if before == Some(Family::EastAsian) && !style.east_asian.is_empty() => {
            Family::EastAsian
        }
        ' ' | '\u{a0}' | '\u{300}'..='\u{36f}' | '\u{200b}'..='\u{200f}' | '\u{fe00}'..='\u{fe0f}' => {
            before.unwrap_or(Family::Latin)
        }
        _ => match script_of(c) {
            Script::EastAsian => Family::EastAsian,
            Script::RightToLeft | Script::Complex => Family::Complex,
            Script::Simple => Family::Latin,
        },
    }
}
