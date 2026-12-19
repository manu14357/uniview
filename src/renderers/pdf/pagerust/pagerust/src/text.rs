//! The text of a page, with positions, for selecting, copying and searching.

use kurbo::{Affine, BezPath, Point, Rect, Vec2};
use pagerust_interpret::font::{Glyph, GlyphRun};
use pagerust_interpret::pagerust_cmap::{BfString, WritingMode};
use pagerust_interpret::pagerust_syntax::object::{Dict, String as PdfString};
use pagerust_interpret::pagerust_syntax::page::Page;
use pagerust_interpret::pagerust_syntax::text_string;
use pagerust_interpret::{
    BlendMode, ClipPath, Context, Device, DrawMode, DrawProps, Image, ImageDrawProps,
    InterpreterSettings, SoftMask, interpret_page,
};

use crate::RenderCache;

/// A piece of text on one line, in one size.
#[derive(Clone, Debug, PartialEq)]
pub struct TextRun {
    /// The text in reading order. A `\n` at the end marks the end of a line.
    pub text: String,
    /// The top left corner, before the run is turned around this corner.
    pub origin: Point,
    /// The length along the line.
    pub width: f64,
    /// The font size.
    pub height: f64,
    /// The direction of the line in degrees, clockwise.
    pub angle: f64,
    /// Whether the text runs from right to left.
    pub rtl: bool,
}

/// Read the text of a page. `scale` is in pixels per point, as for drawing.
///
/// The order is that of the content of the page, which is the reading order in
/// nearly every document.
pub fn page_text<'a>(
    page: &'a Page<'a>,
    cache: &RenderCache<'a>,
    settings: &InterpreterSettings,
    scale: f64,
) -> Vec<TextRun> {
    let (width, height) = page.render_dimensions();
    let area = Rect::new(0.0, 0.0, f64::from(width) * scale, f64::from(height) * scale);
    let transform = Affine::scale(scale) * crate::page_transform(page);
    let mut context = Context::new(
        transform,
        area,
        &cache.interpreter_cache,
        page.xref(),
        settings.clone(),
    );
    let mut collector = Collector::new(area);
    interpret_page(page, &mut context, &mut collector);
    collector.finish()
}

/// A page with more characters than this is not text for reading.
const MAX_CHARS: usize = 500_000;
/// Where the top of a line is above its baseline, in font sizes.
const ASCENT: f64 = 0.85;
/// A gap from this size on is a space, in font sizes.
const SPACE_GAP: f64 = 0.17;
/// A gap from this size on starts another run on the same line.
const RUN_GAP: f64 = 0.8;
/// A replacement text longer than this stands for more than one line.
const MAX_ACTUAL_TEXT: usize = 64;

/// A character on the page.
struct Char<'s> {
    text: &'s str,
    /// Where it starts and ends on the baseline.
    start: Point,
    end: Point,
    size: f64,
    direction: Vec2,
    vertical: bool,
}

/// A run that is still growing.
struct Line {
    text: String,
    start: Point,
    end: Point,
    size: f64,
    direction: Vec2,
    vertical: bool,
    /// Every character was placed left of the one before, as in Arabic stored in reading order.
    backwards: bool,
    chars: usize,
}

struct Collector {
    area: Rect,
    runs: Vec<TextRun>,
    line: Option<Line>,
    chars: usize,
    /// Replacement texts of the open marked content, `Some("")` once used.
    actual: Vec<Option<String>>,
    /// The glyphs shown last, to skip text that is drawn again for a bolder look or a shadow.
    recent: Vec<(Point, String)>,
}

impl Collector {
    fn new(area: Rect) -> Self {
        Self {
            area,
            runs: vec![],
            line: None,
            chars: 0,
            actual: vec![],
            recent: vec![],
        }
    }

    fn finish(mut self) -> Vec<TextRun> {
        self.end_run(true);
        self.runs
    }

