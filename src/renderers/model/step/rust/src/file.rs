//! A STEP file as a table of where each entity is. What an entity says is read
//! only when something asks for it.

use std::borrow::Cow;

use crate::digest::Digest;
use crate::kind::{Kind, Names};

/// Where an entity is.
#[derive(Debug, Clone, Copy)]
struct Entry {
    /// Just after its `=`, or where its numbers are.
    at: u32,
    /// The piece of the file that has it.
    piece: u16,
    kind: Kind,
    /// It is three numbers and no text; see `digest.rs`.
    is_packed: bool,
}

/// Number of an entity in the table, not its name in the file.
pub type Entity = u32;

const NONE: u32 = u32::MAX;

/// The entity for each name.
enum Index {
    /// For names without large gaps.
    Direct(Vec<u32>),
    Sorted(Vec<(u64, u32)>),
}

impl Index {
    fn new(most: u64, count: usize) -> Self {
        if most < count as u64 * 8 + 4096 { Self::Direct(vec![NONE; most as usize + 1]) } else { Self::Sorted(Vec::with_capacity(count)) }
    }

    fn add(&mut self, id: u64, entity: Entity) {
        match self {
            Self::Direct(direct) => {
                if let Some(place) = direct.get_mut(id as usize) {
                    *place = entity;
                }
            }
            Self::Sorted(sorted) => sorted.push((id, entity)),
        }
    }

    fn finish(&mut self) {
        if let Self::Sorted(sorted) = self {
            sorted.sort_unstable();
        }
    }
}

pub struct File<'a> {
    /// The text of the file, or what stands for it.
    pieces: Vec<Cow<'a, [u8]>>,
    entries: Vec<Entry>,
    index: Index,
    names: Names,
    /// The schema that the header names, such as `AP214`.
    pub schema: &'static str,
}

fn is_word(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_'
}

/// Where the text begins, if this is a STEP file.
pub fn start(bytes: &[u8]) -> Option<usize> {
    bytes[..bytes.len().min(1024)].windows(12).position(|w| w == b"ISO-10303-21")
}

/// Past spaces and comments.
pub fn skip_space(bytes: &[u8], mut at: usize) -> usize {
    while let Some(b) = bytes.get(at) {
        if *b <= b' ' {
            at += 1;
        } else if *b == b'/' && bytes.get(at + 1) == Some(&b'*') {
            at = bytes[at + 2..].windows(2).position(|w| w == b"*/").map_or(bytes.len(), |n| at + n + 4);
        } else {
            break;
        }
    }
    at
}

/// Past the text whose first quote is at `at`.
pub fn skip_text(bytes: &[u8], at: usize) -> usize {
    bytes[at + 1..].iter().position(|b| *b == b'\'').map_or(bytes.len(), |n| at + n + 2)
}

/// Past the next `;` that is not in a text.
fn skip_statement(bytes: &[u8], mut at: usize) -> usize {
    while let Some(b) = bytes.get(at) {
        match b {
            b'\'' => at = skip_text(bytes, at),
            b';' => return at + 1,
            b'/' if bytes.get(at + 1) == Some(&b'*') => at = skip_space(bytes, at),
            _ => at += 1,
        }
    }
    at
}

pub fn word(bytes: &[u8], at: usize) -> &[u8] {
    let rest = bytes.get(at..).unwrap_or_default();
    &rest[..rest.iter().position(|b| !is_word(*b)).unwrap_or(rest.len())]
}

/// A whole number and the place after it.
pub fn whole(bytes: &[u8], mut at: usize) -> (u64, usize) {
    let mut value = 0u64;
    while let Some(b @ b'0'..=b'9') = bytes.get(at) {
        value = value.wrapping_mul(10).wrapping_add(u64::from(b - b'0'));
        at += 1;
    }
    (value, at)
}

