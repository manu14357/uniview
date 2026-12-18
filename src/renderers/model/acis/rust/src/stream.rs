//! The records of an ACIS or ASM file and their fields, the same for text and
//! binary files.
//!
//! One pass over the file notes where each record and each named scope begins;
//! fields are read from the bytes when they are asked for.

/// A field of a record.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Token<'a> {
    Int(i64),
    Real(f64),
    Flag(bool),
    Enum(i64),
    Ref(i64),
    Text(&'a [u8]),
    /// Name of a record, a scope or a kind of shape. In text files also every
    /// other bare word.
    Word(&'a [u8]),
    Open,
    Close,
    End,
}

#[derive(Debug, Clone, Copy)]
struct Record {
    /// Where the name begins, or the part of it that tells the class.
    name: u32,
    /// Where the first field begins.
    fields: u32,
}

/// What is known about a file before its records are looked at.
#[derive(Debug)]
pub struct Stream<'a> {
    data: &'a [u8],
    text: bool,
    /// Whole numbers of a binary file take 8 bytes and not 4.
    wide: bool,
    /// Autodesk's branch of the kernel.
    pub asm: bool,
    /// Save format: 100 times the major version plus the minor one.
    pub version: u32,
    /// Millimetres per unit of length, if the file tells.
    pub unit: Option<f64>,
    /// The file ended before its last record, or makes no sense from there on.
    pub damaged: bool,
    /// Where the next file begins, for several can follow each other.
    end: usize,
    records: Vec<Record>,
    /// Start of every scope that has a name, which other scopes refer to.
    scopes: Vec<u32>,
    /// Texts of the names that a newer binary file writes only once.
    names: Vec<&'a [u8]>,
}

/// Follows the version word of a naming attribute, without a tag of its own.
const NAMING: [u8; 20] = [0, 0, 0, 0, 0x08, 0xac, 0x26, 0xae, 0x33, 0xcd, 0xd3, 0x11, 0xb5, 0x89, 0, 0x90, 0x27, 0x07, 0xc6, 0xf2];

fn word<const N: usize>(data: &[u8], at: usize) -> Option<[u8; N]> {
    data.get(at..)?.first_chunk::<N>().copied()
}

fn is_space(byte: u8) -> bool {
    byte <= b' '
}

impl<'a> Stream<'a> {
    /// Whether these bytes begin like a binary ACIS or ASM file.
    pub fn is_binary(data: &[u8]) -> bool {
        data.starts_with(b"ACIS BinaryFile") || data.starts_with(b"ASM BinaryFile")
    }

    /// `None` if the bytes do not begin like such a file.
    pub fn open(data: &'a [u8]) -> Option<Self> {
        if Self::is_binary(data) { Self::binary(data) } else { Self::text(data) }
    }

    fn new(data: &'a [u8], text: bool, version: u32) -> Self {
        let (records, scopes) = (Vec::with_capacity(data.len() / 72), Vec::new());
        Self { data, text, wide: false, asm: false, version, unit: None, damaged: false, end: data.len(), records, scopes, names: Vec::new() }
    }

    fn binary(data: &'a [u8]) -> Option<Self> {
        let asm = data.starts_with(b"ASM");
        // Only ASM has a digit for the size of numbers there. The 4 at the end
        // of "ACIS BinaryFile4" is the first byte of the version, 2100.
        let mut stream = Self::new(data, false, u32::from_le_bytes(word(data, 15)?));
        (stream.asm, stream.wide) = (asm, asm && data.get(14) == Some(&b'8'));
        let mut at = if stream.wide { 47 } else { 31 };
        // Three texts and three numbers: who wrote it, scale and tolerances.
        let mut scale = None;
        for _ in 0..6 {
            let start = Cursor { stream: &stream, at, pending: 0 };
            let mut cursor = start;
            match cursor.next()? {
                Token::Text(_) => {}
                Token::Real(value) => scale = scale.or(Some(value)),
                _ => break,
            }
            at = cursor.at;
        }
        // ASM files are in centimetres whatever they say.
        stream.unit = if stream.asm { Some(10.0) } else { scale.filter(|s| s.is_finite() && *s > 0.0) };
        // Newer versions add a licence key.
        if matches!(data.get(at), Some(0x0a | 0x0b)) {
            let mut cursor = Cursor { stream: &stream, at: at + 1, pending: 0 };
            if matches!(cursor.next(), Some(Token::Text(_))) {
                at = cursor.at;
            }
        }
        stream.scan_binary(at);
        Some(stream)
    }