    fn add(&mut self, char: Char<'_>) {
        if self.chars >= MAX_CHARS {
            return;
        }
        self.chars += char.text.len();
        if let Some(line) = &mut self.line {
            match line.place(&char) {
                Place::Next { space } => {
                    if space && !line.text.ends_with(' ') && !char.text.starts_with(' ') {
                        line.text.push(' ');
                    }
                    line.text.push_str(char.text);
                    line.end = char.end;
                    line.chars += 1;
                    return;
                }
                Place::Before { space } => {
                    if space && !line.text.ends_with(' ') && !char.text.starts_with(' ') {
                        line.text.push(' ');
                    }
                    line.text.push_str(char.text);
                    line.start = char.start;
                    line.backwards = true;
                    line.chars += 1;
                    return;
                }
                Place::SameLine => self.end_run(false),
                Place::NewLine => self.end_run(true),
            }
        }
        self.line = Some(Line {
            text: char.text.to_string(),
            start: char.start,
            end: char.end,
            size: char.size,
            direction: char.direction,
            vertical: char.vertical,
            backwards: false,
            chars: 1,
        });
    }

    fn end_run(&mut self, ends_line: bool) {
        let Some(line) = self.line.take() else {
            return;
        };
        let mut text = line.text;
        if text.trim().is_empty() {
            // A space between two runs still parts two words.
            if let Some(last) = self.runs.last_mut()
                && !last.text.ends_with(['\n', ' '])
            {
                last.text.push(if ends_line { '\n' } else { ' ' });
            }
            return;
        }
        let rtl = text.chars().any(is_rtl) && mostly_rtl(&text);
        if rtl && !line.backwards {
            text = visual_to_logical(&text);
        }
        text.push(if ends_line { '\n' } else { ' ' });
        let up = if line.vertical {
            // The box of a vertical line is centred on it.
            turn_left(line.direction) * line.size * 0.5
        } else {
            turn_left(line.direction) * line.size * ASCENT
        };
        self.runs.push(TextRun {
            text,
            origin: line.start + up,
            width: (line.end - line.start).hypot(),
            height: line.size,
            angle: line.direction.atan2().to_degrees(),
            rtl,
        });
    }

    /// Whether the same character was just shown at nearly the same place.
    fn is_repeated(&mut self, text: &str, at: Point, size: f64) -> bool {
        const RECENT: usize = 256;
        let near = size * 0.08;
        if self
            .recent
            .iter()
            .any(|(point, shown)| shown == text && (*point - at).hypot() < near)
        {
            return true;
        }
        if self.recent.len() >= RECENT {
            self.recent.drain(..RECENT / 2);
        }
        self.recent.push((at, text.to_string()));
        false
    }
}

enum Place {
    /// After the last character, or before it.
    Next { space: bool },
    Before { space: bool },
    SameLine,
    NewLine,
}

impl Line {
    fn place(&self, char: &Char<'_>) -> Place {
        let size = self.size.max(char.size);
        let same_direction = self.direction.dot(char.direction) > 0.999 && self.vertical == char.vertical;
        if !same_direction {
            return Place::NewLine;
        }
        let off = (char.start - self.end).cross(self.direction).abs();
        let same_size = (self.size - char.size).abs() < size * 0.15;
        // Raised and lowered characters stay on their line.
        if off > size * 0.6 {
            return Place::NewLine;
        }
        let forward = (char.start - self.end).dot(self.direction);
        let backward = (self.start - char.end).dot(self.direction);
        let joins = same_size && off < size * 0.1;
        let fits = |gap: f64| gap > -size * 0.3 && gap < size * RUN_GAP;
        if joins && !self.backwards && fits(forward) {
            return Place::Next { space: forward > size * SPACE_GAP };
        }
        let may_run_backwards = self.backwards || self.chars == 1;
        if joins && may_run_backwards && fits(backward) && is_rtl_text(char.text, &self.text) {
            return Place::Before { space: backward > size * SPACE_GAP };
        }
        if forward >= -size * 0.3 { Place::SameLine } else { Place::NewLine }
    }
}

fn is_rtl_text(text: &str, before: &str) -> bool {
    text.chars().chain(before.chars()).any(is_rtl)
}