impl<'a> File<'a> {
    /// `None` if the bytes are no STEP file.
    pub fn new(bytes: &'a [u8]) -> Option<Self> {
        let bytes = bytes.get(..u32::MAX as usize - 1).unwrap_or(bytes);
        let mut at = start(bytes)?;
        let names = Names::new();
        let mut entries = Vec::with_capacity(bytes.len() / 48);
        let mut ids: Vec<u64> = Vec::with_capacity(bytes.len() / 48);
        let mut schema = "";
        loop {
            at = skip_space(bytes, at);
            let Some(b) = bytes.get(at) else { break };
            if *b != b'#' {
                let end = skip_statement(bytes, at);
                if word(bytes, at).eq_ignore_ascii_case(b"FILE_SCHEMA") {
                    schema = schema_name(&bytes[at..end]);
                }
                at = end;
                continue;
            }
            let (id, end) = whole(bytes, at + 1);
            let equals = skip_space(bytes, end);
            if bytes.get(equals) != Some(&b'=') {
                at = skip_statement(bytes, at);
                continue;
            }
            at = skip_space(bytes, equals + 1);
            let name = word(bytes, at);
            entries.push(Entry { at: at as u32, piece: 0, is_packed: false, kind: if name.is_empty() { Kind::Complex } else { names.find(name) } });
            ids.push(id);
            at = skip_statement(bytes, at + name.len());
        }
        let mut index = Index::new(ids.iter().copied().max().unwrap_or(0), ids.len());
        ids.iter().enumerate().for_each(|(i, id)| index.add(*id, i as u32));
        index.finish();
        Some(Self { pieces: vec![Cow::Borrowed(bytes)], entries, index, names, schema })
    }

    /// From the compact form of all pieces of a file. `None` if it is damaged.
    pub fn from_digests(digests: Vec<Digest>) -> Option<File<'static>> {
        let count = digests.iter().map(|d| d.count).sum();
        let mut index = Index::new(digests.iter().map(|d| d.highest).max()?, count);
        let mut entries = Vec::new();
        entries.try_reserve_exact(count).ok()?;
        let mut pieces = Vec::with_capacity(digests.len());
        let mut schema = "";
        for mut digest in digests {
            let piece = u16::try_from(pieces.len()).ok()?;
            digest.entities(|id, at, kind, is_packed| {
                index.add(id, entries.len() as u32);
                entries.push(Entry { at, piece, kind, is_packed });
            })?;
            if !digest.schema.is_empty() {
                schema = digest.schema;
            }
            digest.shrink();
            pieces.push(Cow::Owned(digest.bytes));
        }
        index.finish();
        Some(File { pieces, entries, index, names: Names::new(), schema })
    }

    pub fn count(&self) -> usize {
        self.entries.len()
    }

    fn find(&self, id: u64) -> Option<Entity> {
        match &self.index {
            Index::Direct(direct) => direct.get(usize::try_from(id).ok()?).copied().filter(|e| *e != NONE),
            Index::Sorted(sorted) => sorted.binary_search_by_key(&id, |e| e.0).ok().map(|i| sorted[i].1),
        }
    }

    pub fn kind(&self, entity: Entity) -> Kind {
        self.entries[entity as usize].kind
    }

    /// All entities, with their kinds.
    pub fn all(&self) -> impl Iterator<Item = (Entity, Kind)> + '_ {
        self.entries.iter().enumerate().map(|(i, e)| (i as u32, e.kind))
    }

    /// The text of an entity, from its place on, and that place. Nothing for
    /// one that is three numbers.
    fn text(&self, entity: Entity) -> (&[u8], usize) {
        let Entry { at, piece, is_packed, .. } = self.entries[entity as usize];
        if is_packed { (b"();", 0) } else { (&self.pieces[usize::from(piece)], at as usize) }
    }

    /// What is between the brackets of an entity.
    pub fn args(&self, entity: Entity) -> Args<'_> {
        let (bytes, at) = self.text(entity);
        let mut args = Args { file: self, bytes, at: at + word(bytes, at).len() };
        args.open();
        args
    }

    /// The numbers of a point or a direction. Those in a plane have only two.
    pub fn triple(&self, entity: Entity) -> Option<[f64; 3]> {
        let Entry { at, piece, is_packed, .. } = self.entries[entity as usize];
        if is_packed {
            let numbers = self.pieces[usize::from(piece)].get(at as usize..at as usize + 24)?;
            return Some([0, 8, 16].map(|i| f64::from_le_bytes(numbers[i..i + 8].try_into().expect("eight bytes"))));
        }
        let mut args = self.args(entity);
        args.skip();
        if !args.open() {
            return None;
        }
        Some([args.number()?, args.number().unwrap_or(0.0), args.number().unwrap_or(0.0)])
    }

    /// The same for one of the types of an entity, or for its only one.
    pub fn part(&self, entity: Entity, kind: Kind) -> Option<Args<'_>> {
        match self.kind(entity) {
            Kind::Complex => self.parts(entity).find(|p| p.0 == kind).map(|p| p.1),
            own => (own == kind).then(|| self.args(entity)),
        }
    }

    /// The kind of the first type of a complex entity.
    pub fn first_kind(&self, entity: Entity) -> Kind {
        let (bytes, at) = self.text(entity);
        self.names.find(word(bytes, skip_space(bytes, at + 1)))
    }

    /// The types of a complex entity, with what each of them says.
    pub fn parts(&self, entity: Entity) -> impl Iterator<Item = (Kind, Args<'_>)> {
        let mut args = self.args(entity);
        std::iter::from_fn(move || {
            args.peek();
            let name = word(args.bytes, args.at);
            if name.is_empty() {
                return None;
            }
            let mut inner = Args { at: args.at + name.len(), ..args };
            args.skip();
            inner.open();
            Some((self.names.find(name), inner))
        })
    }
}