    /// Length of the payload of a tag that has one of fixed size.
    fn size_of(&self, tag: u8) -> Option<usize> {
        let int = if self.wide { 8 } else { 4 };
        Some(match tag {
            0x02 => 1,
            0x03 => 2,
            0x05 => 4,
            0x06 | 0x17 => 8,
            0x04 | 0x0c | 0x15 => int,
            0x0a | 0x0b | 0x0f | 0x10 | 0x11 => 0,
            0x13 | 0x14 => 24,
            0x16 => 16,
            _ => return None,
        })
    }

    /// The text after a tag that has one, and where it ends.
    fn counted(&self, tag: u8, at: usize) -> Option<(&'a [u8], usize)> {
        let (count, at) = match tag {
            0x07 | 0x0d | 0x0e => (usize::from(*self.data.get(at)?), at + 1),
            0x08 => (usize::from(u16::from_le_bytes(word(self.data, at)?)), at + 2),
            0x09 | 0x12 => (u32::from_le_bytes(word(self.data, at)?) as usize, at + if self.wide { 8 } else { 4 }),
            _ => return None,
        };
        let end = at.checked_add(count)?;
        Some((self.data.get(at..end)?, end))
    }

    fn scan_binary(&mut self, mut at: usize) {
        let mut interned = None;
        // Where the name of the record begins, whether the last of its parts
        // was read, and how deep in scopes we are.
        let (mut name, mut named, mut depth, mut opened) = (None, false, 0u32, false);
        while let Some(&tag) = self.data.get(at) {
            match tag {
                0x0d | 0x0e => {
                    let Some((text, end)) = self.counted(tag, at + 1) else { break };
                    let interned = *interned.get_or_insert_with(|| text.ends_with(b"%\x01\0\0\0") || text.ends_with(b"%1"));
                    let plain = if interned { self.learn(text) } else { text };
                    if opened && plain != b"ref" {
                        self.scopes.push(at as u32);
                    }
                    if !named {
                        let first = *name.get_or_insert(at);
                        if first == at && (plain == b"End" || plain == b"Begin" || plain == b"delta_state" || plain.starts_with(b"End-of-")) {
                            // Before the end there can be how the shape was made.
                            self.end = self.after_end(at);
                            return;
                        }
                        if tag == 0x0d {
                            named = true;
                            self.records.push(Record { name: first as u32, fields: end as u32 });
                        }
                    }
                    at = end;
                    opened = false;
                    continue;
                }
                0x0f => {
                    depth += 1;
                    opened = true;
                    at += 1;
                    continue;
                }
                0x10 if depth == 0 => break,
                0x10 => depth -= 1,
                0x11 if depth > 0 => break,
                0x11 => (name, named) = (None, false),
                0 if self.data[at..].starts_with(&NAMING) => {
                    at += NAMING.len();
                    continue;
                }
                _ => {}
            }
            opened = false;
            at = match self.size_of(tag) {
                Some(size) => at + 1 + size,
                None => match self.counted(tag, at + 1) {
                    Some((text, end)) => {
                        // Names of attributes are in the same list.
                        if interned == Some(true) {
                            self.learn(text);
                        }
                        end
                    }
                    None => break,
                },
            };
        }
        self.damaged = at < self.data.len() || depth > 0;
    }

    /// Where a binary file stops whose last name begins here.
    fn after_end(&self, mut at: usize) -> usize {
        for _ in 0..5 {
            let Some((&tag, (text, end))) = self.data.get(at).and_then(|tag| Some((tag, self.counted(*tag, at + 1)?))) else { break };
            if text.ends_with(b"data") && tag == 0x0d {
                return end;
            }
            at = end;
        }
        self.data.len()
    }

