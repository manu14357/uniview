//! Comma, semicolon or tab separated text. Only the place where each row
//! starts is kept; the cells of a row are read when they are shown, so a file
//! of millions of rows takes little more memory than its bytes.

use std::borrow::Cow;

/// Rows looked at to guess the delimiter and the column widths.
const SAMPLE_ROWS: usize = 50;

/// Bytes looked at to guess the encoding.
const SAMPLE_BYTES: usize = 256 * 1024;

/// Excel has no more columns than this; a row in a broken file may.
pub const MAX_COLS: usize = 16_384;

#[derive(Debug)]
pub struct Csv {
    data: Vec<u8>,
    /// Decode as Windows-1252: some bytes are not UTF-8.
    legacy: bool,
    pub delimiter: u8,
    /// Where each row starts.
    rows: Vec<u32>,
    /// Where the next row starts, as far as the rows have been found.
    at: usize,
    pub cols: usize,
}

/// One cell: its raw bytes, and whether they were in quotes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field<'a> {
    raw: &'a [u8],
    quoted: bool,
    /// What stands between the closing quote and the delimiter; it is shown as well.
    rest: &'a [u8],
    legacy: bool,
    decimal_comma: bool,
}

impl<'a> Field<'a> {
    pub fn text(&self) -> Cow<'a, str> {
        let mut text = decode(self.raw, self.legacy);
        if self.quoted && text.contains("\"\"") {
            text = Cow::Owned(text.replace("\"\"", "\""));
        }
        if !self.rest.is_empty() {
            text.to_mut().push_str(&decode(self.rest, self.legacy));
        }
        match written_as_text(&text).map(str::to_string) {
            Some(inside) => Cow::Owned(inside),
            None => text,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.raw.is_empty() && self.rest.is_empty()
    }

    /// The cell holds a number, a percentage or an amount with thousands.
    pub fn is_number(&self) -> bool {
        self.rest.is_empty() && (looks_numeric(self.raw) || self.decimal_comma && has_decimal_comma(self.raw))
    }
}

/// The text of `="00123"`, which programs write so that Excel leaves it as it is.
fn written_as_text(text: &str) -> Option<&str> {
    let inside = text.strip_prefix("=\"")?.strip_suffix('"')?;
    (!inside.contains('"')).then_some(inside)
}

/// A number like `-1.234,56`, as it is written where `;` separates the cells.
fn has_decimal_comma(raw: &[u8]) -> bool {
    let swap = |b: &u8| match b {
        b',' => b'.',
        b'.' => b',',
        b => *b,
    };
    raw.len() < 64 && looks_numeric(&raw.iter().map(swap).collect::<Vec<u8>>())
}

/// `[-+]? digits with optional thousands groups, a fraction, an exponent or %`.
pub fn looks_numeric(raw: &[u8]) -> bool {
    let s = raw.trim_ascii();
    let s = s.strip_prefix(b"-").or_else(|| s.strip_prefix(b"+")).unwrap_or(s);
    let s = s.strip_suffix(b"%").unwrap_or(s);
    let digits = |s: &[u8]| s.iter().take_while(|b| b.is_ascii_digit()).count();
    let mut n = digits(s);
    let mut rest = &s[n..];
    if (1..=3).contains(&n) {
        while rest.first() == Some(&b',') && digits(&rest[1..]) == 3 {
            rest = &rest[4..];
        }
    }
    if let Some(part) = rest.strip_prefix(b".") {
        let m = digits(part);
        n += m;
        rest = &part[m..];
    }
    if n == 0 {
        return false;
    }
    if let Some(e) = rest.strip_prefix(b"e").or_else(|| rest.strip_prefix(b"E")) {
        let e = e.strip_prefix(b"-").or_else(|| e.strip_prefix(b"+")).unwrap_or(e);
        let m = digits(e);
        return m > 0 && m == e.len();
    }
    rest.is_empty()
}

/// The characters of Windows-1252 from 0x80 to 0x9F.
const WINDOWS_1252: [char; 32] = [
    '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”',
    '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
];

pub fn windows_1252(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| if (0x80..0xA0).contains(&b) { WINDOWS_1252[b as usize - 0x80] } else { b as char }).collect()
}

fn decode(raw: &[u8], legacy: bool) -> Cow<'_, str> {
    if !legacy {
        if let Ok(s) = std::str::from_utf8(raw) {
            return Cow::Borrowed(s);
        }
    }
    Cow::Owned(windows_1252(raw))
}