/// The common name of the schema that a header names.
pub fn schema_name(text: &[u8]) -> &'static str {
    let has = |names: &[&str]| names.iter().any(|n| text.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n.as_bytes())));
    if has(&["AP242"]) {
        "AP242"
    } else if has(&["AUTOMOTIVE_DESIGN", "AP214"]) {
        "AP214"
    } else if has(&["CONFIG_CONTROL", "AP203"]) {
        "AP203"
    } else {
        ""
    }
}

/// Reads the values of an entity one after the other. Every call takes one
/// value, also if it is of another type than asked for.
#[derive(Clone, Copy)]
pub struct Args<'a> {
    file: &'a File<'a>,
    /// The piece of the file that it reads from.
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Args<'a> {
    /// Goes to the next value and returns its first byte.
    fn peek(&mut self) -> u8 {
        let bytes = self.bytes;
        loop {
            match bytes.get(self.at) {
                Some(b) if *b <= b' ' || *b == b',' => self.at += 1,
                Some(b'/') => self.at = skip_space(bytes, self.at).max(self.at + 1),
                Some(b) => return *b,
                None => return b';',
            }
        }
    }

    /// Whether there is nothing more between these brackets.
    pub fn is_done(&mut self) -> bool {
        matches!(self.peek(), b')' | b';')
    }

    /// Goes into a list. False if the next value is none; it is taken then.
    pub fn open(&mut self) -> bool {
        if self.peek() == b'(' {
            self.at += 1;
            return true;
        }
        self.skip();
        false
    }

    /// Leaves a list, past what is left in it.
    pub fn close(&mut self) {
        while !self.is_done() {
            self.skip();
        }
        if self.peek() == b')' {
            self.at += 1;
        }
    }

    /// Takes a value.
    pub fn skip(&mut self) {
        let bytes = self.bytes;
        let mut depth = 0;
        loop {
            match self.peek() {
                b';' => return,
                b')' if depth == 0 => return,
                b')' => {
                    self.at += 1;
                    depth -= 1;
                }
                b'(' => {
                    self.at += 1;
                    depth += 1;
                }
                b'\'' => self.at = skip_text(bytes, self.at),
                b'"' => self.at = bytes[self.at + 1..].iter().position(|b| *b == b'"').map_or(bytes.len(), |n| self.at + n + 2),
                first => {
                    self.at += 1;
                    while bytes.get(self.at).is_some_and(|b| *b > b' ' && !matches!(b, b',' | b'(' | b')' | b';' | b'\'')) {
                        self.at += 1;
                    }
                    // A type in front of its value belongs to it.
                    if first.is_ascii_alphabetic() && bytes.get(skip_space(bytes, self.at)) == Some(&b'(') {
                        continue;
                    }
                }
            }
            if depth == 0 {
                return;
            }
        }
    }

    pub fn skip_many(&mut self, count: usize) -> &mut Self {
        (0..count).for_each(|_| self.skip());
        self
    }

    pub fn entity(&mut self) -> Option<Entity> {
        if self.peek() != b'#' {
            self.skip();
            return None;
        }
        let (id, end) = whole(self.bytes, self.at + 1);
        self.at = end;
        self.file.find(id)
    }

    /// Calls `each` at every value of a list and of the lists in it.
    fn each(&mut self, mut each: impl FnMut(&mut Self)) {
        let mut depth = 0;
        loop {
            match self.peek() {
                b';' => return,
                b')' if depth == 0 => return,
                b'(' => {
                    self.at += 1;
                    depth += 1;
                }
                b')' => {
                    self.at += 1;
                    depth -= 1;
                }
                _ => each(self),
            }
            if depth == 0 {
                return;
            }
        }
    }

    /// A list of entities, at any depth. Other values in it are left out.
    pub fn list(&mut self) -> Vec<Entity> {
        let mut out = Vec::new();
        self.each(|args| out.extend(args.entity()));
        out
    }

    /// A list of numbers, at any depth.
    pub fn numbers(&mut self, out: &mut Vec<f64>) {
        self.each(|args| out.extend(args.number()));
    }

    /// `.T.` or `.F.`
    pub fn flag(&mut self) -> Option<bool> {
        match self.word() {
            b"T" => Some(true),
            b"F" => Some(false),
            _ => None,
        }
    }

    /// The name between two dots.
    pub fn word(&mut self) -> &'a [u8] {
        if self.peek() != b'.' {
            self.skip();
            return b"";
        }
        let name = word(self.bytes, self.at + 1);
        self.skip();
        name
    }

    /// A number, also one with the name of its type around it.
    pub fn number(&mut self) -> Option<f64> {
        let bytes = self.bytes;
        match self.peek() {
            b'0'..=b'9' | b'-' | b'+' | b'.' => {
                let (value, end) = number(bytes, self.at);
                if value.is_some() {
                    self.at = end;
                } else {
                    self.skip();
                }
                value
            }
            b'A'..=b'Z' | b'a'..=b'z' => {
                let mut inner = Self { at: self.at + word(bytes, self.at).len(), ..*self };
                self.skip();
                // No deeper: a file could otherwise say so without end.
                (inner.peek() == b'(' && inner.open() && !inner.peek().is_ascii_alphabetic()).then(|| inner.number()).flatten()
            }
            _ => {
                self.skip();
                None
            }
        }
    }

    pub fn text(&mut self) -> Option<String> {
        if self.peek() != b'\'' {
            self.skip();
            return None;
        }
        let bytes = self.bytes;
        let start = self.at + 1;
        self.at = skip_text(bytes, self.at);
        // Two quotes stand for one.
        while bytes.get(self.at) == Some(&b'\'') {
            self.at = skip_text(bytes, self.at);
        }
        Some(decode(&bytes[start..(self.at - 1).max(start)]))
    }
}