    /// The next file after this one.
    pub fn following(&self) -> Option<Self> {
        Self::open(self.data.get(self.end..).filter(|rest| rest.len() > 31)?)
    }

    fn text(data: &'a [u8]) -> Option<Self> {
        let mut at = if data.starts_with(b"\xef\xbb\xbf") { 3 } else { 0 };
        // Files of Sun's design tools begin with lines for mail.
        if data[at..].starts_with(b"X-Sun-") {
            at = data.windows(2).position(|two| two == b"\n\n")? + 2;
        }
        let mut probe = Cursor { stream: &Self::new(data, true, 0), at, pending: 0 };
        let version = probe.int().filter(|version| (100..1_000_000).contains(version))?;
        for _ in 0..3 {
            probe.int()?;
        }
        at = probe.at;
        let mut stream = Self::new(data, true, version as u32);
        let line = |from: usize| data.get(from..)?.iter().position(|byte| *byte == b'\n').map(|end| from + end + 1);
        at = line(at)?;
        if version >= 200 {
            let products = at;
            at = line(at)?;
            stream.asm = version >= 10_000 || data[products..at].windows(5).any(|five| five == b" ASM ");
            let mut cursor = Cursor { stream: &stream, at, pending: 0 };
            let scale = cursor.real()?;
            stream.unit = (scale.is_finite() && scale > 0.0).then_some(scale);
            at = line(at)?;
            // A line of its own with a licence key.
            let mut cursor = Cursor { stream: &stream, at, pending: 0 };
            if let Some(Token::Word(b"T" | b"F")) = cursor.next() {
                at = line(at)?;
            }
        }
        stream.scan_text(at);
        Some(stream)
    }

    fn scan_text(&mut self, mut at: usize) {
        let data = self.data;
        let (mut named, mut depth) = (false, 0u32);
        loop {
            while data.get(at).is_some_and(|byte| is_space(*byte)) {
                at += 1;
            }
            let start = at;
            match data.get(at) {
                None => break,
                Some(b'#') => {
                    at += 1;
                    if depth > 0 {
                        break;
                    }
                    named = false;
                }
                Some(b'{') => {
                    depth += 1;
                    let (word, end) = text_word(data, at + 1);
                    if word.first().is_some_and(u8::is_ascii_alphabetic) && word != b"ref" {
                        self.scopes.push(start as u32 + 1);
                    }
                    at = end.max(at + 1);
                }
                Some(b'}') => {
                    at += 1;
                    if depth == 0 {
                        break;
                    }
                    depth -= 1;
                }
                Some(b'@') => {
                    let Some((_, end)) = counted_text(data, at) else { break };
                    at = end;
                }
                Some(_) => {
                    let (word, end) = text_word(data, at);
                    at = end;
                    if !named {
                        // A number before the name counts the records.
                        if word.len() > 1 && word[0] == b'-' && word[1..].iter().all(u8::is_ascii_digit) {
                            continue;
                        }
                        if word.starts_with(b"End-of-") || word.starts_with(b"Begin-of-") || word == b"delta_state" {
                            self.end = if word.ends_with(b"-data") { end } else { data.len() };
                            return;
                        }
                        // Another file can follow directly.
                        if word[0].is_ascii_digit() {
                            self.end = start;
                            break;
                        }
                        named = true;
                        self.records.push(Record { name: start as u32, fields: end as u32 });
                    }
                }
            }
        }
        self.damaged = self.version >= 106 || depth > 0;
    }

    pub fn is_text(&self) -> bool {
        self.text
    }

    /// Written by CST's tools for antennas.
    pub fn is_from_cst(&self) -> bool {
        !self.text && self.data.get(33..).is_some_and(|rest| rest.starts_with(b"CST "))
    }

    /// How many records there are.
    pub fn len(&self) -> usize {
        self.records.len()
    }

