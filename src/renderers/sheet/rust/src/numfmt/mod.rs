//! Excel's number format language: turns a value and a format code such as
//! `#,##0.00;[Red](#,##0.00)` into the text that Excel shows.

mod builtin;
pub mod date;
mod general;
mod locale;
mod number;
mod parse;

#[cfg(test)]
mod tests;

pub use builtin::builtin;
pub use general::{fit, general};
pub use number::Decimal;
use parse::{Kind, Section, Token};

/// A colour as 0xRRGGBB.
pub type Rgb = u32;

/// In [`Shown::text`]: the next character stands for a space of its width.
pub const PAD: char = '\u{1}';
/// In [`Shown::text`]: the next character is repeated until the cell is full.
pub const FILL: char = '\u{2}';

/// What a cell shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shown {
    /// May hold [`PAD`] and [`FILL`] marks when `marked` is set.
    pub text: String,
    pub marked: bool,
    /// The colour the format asks for, such as red for negative numbers.
    pub color: Option<Rgb>,
    /// The value cannot be shown in this format, such as a date before 1900:
    /// the cell is filled with `#`.
    pub hashes: bool,
    /// Plain General: the digits after the point depend on the width of the cell.
    pub general: bool,
}

impl Shown {
    pub fn plain(text: impl Into<String>) -> Shown {
        Shown { text: text.into(), ..Shown::default() }
    }

    /// The text without marks, as it is copied.
    pub fn copied(&self) -> String {
        if !self.marked {
            return self.text.clone();
        }
        let mut out = String::with_capacity(self.text.len());
        let mut chars = self.text.chars();
        while let Some(c) = chars.next() {
            match c {
                PAD => {
                    chars.next();
                    out.push(' ');
                }
                FILL => {
                    chars.next();
                }
                _ => out.push(c),
            }
        }
        out
    }
}

/// Collects the text of one value.
pub struct Out {
    shown: Shown,
    numerals: u8,
}

impl Out {
    fn text(&mut self, s: &str) {
        self.shown.text.push_str(s);
    }

    fn digit(&mut self, d: u8) {
        self.shown.text.push(if self.numerals == 0 { (b'0' + d) as char } else { locale::digit(d, self.numerals) });
    }

    /// `n` with at least `width` digits.
    fn number(&mut self, n: u64, width: usize) {
        for b in format!("{n:0width$}").bytes() {
            self.digit(b - b'0');
        }
    }

    fn pad(&mut self, c: char) {
        self.shown.text.push(PAD);
        self.shown.text.push(c);
        self.shown.marked = true;
    }

    fn fill(&mut self, c: char) {
        self.shown.text.push(FILL);
        self.shown.text.push(c);
        self.shown.marked = true;
    }
}

/// A format code, read once and used for many cells.
#[derive(Clone, Debug, PartialEq)]
pub struct Format {
    pub code: Box<str>,
    sections: Vec<Section>,
    /// The section for text, if the code has one.
    text: Option<usize>,
}

impl Format {
    pub fn new(code: &str) -> Format {
        let mut sections = parse::sections(code);
        let text = match sections.len() {
            4 => Some(3),
            n => Some(n - 1).filter(|&last| sections[last].kind == Kind::Text),
        };
        // "0;" hides negative numbers, but a lone empty code is General.
        if sections.len() == 1 && sections[0].tokens.is_empty() {
            sections[0].tokens.push(Token::General);
            sections[0].kind = Kind::General;
        }
        Format { code: code.into(), sections, text }
    }

    /// The format shows numbers as dates or times.
    pub fn is_date(&self) -> bool {
        self.sections[0].kind == Kind::Date
    }

    /// Numbers look as they are, with digits after the point as there is room.
    pub fn is_general(&self) -> bool {
        self.sections.len() == 1 && self.sections[0].tokens == [Token::General]
    }

    /// The section for `v`, and whether it shows the minus sign by itself.
    fn section(&self, v: f64) -> Option<(&Section, bool)> {
        let numeric = match self.text {
            Some(3) => &self.sections[..3],
            Some(at) if at > 0 => &self.sections[..at],
            _ => &self.sections[..],
        };
        let [first, rest @ ..] = numeric else { return None };
        if first.condition.is_none() && rest.iter().all(|s| s.condition.is_none()) {
            return Some(match rest {
                [negative, ..] if v < 0.0 => (negative, true),
                [_, zero] if v == 0.0 => (zero, false),
                _ => (first, false),
            });
        }
        let implied = if rest.len() == 1 { parse::Op::GreaterOrEqual } else { parse::Op::Greater };
        let condition = first.condition.unwrap_or(parse::Condition { op: implied, limit: 0.0 });
        if rest.is_empty() || condition.holds(v) {
            return Some((first, condition.only_negative() && v < 0.0));
        }
        let second = &rest[0];
        let Some(third) = rest.get(1) else {
            return match second.condition {
                Some(c) if !c.holds(v) => None,
                Some(c) => Some((second, c.only_negative())),
                None => Some((second, condition.all_from_zero())),
            };
        };
        let negative = parse::Condition { op: parse::Op::Less, limit: 0.0 };
        let condition = second.condition.unwrap_or(negative);
        if condition.holds(v) {
            Some((second, condition.only_negative()))
        } else {
            Some((third, false))
        }
    }

    /// Show a number, or a date when the format is one.
    pub fn number(&self, v: f64, date1904: bool) -> Shown {
        let Some((section, own_sign)) = self.section(v) else {
            return Shown { hashes: true, ..Shown::default() };
        };
        let mut out = Out { shown: Shown { color: section.color, ..Shown::default() }, numerals: section.numerals };
        match section.kind {
            Kind::Date => {
                let v = if own_sign { -v } else { v };
                out.shown.hashes = !date::write(section, v, date1904, &mut out);
            }
            Kind::Number => {
                if v < 0.0 && !own_sign {
                    out.text("-");
                }
                number::write(&section.tokens, v, &mut out);
            }
            Kind::General | Kind::Text => {
                out.shown.general = self.is_general();
                let shown = general(if own_sign { v.abs() } else { v });
                for token in &section.tokens {
                    match token {
                        Token::General | Token::At => out.text(&shown),
                        Token::Text(s) => out.text(s),
                        Token::Pad(c) => out.pad(*c),
                        Token::Fill(c) => out.fill(*c),
                        Token::Percent => out.text("%"),
                        Token::Comma => out.text(","),
                        Token::Point => out.text("."),
                        Token::Slash => out.text("/"),
                        _ => {}
                    }
                }
            }
        }
        out.shown
    }

    /// Show a text. Most formats leave it as it is.
    pub fn text(&self, s: &str) -> Shown {
        let Some(section) = self.text.map(|at| &self.sections[at]) else { return Shown::plain(s) };
        let mut out = Out { shown: Shown { color: section.color, ..Shown::default() }, numerals: 0 };
        for token in &section.tokens {
            match token {
                Token::At | Token::General => out.text(s),
                Token::Text(t) => out.text(t),
                Token::Pad(c) => out.pad(*c),
                Token::Fill(c) => out.fill(*c),
                Token::Comma => out.text(","),
                Token::Point => out.text("."),
                Token::Slash => out.text("/"),
                Token::Percent => out.text("%"),
                _ => {}
            }
        }
        out.shown
    }

    /// The format leaves a text as it is.
    pub fn keeps_text(&self) -> bool {
        self.text.is_none_or(|at| self.sections[at].tokens == [Token::At] && self.sections[at].color.is_none())
    }
}