/// UTF-16 to UTF-8.
fn from_utf16(bytes: &[u8], big_endian: bool) -> Vec<u8> {
    let units = bytes.chunks_exact(2).map(|b| if big_endian { u16::from_be_bytes([b[0], b[1]]) } else { u16::from_le_bytes([b[0], b[1]]) });
    let mut out = String::with_capacity(bytes.len() / 2);
    out.extend(char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)));
    out.into_bytes()
}

/// Text without a mark at its start is UTF-16 when every other byte is zero.
fn utf16_without_mark(data: &[u8]) -> Option<bool> {
    let sample = &data[..data.len().min(512) & !1];
    if sample.len() < 4 {
        return None;
    }
    let zeros = |odd: usize| sample.iter().skip(odd).step_by(2).filter(|&&b| b == 0).count();
    let (even, odd) = (zeros(0), zeros(1));
    let most = sample.len() / 2 * 7 / 10;
    if odd > most && even == 0 {
        Some(false)
    } else if even > most && odd == 0 {
        Some(true)
    } else {
        None
    }
}

fn is_utf8(data: &[u8]) -> bool {
    let sample = &data[..data.len().min(SAMPLE_BYTES)];
    match std::str::from_utf8(sample) {
        Ok(_) => true,
        // The sample may end in the middle of a character.
        Err(e) => e.error_len().is_none() && sample.len() < data.len(),
    }
}

impl Csv {
    /// `delimiter`: what the kind of file says, such as a tab; guessed when not given.
    pub fn new(data: Vec<u8>, delimiter: Option<u8>) -> Csv {
        let mut start = 0;
        let data = match data.as_slice() {
            [0xEF, 0xBB, 0xBF, ..] => {
                start = 3;
                data
            }
            [0xFF, 0xFE, rest @ ..] => from_utf16(rest, false),
            [0xFE, 0xFF, rest @ ..] => from_utf16(rest, true),
            _ => match utf16_without_mark(&data) {
                Some(big_endian) => from_utf16(&data, big_endian),
                None => data,
            },
        };
        let legacy = !is_utf8(&data[start..]);
        let mut named = None;
        // Excel writes and reads a first line "sep=;" that is not a row.
        let first = data[start..].split(|&b| b == b'\n').next().unwrap_or(&[]);
        if let [b's' | b'S', b'e' | b'E', b'p' | b'P', b'=', d] = first.strip_suffix(b"\r").unwrap_or(first) {
            named = Some(*d);
            start = (start + first.len() + 1).min(data.len());
        }
        let delimiter = named.or(delimiter).unwrap_or_else(|| guess_delimiter(&data[start..]));
        Csv { data, legacy, delimiter, rows: Vec::new(), at: start, cols: 0 }
    }

    /// Find up to `count` more rows. True when there are no more.
    pub fn read(&mut self, count: usize) -> bool {
        for _ in 0..count {
            if self.at >= self.data.len() || self.at > u32::MAX as usize {
                return true;
            }
            self.rows.push(self.at as u32);
            let (end, cols) = row_end(&self.data, self.at, self.delimiter);
            self.cols = self.cols.max(cols.min(MAX_COLS));
            self.at = end;
        }
        self.at >= self.data.len()
    }

    pub fn row_count(&self) -> usize {
        self.rows.len()
    }

    /// About how many rows the file has, judged by those found so far.
    pub fn expected_rows(&self) -> usize {
        let read = self.at.max(1);
        (self.rows.len() as f64 * self.data.len() as f64 / read as f64) as usize
    }

    /// The cells of a row.
    pub fn row(&self, row: usize) -> Fields<'_> {
        let at = self.rows.get(row).map_or(self.data.len(), |&at| at as usize);
        Fields { csv: self, at, done: at >= self.data.len() }
    }

    /// Characters of the longest text in each column, in the first rows.
    pub fn widths(&self) -> Vec<usize> {
        let mut widths = Vec::new();
        for row in 0..self.rows.len().min(SAMPLE_ROWS * 4) {
            for (col, field) in self.row(row).enumerate().take(MAX_COLS) {
                if widths.len() <= col {
                    widths.resize(col + 1, 0);
                }
                let longest = field.text().lines().map(|l| l.chars().count()).max().unwrap_or(0);
                widths[col] = widths[col].max(longest);
            }
        }
        widths
    }
}

pub struct Fields<'a> {
    csv: &'a Csv,
    at: usize,
    done: bool,
}

impl<'a> Iterator for Fields<'a> {
    type Item = Field<'a>;