    /// The fields of a record.
    pub fn fields(&self, record: usize) -> Option<Cursor<'_>> {
        Some(Cursor { stream: self, at: self.records.get(record)?.fields as usize, pending: 0 })
    }

    /// The first part of a record's name, which tells its class: `tedge` for a
    /// `tedge-edge`.
    pub fn class(&self, record: usize) -> &'a [u8] {
        let Some(record) = self.records.get(record) else { return b"" };
        let at = record.name as usize;
        if self.text {
            let (word, _) = text_word(self.data, at);
            return word.split(|byte| *byte == b'-').next().unwrap_or(word);
        }
        let tag = self.data.get(at).copied().unwrap_or(0);
        self.counted(tag, at + 1).map_or(b"", |(text, _)| self.plain(text))
    }

    /// The scope that `{ ref number }` stands for.
    pub fn scope(&self, number: usize) -> Option<Cursor<'_>> {
        Some(Cursor { stream: self, at: *self.scopes.get(number)? as usize, pending: 0 })
    }

    /// A name without its number, or the name that the number stands for.
    fn plain(&self, text: &'a [u8]) -> &'a [u8] {
        match numbered(text).filter(|_| !self.names.is_empty()) {
            Some((b"", id)) => self.names.get(id.wrapping_sub(1)).copied().unwrap_or(b""),
            Some((name, id)) if id <= self.names.len() => name,
            _ => text,
        }
    }

    /// Like [`Self::plain`], and keeps a name that comes for the first time.
    fn learn(&mut self, text: &'a [u8]) -> &'a [u8] {
        if let Some((name, id)) = numbered(text) {
            if !name.is_empty() && id == self.names.len() + 1 {
                self.names.push(name);
            }
        }
        self.plain(text)
    }
}

/// The two parts of a name that newer binary files write with its number, or
/// as only the number when it comes again. The number is in four bytes or, in
/// version 21, in digits.
fn numbered(text: &[u8]) -> Option<(&[u8], usize)> {
    if let Some((name, [b'%', a, b, c, d @ 0..=1])) = text.split_last_chunk::<5>() {
        return Some((name, u32::from_le_bytes([*a, *b, *c, *d]) as usize));
    }
    let percent = text.iter().rposition(|byte| *byte == b'%')?;
    let number = whole(&text[percent + 1..]).filter(|_| text[percent + 1].is_ascii_digit())?;
    Some((&text[..percent], usize::try_from(number).ok()?))
}

/// The word at `at` after any spaces, and where it ends.
fn text_word(data: &[u8], mut at: usize) -> (&[u8], usize) {
    while data.get(at).is_some_and(|byte| is_space(*byte)) {
        at += 1;
    }
    let rest = &data[at.min(data.len())..];
    let end = rest.iter().position(|byte| is_space(*byte) || matches!(byte, b'{' | b'}' | b'#')).unwrap_or(rest.len());
    (&rest[..end], at + end)
}

/// The text after `@count`, and where it ends.
fn counted_text(data: &[u8], at: usize) -> Option<(&[u8], usize)> {
    let digits = data.get(at + 1..)?.iter().take(9).take_while(|byte| byte.is_ascii_digit()).count();
    let count = data[at + 1..at + 1 + digits].iter().fold(0, |n, digit| n * 10 + usize::from(digit - b'0'));
    let start = at + 1 + digits + 1;
    Some((data.get(start..start + count)?, start + count))
}

fn whole(word: &[u8]) -> Option<i64> {
    let (minus, digits) = match word.split_first()? {
        (b'-', rest) => (true, rest),
        (b'+', rest) => (false, rest),
        _ => (false, word),
    };
    if digits.is_empty() || digits.len() > 18 || !digits.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let value = digits.iter().fold(0, |n, digit| n * 10 + i64::from(digit - b'0'));
    Some(if minus { -value } else { value })
}

/// A decimal number, right to the last digit but one; that is much faster than
/// the exact way.
fn decimal(word: &[u8]) -> Option<f64> {
    let (minus, rest) = match word.split_first()? {
        (b'-', rest) => (true, rest),
        (b'+', rest) => (false, rest),
        _ => (false, word),
    };
    let (mut mantissa, mut digits, mut exponent, mut point) = (0u64, 0, 0i32, false);
    let mut at = 0;
    while let Some(byte) = rest.get(at) {
        match byte {
            b'0'..=b'9' => {
                digits += 1;
                if mantissa < 1 << 59 {
                    mantissa = mantissa * 10 + u64::from(byte - b'0');
                    exponent -= i32::from(point);
                } else {
                    exponent += i32::from(!point);
                }
            }
            b'.' if !point => point = true,
            b'e' | b'E' if digits > 0 => {
                exponent += whole(&rest[at + 1..]).filter(|e| e.abs() < 10_000)? as i32;
                at = rest.len();
                break;
            }
            _ => return None,
        }
        at += 1;
    }
    if digits == 0 || at != rest.len() {
        return None;
    }
    let mantissa = mantissa as f64;
    let value = match exponent {
        0 => mantissa,
        -22..=-1 => mantissa / 10f64.powi(-exponent),
        -300..=300 => mantissa * 10f64.powi(exponent),
        // Split, for neither power to be out of reach.
        _ => mantissa * 10f64.powi(exponent / 2) * 10f64.powi(exponent - exponent / 2),
    };
    Some(if minus { -value } else { value })
}

/// Reads one field after the other.
#[derive(Debug, Clone, Copy)]
pub struct Cursor<'a> {
    pub stream: &'a Stream<'a>,
    at: usize,
    /// Coordinates left of the point that was begun.
    pending: u8,
}

