//! Sizes of text, columns and rows in CSS pixels at 100 %, as Excel counts them.

use uniview_text::{FontId, Fonts};

use crate::numfmt::{FILL, PAD};
use crate::style::Font;

/// Pixels in a point.
pub const POINT: f32 = 96.0 / 72.0;

/// Space between the edges of a cell and its text, both sides together.
pub const PADDING: f32 = 5.0;

/// A font at the size it is drawn in.
#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub font: FontId,
    /// In pixels.
    pub size: f32,
}

impl Face {
    pub fn new(font: &Font, fonts: &mut Fonts) -> Face {
        let small = if font.script == 0 { 1.0 } else { 2.0 / 3.0 };
        Face { font: fonts.font(&font.name, font.bold, font.italic), size: font.size * POINT * small }
    }

    /// Height of a line of text with the space Excel leaves.
    pub fn line(&self, fonts: &Fonts) -> f32 {
        (fonts.get(self.font).line.height() * self.size).round() + 2.0
    }

    pub fn width(&self, fonts: &mut Fonts, text: &str) -> f32 {
        fonts.text_width(self.font, self.size, text)
    }

    /// Width of a text with the marks of number formats in it.
    pub fn marked_width(&self, fonts: &mut Fonts, text: &str) -> f32 {
        let mut plain = String::with_capacity(text.len());
        let mut chars = text.chars();
        while let Some(c) = chars.next() {
            match c {
                PAD => plain.extend(chars.next()),
                FILL => drop(chars.next()),
                _ => plain.push(c),
            }
        }
        self.width(fonts, &plain)
    }
}

/// The unit of column widths, and what follows from the Normal font.
#[derive(Clone, Copy, Debug)]
pub struct Unit {
    /// Widest digit in whole pixels, as Excel has it.
    pub digit: f32,
    /// What the browser's digits are wider than that; numbers are compared
    /// with their cell as if they had Excel's width.
    pub scale: f32,
    /// Height of a row without larger fonts.
    pub row: f32,
}

impl Unit {
    pub fn new(normal: &Font, fonts: &mut Fonts) -> Unit {
        let face = Face::new(normal, fonts);
        let exact = face.width(fonts, "0").max(1.0);
        let digit = exact.round().max(1.0);
        Unit { digit, scale: digit / exact, row: face.line(fonts) }
    }

    /// Pixels of a width in characters, as files give it.
    pub fn column(&self, width: f64) -> f32 {
        let digit = f64::from(self.digit);
        (((256.0 * width + (128.0 / digit).trunc()) / 256.0) * digit).trunc() as f32
    }

    /// Pixels of a column without a width.
    pub fn usual_column(&self, characters: Option<f64>) -> f32 {
        let wide = characters.unwrap_or(8.0) as f32 * self.digit + PADDING;
        (wide / 8.0).ceil() * 8.0
    }
}

/// Pixels of a height in points.
pub fn row_pixels(points: f32) -> f32 {
    (points * POINT).round()
}

/// A part of a text in one font; it starts at a byte of the text.
#[derive(Clone, Copy, Debug)]
pub struct Span {
    pub start: usize,
    pub face: Face,
}

/// A text with line ends where it must be broken, and where they were put in
/// between two characters (a space gives way to a line end).
#[derive(Debug, Default, PartialEq)]
pub struct Wrapped {
    pub text: String,
    /// In bytes of the original text.
    inserted: Vec<usize>,
}

impl Wrapped {
    /// Where a byte of the original text is now.
    pub fn moved(&self, at: usize) -> usize {
        at + self.inserted.partition_point(|&i| i <= at)
    }

    pub fn lines(&self) -> usize {
        self.text.bytes().filter(|&b| b == b'\n').count() + 1
    }
}

fn is_wide(c: char) -> bool {
    matches!(c as u32, 0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xAC00..=0xD7AF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x1F300..=0x1FAFF | 0x20000..=0x3FFFF)
}

