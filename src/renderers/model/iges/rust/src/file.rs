//! The sections of an IGES file: the global section, one directory entry per
//! entity, and the parameters of each entity as numbers and texts.

use std::ops::Range;

use uniview_brep::NONE;

/// A parameter of an entity.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Token {
    Number(f64),
    /// Start and end in [`Iges::texts`].
    Text(u32, u32),
    /// Left out; each field has its own default, nearly always zero.
    Empty,
}

/// The directory entry of an entity.
#[derive(Debug, Clone)]
pub struct Entry {
    pub kind: u16,
    pub form: i32,
    /// Entity number of its transformation matrix, or [`NONE`].
    pub matrix: u32,
    /// A colour number from 1 to 8, minus the pointer to a colour entity, or 0.
    pub color: i32,
    pub blank: bool,
    /// Part of another entity, which draws it.
    pub dependent: bool,
    /// 0 geometry, 1 annotation, 2 definition, 5 parameter space, 6 construction.
    pub usage: u8,
    /// Parameters, after the entity type, in [`Iges::tokens`].
    pub params: Range<u32>,
}

/// What the global section says.
#[derive(Debug, Clone, Default)]
pub struct Global {
    /// Millimetres per unit of the file.
    pub unit: f64,
    /// Smallest distance the sending system tells apart, in units of the file.
    pub resolution: f64,
    pub version: String,
}

pub struct Iges {
    pub entries: Vec<Entry>,
    pub tokens: Vec<Token>,
    pub texts: Vec<u8>,
    pub global: Global,
    /// Entries whose parameters could not all be found.
    pub damaged: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    NotIges,
    Binary,
    Compressed,
}

impl Iges {
    pub fn read(bytes: &[u8]) -> Result<Self, Fault> {
        let lines = lines(bytes);
        let first = lines.first().ok_or(Fault::NotIges)?;
        match first.get(72) {
            Some(b'S') => {}
            Some(b'C') => return Err(Fault::Compressed),
            _ if bytes.first() == Some(&b'B') || bytes.get(72) == Some(&b'B') => return Err(Fault::Binary),
            _ => return Err(Fault::NotIges),
        }
        let (mut global, mut directory, mut parameters) = (Vec::new(), Vec::new(), Vec::new());
        for line in &lines {
            match line.get(72) {
                Some(b'G') => global.extend_from_slice(&line[..72]),
                Some(b'D') => directory.push(*line),
                Some(b'P') => parameters.push(&line[..line.len().min(64)]),
                _ => {}
            }
        }
        if directory.is_empty() {
            return Err(Fault::NotIges);
        }
        let mut iges = Self { entries: Vec::with_capacity(directory.len() / 2), tokens: Vec::new(), texts: Vec::new(), global: Global::default(), damaged: 0 };
        let (delimiter, end) = iges.read_global(&global);
        iges.tokens.reserve(parameters.len() * 6);
        let mut text: Vec<u8> = Vec::new();
        let count = directory.len() / 2;
        for pair in directory.chunks_exact(2) {
            let field = |line: &[u8], i: usize| integer(line.get(i * 8..(i * 8 + 8).min(72)).unwrap_or_default());
            let (one, two) = (pair[0], pair[1]);
            let status = one.get(64..72).unwrap_or_default();
            let digit = |i: usize| status.get(i).map_or(0, |c| c.wrapping_sub(b'0') as u32 % 10);
            let pointer = |value: i64| -> u32 {
                if value > 0 && value % 2 == 1 && ((value - 1) / 2) < count as i64 { ((value - 1) / 2) as u32 } else { NONE }
            };
            let (start, lines_of) = (field(one, 1), field(two, 3));
            text.clear();
            let first = start.max(1) as usize - 1;
            let last = first.saturating_add(lines_of.max(1) as usize).min(parameters.len());
            for line in parameters.get(first..last).unwrap_or_default() {
                text.extend_from_slice(line);
            }
            let from = iges.tokens.len() as u32;
            iges.tokenize(&text, delimiter, end);
            // The first parameter repeats the entity type.
            let from = (from + 1).min(iges.tokens.len() as u32);
            if start <= 0 || first >= parameters.len() {
                iges.damaged += 1;
            }
            iges.entries.push(Entry {
                kind: field(one, 0).clamp(0, i64::from(u16::MAX)) as u16,
                form: field(two, 4).clamp(-1000, 1000) as i32,
                matrix: pointer(field(one, 6)),
                color: field(two, 2).clamp(-(1 << 30), 1 << 30) as i32,
                blank: digit(1) == 1,
                // Members of groups depend on them only logically and are drawn.
                dependent: digit(3) % 2 == 1,
                usage: (digit(4) * 10 + digit(5)) as u8,
                params: from..iges.tokens.len() as u32,
            });
        }
        Ok(iges)
    }