/// Powers of ten that `f64` holds exactly.
const TENS: [f64; 23] = [
    1e0, 1e1, 1e2, 1e3, 1e4, 1e5, 1e6, 1e7, 1e8, 1e9, 1e10, 1e11, 1e12, 1e13, 1e14, 1e15, 1e16, 1e17, 1e18, 1e19, 1e20, 1e21, 1e22,
];

/// A number and the place after it.
pub fn number(bytes: &[u8], start: usize) -> (Option<f64>, usize) {
    let negative = bytes[start] == b'-';
    let mut at = start + usize::from(matches!(bytes[start], b'-' | b'+'));
    let (mut digits, mut exponent) = (0u64, 0i32);
    let (mut any, mut dot) = (false, false);
    while let Some(b) = bytes.get(at) {
        match b {
            b'0'..=b'9' => {
                any = true;
                // So many digits fit; what comes after does not count.
                if digits < 1_000_000_000_000_000_000 {
                    digits = digits * 10 + u64::from(b - b'0');
                    exponent -= i32::from(dot);
                } else {
                    exponent += i32::from(!dot);
                }
            }
            b'.' if !dot => dot = true,
            _ => break,
        }
        at += 1;
    }
    if !any {
        return (None, at);
    }
    if let Some(b'e' | b'E' | b'd' | b'D') = bytes.get(at) {
        let sign = bytes.get(at + 1).copied().filter(|b| matches!(b, b'-' | b'+'));
        let from = at + 1 + usize::from(sign.is_some());
        let (power, past) = whole(bytes, from);
        if past > from {
            let power = power.min(10_000) as i32;
            exponent = exponent.saturating_add(if sign == Some(b'-') { -power } else { power });
            at = past;
        }
    }
    let power = exponent.unsigned_abs() as usize;
    let value = match TENS.get(power) {
        _ if digits == 0 => 0.0,
        Some(ten) if exponent < 0 => digits as f64 / ten,
        Some(ten) => digits as f64 * ten,
        None => digits as f64 * 10f64.powi(exponent),
    };
    (Some(if negative { -value } else { value }), at)
}