    fn next(&mut self) -> Option<Field<'a>> {
        if self.done {
            return None;
        }
        let csv = self.csv;
        let cell = scan(&csv.data, self.at, csv.delimiter);
        self.done = csv.data.get(cell.end) != Some(&csv.delimiter);
        self.at = cell.end + 1;
        let rest = if cell.quoted { &csv.data[cell.to + 1..cell.end] } else { &[] };
        Some(Field {
            raw: &csv.data[cell.from..cell.to],
            quoted: cell.quoted,
            rest,
            legacy: csv.legacy,
            decimal_comma: csv.delimiter == b';',
        })
    }
}

/// Where a cell's text is, and the delimiter or line end behind it.
struct Scanned {
    from: usize,
    to: usize,
    quoted: bool,
    end: usize,
}

fn scan(data: &[u8], at: usize, delimiter: u8) -> Scanned {
    let plain_end = |from: usize| {
        let rest = data.get(from..).unwrap_or(&[]);
        from + rest.iter().position(|&b| b == delimiter || b == b'\n' || b == b'\r').unwrap_or(rest.len())
    };
    if data.get(at) == Some(&b'"') {
        let mut i = at + 1;
        while let Some(quote) = data[i..].iter().position(|&b| b == b'"') {
            i += quote;
            if data.get(i + 1) == Some(&b'"') {
                i += 2;
                continue;
            }
            return Scanned { from: at + 1, to: i, quoted: true, end: plain_end(i + 1) };
        }
        // Never closed: an ordinary character, not a cell that swallows the rest of the file.
    }
    let end = plain_end(at);
    Scanned { from: at, to: end, quoted: false, end }
}

/// Where the row after the one at `at` starts, and how many cells the row has.
fn row_end(data: &[u8], mut at: usize, delimiter: u8) -> (usize, usize) {
    let mut cols = 0;
    loop {
        cols += 1;
        let end = scan(data, at, delimiter).end;
        match data.get(end) {
            Some(&b) if b == delimiter => at = end + 1,
            Some(b'\r') if data.get(end + 1) == Some(&b'\n') => return (end + 2, cols),
            Some(_) => return (end + 1, cols),
            None => return (data.len(), cols),
        }
    }
}

/// Whether the first rows are like `1,5;2,25`: every comma is inside of a number between semicolons.
fn has_only_decimal_commas(data: &[u8]) -> bool {
    let (mut at, mut rows) = (0, 0);
    while at < data.len() && rows < SAMPLE_ROWS {
        let (end, cols) = row_end(data, at, b';');
        let mut cells = data[at..end].trim_ascii_end().split(|b| *b == b';');
        if end - at > 2 && (cols < 2 || !cells.all(|cell| !cell.contains(&b',') || has_decimal_comma(cell))) {
            return false;
        }
        at = end;
        rows += 1;
    }
    rows > 0
}