/// Letters of Hebrew, Arabic and their neighbours, and their presentation forms.
fn is_rtl(c: char) -> bool {
    matches!(u32::from(c), 0x590..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFC | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
        && !is_rtl_digit(c)
}

fn is_rtl_digit(c: char) -> bool {
    matches!(u32::from(c), 0x660..=0x669 | 0x6F0..=0x6F9)
}

fn mostly_rtl(text: &str) -> bool {
    let rtl = text.chars().filter(|c| is_rtl(*c)).count();
    let other = text.chars().filter(|c| c.is_alphabetic() && !is_rtl(*c)).count();
    rtl >= other
}

/// Characters placed from left to right, put in reading order: everything is
/// turned around, except numbers and words of other scripts.
fn visual_to_logical(text: &str) -> String {
    let is_ltr = |c: char| c.is_numeric() || (c.is_alphabetic() && !is_rtl(c));
    let chars: Vec<char> = text.chars().rev().map(mirrored).collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if !is_ltr(chars[i]) {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let mut end = i;
        for (at, c) in chars.iter().enumerate().skip(i) {
            if is_ltr(*c) {
                end = at;
            } else if !matches!(c, '.' | ',' | ':' | '/' | '-' | ' ' | '\'') || (*c == ' ' && at - end > 1) {
                break;
            }
        }
        out.extend(chars[i..=end].iter().rev());
        i = end + 1;
    }
    out
}

/// The opening bracket of a text from right to left is drawn as a closing one.
fn mirrored(c: char) -> char {
    match c {
        '(' => ')',
        ')' => '(',
        '[' => ']',
        ']' => '[',
        '{' => '}',
        '}' => '{',
        '<' => '>',
        '>' => '<',
        '«' => '»',
        '»' => '«',
        _ => c,
    }
}

/// A quarter turn towards the top of the line (y points down).
fn turn_left(v: Vec2) -> Vec2 {
    Vec2::new(v.y, -v.x)
}

impl<'a> Device<'a> for Collector {
    fn draw_glyph_run(&mut self, run: &GlyphRun<'_, 'a>, props: DrawProps<'a>, _: &DrawMode) {
        let vertical = run.writing_mode() == WritingMode::Vertical;
        for glyph in run.glyphs() {
            let transform = props.transform * glyph.transform();
            let [a, b, c, d, ..] = transform.as_coeffs();
            let advance = glyph.advance();
            let along = Vec2::new(a * advance.x + c * advance.y, b * advance.x + d * advance.y);
            let mut size = Vec2::new(c, d).hypot() * 1000.0;
            let is_type3 = matches!(&**glyph, Glyph::Type3(_));
            // The size of a drawn font says nothing when its matrix scales the glyphs.
            if is_type3 && size < along.hypot() {
                size = along.hypot();
            }
            let direction = if vertical { Vec2::new(-c, -d) } else { Vec2::new(a, b) };
            let length = direction.hypot();
            if !(size.is_finite() && size > 0.01 && length.is_finite() && length > 0.0) {
                continue;
            }
            let direction = direction / length;

            let unicode = match self.actual.iter_mut().rev().find_map(Option::as_mut) {
                Some(actual) => Some(BfString::String(std::mem::take(actual))),
                None => glyph.as_unicode(),
            };
            let mut buffer = [0; 4];
            let text = match &unicode {
                Some(BfString::Char(c)) => c.encode_utf8(&mut buffer),
                Some(BfString::String(s)) => s.as_str(),
                None => continue,
            };
            // The character behind a soft or unknown code is of no use to a reader.
            let text: String = text.chars().filter(|c| !c.is_control()).collect();
            if text.is_empty() {
                continue;
            }
            let start = transform * glyph.pen();
            let end = start + along;
            let middle = start.midpoint(end);
            if !self.area.inflate(size, size).contains(middle) {
                continue;
            }
            if text != " " && self.is_repeated(&text, start, size) {
                continue;
            }
            self.add(Char {
                text: &text,
                start,
                end,
                size,
                direction,
                vertical,
            });
        }
    }

    fn begin_marked_content(&mut self, _: &[u8], properties: Option<&Dict<'_>>) {
        let actual = properties
            .and_then(|p| p.get::<PdfString<'_>>(b"ActualText"))
            .map(|text| text_string(text.as_bytes()))
            .filter(|text| text.len() <= MAX_ACTUAL_TEXT);
        self.actual.push(actual);
    }

    fn end_marked_content(&mut self) {
        self.actual.pop();
    }

    fn draw_path(&mut self, _: &BezPath, _: DrawProps<'a>, _: &DrawMode) {}
    fn draw_rect(&mut self, _: &Rect, _: DrawProps<'a>, _: &DrawMode) {}
    fn push_clip_path(&mut self, _: &ClipPath) {}
    fn push_clip_rect(&mut self, _: &Rect) {}
    fn push_transparency_group(&mut self, _: f32, _: Option<SoftMask<'a>>, _: BlendMode, _: bool, _: bool) {}
    fn draw_image(&mut self, _: Image<'a, '_>, _: ImageDrawProps<'a>) {}
    fn pop_clip(&mut self) {}
    fn pop_transparency_group(&mut self) {}
}