    /// Reads the global section and returns the two delimiters.
    fn read_global(&mut self, g: &[u8]) -> (u8, u8) {
        // The first two fields name the delimiters, each as "1H," or empty.
        let mut delimiters = [b',', b';'];
        let mut at = 0;
        for delimiter in &mut delimiters {
            while g.get(at) == Some(&b' ') {
                at += 1;
            }
            if g.get(at) == Some(&b'1') && matches!(g.get(at + 1), Some(b'H' | b'h')) {
                if let Some(c) = g.get(at + 2) {
                    *delimiter = *c;
                }
                at += 3;
            }
            // The parameter delimiter that ends the field.
            at += 1;
        }
        let [delimiter, end] = delimiters;
        let start = self.tokens.len();
        self.tokenize(g.get(at.min(g.len())..).unwrap_or_default(), delimiter, end);
        let fields: Vec<Token> = self.tokens.drain(start..).collect();
        // Fields are numbered from 1; the first two were read above.
        let get = |n: usize| fields.get(n - 3).copied().unwrap_or(Token::Empty);
        let number = |n: usize| match get(n) {
            Token::Number(value) => value,
            _ => 0.0,
        };
        let text = |n: usize| match get(n) {
            Token::Text(from, to) => String::from_utf8_lossy(&self.texts[from as usize..to as usize]).trim().to_owned(),
            _ => String::new(),
        };
        let unit = match number(14) as i64 {
            1 => 25.4,
            4 => 304.8,
            5 => 1_609_344.0,
            6 => 1000.0,
            7 => 1_000_000.0,
            8 => 0.0254,
            9 => 0.001,
            10 => 10.0,
            11 => 0.0000254,
            3 => match text(15).trim_start_matches(['1', '2', '3', '4', '5', '6', '7', '8', '9', '0']).to_ascii_uppercase().as_str() {
                "IN" | "INCH" => 25.4,
                "FT" => 304.8,
                "MI" => 1_609_344.0,
                "M" => 1000.0,
                "KM" => 1_000_000.0,
                "MIL" => 0.0254,
                "UM" => 0.001,
                "CM" => 10.0,
                "UIN" => 0.0000254,
                _ => 1.0,
            },
            _ => 1.0,
        };
        let versions = ["1.0", "ANSI Y14.26M-1981", "2.0", "3.0", "ASME/ANSI Y14.26M-1987", "4.0", "ASME Y14.26M-1989", "5.0", "5.1", "5.2", "5.3"];
        let version = number(23) as usize;
        self.global = Global {
            unit,
            resolution: number(19).abs(),
            version: versions.get(version.wrapping_sub(1)).map_or(String::new(), |v| (*v).to_owned()),
        };
        (delimiter, end)
    }

    /// Splits the parameters of one entity into tokens; stops at the end mark.
    fn tokenize(&mut self, text: &[u8], delimiter: u8, end: u8) {
        let n = text.len();
        let mut i = 0;
        loop {
            while i < n && text[i] == b' ' {
                i += 1;
            }
            if i >= n {
                break;
            }
            let mut j = i;
            while j < n && text[j].is_ascii_digit() {
                j += 1;
            }
            if j > i && j < n && matches!(text[j], b'H' | b'h') {
                // A Hollerith text: its length, H, and that many characters.
                let length = integer(&text[i..j]).max(0) as usize;
                let from = j + 1;
                let to = from.saturating_add(length).min(n);
                let start = self.texts.len() as u32;
                self.texts.extend_from_slice(&text[from..to]);
                self.tokens.push(Token::Text(start, self.texts.len() as u32));
                i = to;
                while i < n && text[i] != delimiter && text[i] != end {
                    i += 1;
                }
            } else {
                let mut j = i;
                while j < n && text[j] != delimiter && text[j] != end {
                    j += 1;
                }
                self.tokens.push(number(&text[i..j]).map_or(Token::Empty, Token::Number));
                i = j;
            }
            if i >= n || text[i] == end {
                break;
            }
            i += 1;
        }
    }

    /// The parameters of an entity.
    pub fn params(&self, entity: u32) -> &[Token] {
        self.entries.get(entity as usize).map_or(&[], |e| &self.tokens[e.params.start as usize..e.params.end as usize])
    }

    pub fn kind(&self, entity: u32) -> u16 {
        self.entries.get(entity as usize).map_or(0, |e| e.kind)
    }