/// The delimiter that splits the first rows into the same number of cells most often.
fn guess_delimiter(data: &[u8]) -> u8 {
    let score = |delimiter: u8| {
        let (mut at, mut counts) = (0, Vec::new());
        while at < data.len() && counts.len() < SAMPLE_ROWS {
            let (end, cols) = row_end(data, at, delimiter);
            if end - at > 2 {
                counts.push(cols); // not an empty line
            }
            at = end;
        }
        let usual = counts.iter().copied().max_by_key(|c| counts.iter().filter(|x| *x == c).count()).unwrap_or(1);
        let same = counts.iter().filter(|&&c| c == usual).count();
        if usual < 2 {
            return (0, counts.iter().copied().max().unwrap_or(1));
        }
        (same * 100 / counts.len().max(1), usual)
    };
    if has_only_decimal_commas(data) {
        return b';';
    }
    // The first of equals wins, so the usual one comes first.
    let mut best = (b',', score(b','));
    for delimiter in [b';', b'\t', b'|'] {
        let found = score(delimiter);
        if found.1 > 1 && found > best.1 {
            best = (delimiter, found);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(data: &[u8], delimiter: Option<u8>) -> Vec<Vec<String>> {
        let mut csv = Csv::new(data.to_vec(), delimiter);
        while !csv.read(3) {}
        (0..csv.row_count()).map(|r| csv.row(r).map(|f| f.text().into_owned()).collect()).collect()
    }

    #[test]
    fn rows_and_quotes() {
        assert_eq!(read(b"a,b\r\n1,\"x, \"\"y\"\"\"\r\n", None), [["a", "b"], ["1", "x, \"y\""]]);
        assert_eq!(read(b"a,\"two\nlines\"\nb,c", None), [["a", "two\nlines"], ["b", "c"]]);
        assert_eq!(read(b"a\rb\rc", None), [["a"], ["b"], ["c"]]);
        assert_eq!(read(b"a,,\n\n,b", None), [vec!["a", "", ""], vec![""], vec!["", "b"]]);
        assert_eq!(read(b"5\" pipe,x\n", None), [["5\" pipe", "x"]]);
        assert_eq!(read(b"\"\",\"a\"z,b", None), [["", "az", "b"]]);
        assert_eq!(read(b"\"Ann\" Lee \"x\",b", None), [["Ann Lee \"x\"", "b"]]);
        assert!(read(b"", None).is_empty());
    }

    #[test]
    fn an_open_quote_does_not_swallow_the_file() {
        assert_eq!(read(b"a,\"b\nc,d\n", None), [["a", "\"b"], ["c", "d"]]);
    }

    #[test]
    fn delimiters() {
        assert_eq!(Csv::new(b"a;b;c\n1,5;2;3\n".to_vec(), None).delimiter, b';');
        assert_eq!(Csv::new(b"a\tb\n1\t2\n".to_vec(), None).delimiter, b'\t');
        assert_eq!(Csv::new(b"a|b\n1|2\n".to_vec(), None).delimiter, b'|');
        assert_eq!(Csv::new(b"just text\n".to_vec(), None).delimiter, b',');
        assert_eq!(Csv::new(b"\"a;b\",c\n\"d;e\",f\n".to_vec(), None).delimiter, b',');
        assert_eq!(Csv::new(b"1,5;2,5;3,5\n1,0;2,0;3,0\n".to_vec(), None).delimiter, b';');
        assert_eq!(Csv::new(b"1,a;b,2\n1,c;d,2\n".to_vec(), None).delimiter, b',');
        assert_eq!(read(b"sep=;\r\na;b,c\n", None), [["a", "b,c"]]);
    }

    #[test]
    fn encodings() {
        let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        let expected = [["é", "日本"]];
        assert_eq!(read("\u{feff}é,日本".as_bytes(), None), expected);
        assert_eq!(read(&[vec![0xFF, 0xFE], utf16("é,日本")].concat(), None), expected);
        let big: Vec<u8> = "\u{feff}é,日本".encode_utf16().flat_map(u16::to_be_bytes).collect();
        assert_eq!(read(&big, None), expected);
        assert_eq!(read(&utf16("a,b\nc,d\n"), None), [["a", "b"], ["c", "d"]]);
        assert_eq!(read(b"caf\xe9,\x80 5", None), [["café", "€ 5"]]);
    }

    #[test]
    fn one_wrong_byte_far_into_the_file() {
        let mut data = "é,x\n".repeat(100_000).into_bytes();
        data.extend(b"caf\xe9,y\n");
        let mut csv = Csv::new(data, None);
        while !csv.read(10_000) {}
        assert_eq!(csv.row(0).next().unwrap().text(), "é");
        assert_eq!(csv.row(100_000).next().unwrap().text(), "café");
    }

    #[test]
    fn numbers_are_recognised() {
        for s in ["1", "-1.5", "+3", "1,234,567.8", "12%", ".5", "1e5", " 7 ", "2.5E-3", "1234"] {
            assert!(looks_numeric(s.as_bytes()), "{s}");
        }
        for s in ["", "-", "a1", "1-2", "1,23", "12:30", "1.2.3", "%", "e5", "1e", "0x10", "."] {
            assert!(!looks_numeric(s.as_bytes()), "{s}");
        }
    }

    #[test]
    fn numbers_with_a_decimal_comma() {
        let numbers = |data: &[u8]| {
            let mut csv = Csv::new(data.to_vec(), None);
            csv.read(1);
            csv.row(0).map(|field| field.is_number()).collect::<Vec<_>>()
        };
        assert_eq!(numbers(b"1,5;-1.234,56;12,5%;1.5;1.2.3;a"), [true, true, true, true, false, false]);
        assert_eq!(numbers(b"1,5\t2\t3"), [false, true, true]);
        assert_eq!(numbers(b"\"5\" pipe,5"), [false, true]);
    }

    #[test]
    fn digits_that_are_written_as_text() {
        assert_eq!(read(b"=\"00123\",\"=\"\"007\"\"\",=1+2,=\"\",=\"a\"&\"b\",=\"", None), [["00123", "007", "=1+2", "", "=\"a\"&\"b\"", "=\""]]);
    }

    #[test]
    fn wide_rows_are_cut() {
        let mut csv = Csv::new(vec![b','; 50_000], None);
        assert!(csv.read(10));
        assert_eq!(csv.cols, MAX_COLS);
        assert_eq!(csv.widths().len(), MAX_COLS);
    }
}