/// These do not begin a line in Chinese and Japanese.
fn hangs(c: char) -> bool {
    "、。，．・：；？！）」』】〕〉》ー々ぁぃぅぇぉっゃゅょァィゥェォッャュョ)]}.,:;!?%".contains(c)
}

/// Break `text` into lines of at most `width` pixels.
pub fn wrap(text: &str, spans: &[Span], width: f32, fonts: &mut Fonts) -> Wrapped {
    let mut out = Wrapped { text: String::with_capacity(text.len() + 8), inserted: Vec::new() };
    // The last place to break: its byte in `out`, and the width of the line up to it.
    let mut place: Option<(usize, f32)> = None;
    let (mut line, mut before) = (0.0f32, '\n');
    let mut spans = spans.iter().peekable();
    let Some(mut face) = spans.next().map(|s| s.face) else { return Wrapped { text: text.into(), inserted: Vec::new() } };
    let mut buffer = [0; 4];
    for (at, c) in text.char_indices() {
        while let Some(span) = spans.next_if(|s| s.start <= at) {
            face = span.face;
        }
        if c == '\n' {
            (line, place) = (0.0, None);
            out.text.push(c);
            before = c;
            continue;
        }
        let advance = face.width(fonts, c.encode_utf8(&mut buffer));
        let after_wide = (is_wide(before) || (is_wide(c) && before != '\n')) && !hangs(c);
        if after_wide || (before == '-' && c.is_alphanumeric()) {
            place = Some((out.text.len(), line));
        }
        if c != ' ' && line + advance > width && before != '\n' {
            let (byte, used) = place.unwrap_or((out.text.len(), line));
            if out.text.as_bytes().get(byte) == Some(&b' ') {
                out.text.replace_range(byte..=byte, "\n");
                line -= used + face.width(fonts, " ");
            } else {
                out.text.insert(byte, '\n');
                out.inserted.push(byte - out.inserted.len());
                line -= used;
            }
            (line, place) = (line.max(0.0), None);
        }
        if c == ' ' {
            place = Some((out.text.len(), line));
        }
        line += advance;
        out.text.push(c);
        before = c;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use uniview_text::FixedWidths;

    fn broken(text: &str, width: f32) -> Wrapped {
        let mut fonts = Fonts::new(Box::new(FixedWidths));
        let font = fonts.font("Some font", false, false);
        wrap(text, &[Span { start: 0, face: Face { font, size: 10.0 } }], width, &mut fonts)
    }

    #[test]
    fn lines_are_broken_at_spaces() {
        // Every character is 5 wide.
        assert_eq!(broken("one two three", 35.0).text, "one two\nthree");
        assert_eq!(broken("one two three", 25.0).text, "one\ntwo\nthree");
        assert_eq!(broken("one\ntwo", 500.0).text, "one\ntwo");
        assert_eq!(broken("abcdefgh ij", 15.0).text, "abc\ndef\ngh\nij");
        assert_eq!(broken("", 10.0).lines(), 1);
        assert_eq!(broken("ab", 0.0).text, "a\nb");
        assert_eq!(broken("日本語。文字", 30.0).text, "日本\n語。文\n字");
        assert_eq!(broken("well-known", 25.0).text, "well-\nknown");
    }

    #[test]
    fn places_move_with_the_lines() {
        let wrapped = broken("abcdef gh", 15.0);
        assert_eq!(wrapped.text, "abc\ndef\ngh");
        assert_eq!([0, 2, 3, 6, 7].map(|at| wrapped.moved(at)), [0, 2, 4, 7, 8]);
    }

    #[test]
    fn columns_as_wide_as_in_excel() {
        let unit = Unit { digit: 7.0, scale: 1.0, row: 20.0 };
        assert_eq!(unit.column(9.140625), 64.0);
        assert_eq!(unit.column(0.0), 0.0);
        assert_eq!(unit.column(20.7109375), 145.0);
        assert_eq!(unit.usual_column(None), 64.0);
        assert_eq!(row_pixels(15.0), 20.0);
    }
}