    pub fn text(&self, token: Token) -> Option<String> {
        match token {
            Token::Text(from, to) => Some(String::from_utf8_lossy(&self.texts[from as usize..to as usize]).trim().to_owned()),
            _ => None,
        }
    }

    /// The entity a parameter points to.
    pub fn pointer(&self, token: Token) -> u32 {
        match token {
            Token::Number(value) if value > 0.0 && value < 4e9 => {
                let value = value as u64;
                if value % 2 == 1 && ((value - 1) / 2) < self.entries.len() as u64 { ((value - 1) / 2) as u32 } else { NONE }
            }
            _ => NONE,
        }
    }

    /// The name an entity has through a name property (406, form 15).
    pub fn name(&self, entity: u32, defined: usize) -> Option<String> {
        let params = self.params(entity);
        let associations = count(params.get(defined).copied());
        let at = defined + 1 + associations;
        let properties = count(params.get(at).copied());
        (0..properties).find_map(|k| {
            let property = self.pointer(*params.get(at + 1 + k)?);
            let entry = self.entries.get(property as usize)?;
            if entry.kind != 406 || entry.form != 15 {
                return None;
            }
            self.text(*self.params(property).get(1)?).filter(|name| !name.is_empty())
        })
    }
}

fn count(token: Option<Token>) -> usize {
    match token {
        Some(Token::Number(value)) if value > 0.0 => (value as usize).min(1 << 20),
        _ => 0,
    }
}

/// The lines of the file, each at least up to its section letter.
fn lines(bytes: &[u8]) -> Vec<&[u8]> {
    let has_breaks = bytes.iter().take(400).any(|&c| c == b'\n' || c == b'\r');
    if !has_breaks {
        return bytes.chunks(80).filter(|line| line.len() >= 73).collect();
    }
    let mut out = Vec::with_capacity(bytes.len() / 81 + 1);
    for line in bytes.split(|&c| c == b'\n') {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        if line.len() >= 73 {
            out.push(line);
        } else if line.len() > 80 {
            out.extend(line.chunks(80).filter(|l| l.len() >= 73));
        }
    }
    out
}

fn integer(field: &[u8]) -> i64 {
    let field = trim(field);
    let (negative, digits) = match field.first() {
        Some(b'-') => (true, &field[1..]),
        Some(b'+') => (false, &field[1..]),
        _ => (false, field),
    };
    let mut value: i64 = 0;
    for &c in digits {
        if !c.is_ascii_digit() {
            break;
        }
        value = value.saturating_mul(10).saturating_add(i64::from(c - b'0'));
    }
    if negative { -value } else { value }
}

fn trim(field: &[u8]) -> &[u8] {
    let start = field.iter().position(|c| *c != b' ').unwrap_or(field.len());
    let end = field.iter().rposition(|c| *c != b' ').map_or(start, |e| e + 1);
    &field[start..end]
}

/// A number as IGES writes it, with D or E before the exponent.
fn number(field: &[u8]) -> Option<f64> {
    let field = trim(field);
    if field.is_empty() || field.len() > 64 {
        return None;
    }
    let mut buffer = [0u8; 64];
    let mut length = 0;
    for &c in field {
        if c == b' ' {
            continue;
        }
        buffer[length] = if matches!(c, b'D' | b'd') { b'e' } else { c };
        length += 1;
    }
    let text = std::str::from_utf8(&buffer[..length]).ok()?;
    match text.parse::<f64>() {
        Ok(value) if value.is_finite() => Some(value),
        _ => text.strip_suffix('.').and_then(|t| t.parse().ok()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_numbers_as_written() {
        assert_eq!(number(b" 1.5D2 "), Some(150.0));
        assert_eq!(number(b"-.5"), Some(-0.5));
        assert_eq!(number(b"3"), Some(3.0));
        assert_eq!(number(b"1.E-3"), Some(0.001));
        assert_eq!(number(b""), None);
    }

    #[test]
    fn splits_texts_with_delimiters_inside() {
        let mut iges = Iges { entries: Vec::new(), tokens: Vec::new(), texts: Vec::new(), global: Global::default(), damaged: 0 };
        iges.tokenize(b"406,1,4Ha,b;,,2.0;junk", b',', b';');
        assert_eq!(iges.tokens.len(), 5);
        assert_eq!(iges.text(iges.tokens[2]).as_deref(), Some("a,b;"));
        assert_eq!(iges.tokens[3], Token::Empty);
        assert_eq!(iges.tokens[4], Token::Number(2.0));
    }
}