/// The text between two quotes. `''`, `\X\E9`, `\X2\00E9\X0\`, `\X4\`, `\S\i`
/// and `\PA\` stand for other characters.
fn decode(bytes: &[u8]) -> String {
    // Long texts go on in the next line, which is no part of them.
    let joined: Vec<u8>;
    let mut bytes = bytes;
    if bytes.iter().any(|b| matches!(b, b'\r' | b'\n')) {
        joined = bytes.iter().copied().filter(|b| !matches!(b, b'\r' | b'\n')).collect();
        bytes = &joined;
    }
    let hex = |bytes: &[u8]| std::str::from_utf8(bytes).ok().and_then(|s| u32::from_str_radix(s, 16).ok());
    let mut out = String::with_capacity(bytes.len());
    let mut plain: Vec<u8> = Vec::new();
    // Programs that break the rules write UTF-8 or the bytes of their system.
    let flush = |plain: &mut Vec<u8>, out: &mut String| {
        match std::str::from_utf8(plain) {
            Ok(text) => out.push_str(text),
            Err(_) => out.extend(plain.iter().map(|b| char::from(*b))),
        }
        plain.clear();
    };
    let mut at = 0;
    while at < bytes.len() {
        let rest = &bytes[at..];
        if rest.starts_with(b"''") || rest.starts_with(b"\\\\") {
            plain.push(rest[0]);
            at += 2;
        } else if rest.starts_with(b"\\X\\") && rest.len() >= 5 {
            flush(&mut plain, &mut out);
            out.extend(hex(&rest[3..5]).and_then(char::from_u32));
            at += 5;
        } else if rest.starts_with(b"\\X2\\") || rest.starts_with(b"\\X4\\") {
            flush(&mut plain, &mut out);
            let end = rest.windows(4).position(|w| w == b"\\X0\\").unwrap_or(rest.len());
            let digits = &rest[4.min(end)..end];
            if rest[2] == b'2' {
                let units: Vec<u16> = digits.chunks_exact(4).filter_map(|c| hex(c).map(|v| v as u16)).collect();
                out.push_str(&String::from_utf16_lossy(&units));
            } else {
                out.extend(digits.chunks_exact(8).filter_map(|c| hex(c).and_then(char::from_u32)));
            }
            at += end + 4;
        } else if rest.starts_with(b"\\S\\") && rest.len() >= 4 {
            flush(&mut plain, &mut out);
            out.push(char::from(rest[3] | 128));
            at += 4;
        } else if rest.len() >= 4 && rest[0] == b'\\' && rest[1] == b'P' && rest[3] == b'\\' {
            at += 4;
        } else {
            plain.push(rest[0]);
            at += 1;
        }
    }
    flush(&mut plain, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_exact() {
        let texts = ["0.", "1.", "-12.5", "1.E-05", "3.14159265358979323846", "-0.000123", "123456789012345678901234.", "2.5E+3", "1.7976E300", "4.9E-300", ".5", "7"];
        for text in texts {
            let exact: f64 = text.parse().unwrap();
            let (value, end) = number(text.as_bytes(), 0);
            assert!((value.unwrap() - exact).abs() <= exact.abs() * 4e-15, "{text}");
            assert_eq!(end, text.len());
        }
        assert_eq!(number(b"-,", 0).0, None);
    }

    #[test]
    fn texts_in_every_coding() {
        assert_eq!(decode(b"it''s"), "it's");
        assert_eq!(decode(b"one na\r\nme"), "one name");
        assert_eq!(decode(b"Geh\\X\\E4use"), "Geh\u{e4}use");
        assert_eq!(decode(b"\\X2\\6A5F68B0\\X0\\ 1"), "\u{6a5f}\u{68b0} 1");
        assert_eq!(decode(b"\\X4\\0001F600\\X0\\"), "\u{1f600}");
        assert_eq!(decode(b"\\PA\\\\S\\d"), "\u{e4}");
        assert_eq!(decode("Geh\u{e4}use".as_bytes()), "Geh\u{e4}use");
        assert_eq!(decode(b"Geh\xE4use \\\\ \\X2\\00"), "Geh\u{e4}use \\ ");
    }

    #[test]
    fn values_one_after_the_other() {
        let text = b"ISO-10303-21;HEADER;FILE_SCHEMA(('CONFIG_CONTROL_DESIGN'));ENDSEC;DATA;\n\
            #10 = /* ; */ CIRCLE ( 'a;b''#1', #20 , 2.5 ) ;#20=(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.));\n\
            #7=OTHER($,(1.,(2,3.)),LENGTH_MEASURE(4.5),.T.,(#10,#20,#99),'x');ENDSEC;END-ISO-10303-21;";
        let file = File::new(text).unwrap();
        assert_eq!((file.count(), file.schema), (3, "AP203"));
        assert_eq!([0, 1, 2].map(|e| file.kind(e)), [Kind::Circle, Kind::Complex, Kind::Other]);
        let mut circle = file.args(0);
        assert_eq!(circle.text().unwrap(), "a;b'#1");
        assert_eq!((circle.entity(), circle.number(), circle.number()), (Some(1), Some(2.5), None));
        let mut unit = file.part(1, Kind::SiUnit).unwrap();
        assert_eq!((unit.word(), unit.word()), (&b"MILLI"[..], &b"METRE"[..]));
        assert!(file.part(1, Kind::LengthUnit).is_some() && file.part(1, Kind::Circle).is_none());
        let mut other = file.args(2);
        assert_eq!(other.entity(), None);
        let mut numbers = Vec::new();
        other.numbers(&mut numbers);
        assert_eq!(numbers, [1.0, 2.0, 3.0]);
        assert_eq!((other.number(), other.flag(), other.list()), (Some(4.5), Some(true), vec![0, 1]));
        assert_eq!(other.text().unwrap(), "x");
        assert!(other.is_done() && other.text().is_none());
    }

    #[test]
    fn broken_text_ends() {
        for text in ["DATA;#1=A('", "#1=", "#1=A((((", "#1=A(/*", "#1=(A(", "#", "#1=A(/", "#1=(A(B(C(", "#1=A(\"", "#1=A(1.,-"] {
            let text = format!("ISO-10303-21;{text}");
            let file = File::new(text.as_bytes()).unwrap();
            for (entity, _) in file.all() {
                let mut args = file.args(entity);
                args.skip_many(5);
                args.close();
                let mut args = file.args(entity);
                args.numbers(&mut Vec::new());
                args.text();
                file.parts(entity).count();
            }
        }
        assert!(File::new(b"solid x").is_none());
    }
}