impl<'a> Cursor<'a> {
    pub fn next(&mut self) -> Option<Token<'a>> {
        if self.stream.text { self.next_text() } else { self.next_binary() }
    }

    fn next_text(&mut self) -> Option<Token<'a>> {
        let data = self.stream.data;
        while is_space(*data.get(self.at)?) {
            self.at += 1;
        }
        let byte = data[self.at];
        self.at += 1;
        Some(match byte {
            b'{' => Token::Open,
            b'}' => Token::Close,
            b'#' => Token::End,
            b'@' => {
                let (text, end) = counted_text(data, self.at - 1)?;
                self.at = end;
                Token::Text(text)
            }
            b'$' => {
                let (word, end) = text_word(data, self.at);
                self.at = end;
                Token::Ref(whole(word)?)
            }
            _ => {
                let (word, end) = text_word(data, self.at - 1);
                self.at = end;
                if !matches!(byte, b'0'..=b'9' | b'-' | b'+' | b'.') {
                    Token::Word(word)
                } else if let Some(value) = whole(word) {
                    Token::Int(value)
                } else {
                    decimal(word).map_or(Token::Word(word), Token::Real)
                }
            }
        })
    }

    fn next_binary(&mut self) -> Option<Token<'a>> {
        let (stream, data) = (self.stream, self.stream.data);
        let float = |at: usize| word(data, at).map(f64::from_le_bytes);
        if self.pending > 0 {
            self.pending -= 1;
            self.at += 8;
            return float(self.at - 8).map(Token::Real);
        }
        let tag = *data.get(self.at)?;
        let at = self.at + 1;
        if tag == 0 && data[self.at..].starts_with(&NAMING) {
            self.at += NAMING.len();
            return self.next_binary();
        }
        let Some(size) = stream.size_of(tag) else {
            let (text, end) = stream.counted(tag, at)?;
            self.at = end;
            let text = stream.plain(text);
            return Some(if tag == 0x0d || tag == 0x0e { Token::Word(text) } else { Token::Text(text) });
        };
        self.at = at + size;
        let int = || Some(if size == 8 { i64::from_le_bytes(word(data, at)?) } else { i64::from(i32::from_le_bytes(word(data, at)?)) });
        Some(match tag {
            0x02 => Token::Int(i64::from(*data.get(at)?)),
            0x03 => Token::Int(i64::from(i16::from_le_bytes(word(data, at)?))),
            0x04 | 0x17 => Token::Int(int()?),
            0x05 => Token::Real(f64::from(f32::from_le_bytes(word(data, at)?))),
            0x06 => Token::Real(float(at)?),
            0x0a => Token::Flag(true),
            0x0b => Token::Flag(false),
            0x0c => Token::Ref(int()?),
            0x0f => Token::Open,
            0x10 => Token::Close,
            0x15 => Token::Enum(int()?),
            0x13 | 0x14 | 0x16 => {
                self.at = at + 8;
                self.pending = (size / 8 - 1) as u8;
                Token::Real(float(at)?)
            }
            _ => Token::End,
        })
    }

    /// Bytes between here and the end of the file.
    pub fn left(&self) -> usize {
        self.stream.data.len().saturating_sub(self.at)
    }

    pub fn peek(&self) -> Option<Token<'a>> {
        let mut ahead = *self;
        ahead.next()
    }

    /// The next field, if `test` accepts it.
    pub fn take<T>(&mut self, test: impl FnOnce(Token<'a>) -> Option<T>) -> Option<T> {
        let mut ahead = *self;
        let value = test(ahead.next()?)?;
        *self = ahead;
        Some(value)
    }

    pub fn int(&mut self) -> Option<i64> {
        self.take(|token| match token {
            Token::Int(value) | Token::Enum(value) => Some(value),
            _ => None,
        })
    }

    pub fn real(&mut self) -> Option<f64> {
        let value = self.take(|token| match token {
            Token::Real(value) => Some(value),
            Token::Int(value) => Some(value as f64),
            _ => None,
        })?;
        value.is_finite().then_some(value)
    }

    pub fn point(&mut self) -> Option<[f64; 3]> {
        Some([self.real()?, self.real()?, self.real()?])
    }

    /// Number of a record. `Some(None)` is a reference to nothing.
    pub fn reference(&mut self) -> Option<Option<usize>> {
        // The first versions wrote a bare number.
        let bare = self.stream.text && self.stream.version < 103;
        self.take(|token| match token {
            Token::Ref(value) => Some(usize::try_from(value).ok()),
            Token::Int(value) if bare => Some(usize::try_from(value).ok()),
            _ => None,
        })
    }

    /// One of two states; true is the one that is not usual, such as
    /// `reversed` and `double`.
    pub fn flag(&mut self) -> Option<bool> {
        self.take(|token| match token {
            Token::Flag(value) => Some(value),
            Token::Int(value @ 0..=1) => Some(value == 1),
            Token::Word(b"F" | b"I" | b"forward" | b"forward_v" | b"single" | b"out" | b"no_rotate" | b"no_reflect" | b"no_shear") => Some(false),
            Token::Word(b"T" | b"reversed" | b"reverse_v" | b"double" | b"in" | b"rotate" | b"reflect" | b"shear") => Some(true),
            _ => None,
        })
    }

    /// The end of a range: nothing if it is open.
    pub fn bound(&mut self) -> Option<Option<f64>> {
        let finite = self.take(|token| match token {
            Token::Flag(value) => Some(value),
            Token::Word(b"I") => Some(false),
            Token::Word(b"F") => Some(true),
            _ => None,
        })?;
        if finite { self.real().map(Some) } else { Some(None) }
    }

    /// A choice, which text files write as one of `words`.
    pub fn choice(&mut self, words: &[&[u8]]) -> Option<i64> {
        self.take(|token| match token {
            Token::Enum(value) | Token::Int(value) => Some(value),
            Token::Word(word) => words.iter().position(|one| *one == word).map(|at| at as i64),
            _ => None,
        })
    }

    pub fn word(&mut self) -> Option<&'a [u8]> {
        self.take(|token| match token {
            Token::Word(word) => Some(word),
            _ => None,
        })
    }

    pub fn text(&mut self) -> Option<&'a [u8]> {
        self.take(|token| match token {
            Token::Text(text) => Some(text),
            _ => None,
        })
    }

    pub fn is(&mut self, wanted: Token) -> bool {
        self.take(|token| (token == wanted).then_some(())).is_some()
    }

    /// Goes to the end of the scope this is in, or stops before the end of the
    /// record.
    pub fn leave(&mut self) -> Option<()> {
        let mut depth = 0;
        loop {
            match self.peek()? {
                Token::End => return None,
                Token::Open => depth += 1,
                Token::Close if depth == 0 => return self.next().map(drop),
                Token::Close => depth -= 1,
                _ => {}
            }
            self.next();
        }
    }
}
