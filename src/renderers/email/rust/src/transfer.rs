//! How mail carries bytes as text: base64, quoted-printable and uuencode.

use uniview_cfb::text::base64_value;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Encoding {
    Plain,
    Base64,
    QuotedPrintable,
    Uuencode,
}

impl Encoding {
    /// From a `Content-Transfer-Encoding` header.
    pub fn named(name: &str) -> Encoding {
        match name.trim().to_ascii_lowercase().as_str() {
            "base64" | "base-64" => Encoding::Base64,
            "quoted-printable" | "quotedprintable" | "quoted printable" => Encoding::QuotedPrintable,
            "x-uuencode" | "x-uue" | "uuencode" | "x-uu" => Encoding::Uuencode,
            _ => Encoding::Plain,
        }
    }

    pub fn decode(self, data: &[u8]) -> Vec<u8> {
        match self {
            Encoding::Plain => data.to_vec(),
            Encoding::Base64 => decode_base64(data),
            Encoding::QuotedPrintable => decode_quoted_printable(data, false),
            Encoding::Uuencode => find_uuencoded(data, 0).map(|found| found.data).unwrap_or_default(),
        }
    }

    /// Length of the decoded data, without making it.
    pub fn decoded_size(self, data: &[u8]) -> usize {
        match self {
            Encoding::Plain => data.len(),
            Encoding::Base64 => base64_size(data),
            _ => self.decode(data).len(),
        }
    }
}

const NOT_BASE64: u8 = 0xff;
const BASE64: [u8; 256] = {
    let letters = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut table = [NOT_BASE64; 256];
    let mut i = 0;
    while i < 64 {
        table[letters[i] as usize] = i as u8;
        i += 1;
    }
    table
};

fn base64_size(data: &[u8]) -> usize {
    let letters = |piece: &[u8]| piece.iter().filter(|&&byte| BASE64[byte as usize] != NOT_BASE64).count();
    data.split(|&byte| byte == b'=').map(|piece| letters(piece) * 3 / 4).sum()
}

/// Decode base64. What is not a letter of it is skipped, and padding in the
/// middle ends one piece and starts the next, as some programs write it.
pub fn decode_base64(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 4 * 3 + 3);
    let (mut bits, mut held) = (0u32, 0);
    let mut at = 0;
    while at < data.len() {
        // Whole groups, as long as nothing is in their way.
        if held == 0 {
            while let Some(group) = data.get(at..at + 4) {
                let letters = [group[0], group[1], group[2], group[3]].map(|byte| BASE64[byte as usize] as u32);
                if letters.contains(&(NOT_BASE64 as u32)) {
                    break;
                }
                let bits = letters[0] << 18 | letters[1] << 12 | letters[2] << 6 | letters[3];
                out.extend_from_slice(&[(bits >> 16) as u8, (bits >> 8) as u8, bits as u8]);
                at += 4;
            }
        }
        let Some(&byte) = data.get(at) else { break };
        at += 1;
        if byte == b'=' {
            (bits, held) = (0, 0);
            continue;
        }
        let Some(value) = base64_value(byte) else { continue };
        bits = bits << 6 | value as u32;
        held += 6;
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
            bits &= (1 << held) - 1;
        }
    }
    out
}

pub fn encode_base64(data: &[u8], out: &mut String) {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = Vec::with_capacity(data.len().div_ceil(3) * 4);
    let letter = |bits: u32, shift: u32| LETTERS[(bits >> shift & 63) as usize];
    let (groups, rest) = data.as_chunks::<3>();
    for group in groups {
        let bits = (group[0] as u32) << 16 | (group[1] as u32) << 8 | group[2] as u32;
        text.extend_from_slice(&[letter(bits, 18), letter(bits, 12), letter(bits, 6), letter(bits, 0)]);
    }
    if let Some(&first) = rest.first() {
        let bits = (first as u32) << 16 | (rest.get(1).copied().unwrap_or(0) as u32) << 8;
        let third = if rest.len() > 1 { letter(bits, 6) } else { b'=' };
        text.extend_from_slice(&[letter(bits, 18), letter(bits, 12), third, b'=']);
    }
    out.push_str(&String::from_utf8_lossy(&text));
}

/// Decode quoted-printable. In a header, `_` is a space. A lone `=` that
/// starts no code stays as it is.
pub fn decode_quoted_printable(data: &[u8], header: bool) -> Vec<u8> {
    let hex = |at: usize| data.get(at).and_then(|&byte| (byte as char).to_digit(16));
    let mut out = Vec::with_capacity(data.len());
    let mut at = 0;
    while at < data.len() {
        let byte = data[at];
        at += 1;
        match byte {
            b'=' => {
                if let (Some(high), Some(low)) = (hex(at), hex(at + 1)) {
                    out.push((high << 4 | low) as u8);
                    at += 2;
                    continue;
                }
                // At the end of a line, also after blanks: the line goes on.
                let blanks = data[at..].iter().take_while(|&&b| b == b' ' || b == b'\t').count();
                match (data.get(at + blanks), data.get(at + blanks + 1)) {
                    (Some(b'\r'), Some(b'\n')) => at += blanks + 2,
                    (Some(b'\n' | b'\r'), _) => at += blanks + 1,
                    (None, _) => at += blanks,
                    _ => out.push(b'='),
                }
            }
            b'_' if header => out.push(b' '),
            b'\n' => {
                // Blanks at the end of a line were added on the way.
                let carriage_return = out.last() == Some(&b'\r');
                if carriage_return {
                    out.pop();
                }
                while matches!(out.last(), Some(b' ' | b'\t')) {
                    out.pop();
                }
                out.extend_from_slice(if carriage_return { b"\r\n" } else { b"\n" });
            }
            _ => out.push(byte),
        }
    }
    out
}

/// A file inside a text: `begin 644 name`, lines of data, `end`.
pub struct Uuencoded {
    pub name: String,
    pub data: Vec<u8>,
    /// Where it is in the text, with its first and last line.
    pub start: usize,
    pub end: usize,
}

pub fn find_uuencoded(text: &[u8], from: usize) -> Option<Uuencoded> {
    let mut at = from;
    while at < text.len() {
        let (line, next) = line_at(text, at);
        if let Some(found) = uu_header(line).and_then(|name| read_uu(text, at, next, name)) {
            return Some(found);
        }
        at = next;
    }
    None
}

/// The name in `begin 644 name`.
fn uu_header(line: &[u8]) -> Option<String> {
    let rest = line.strip_prefix(b"begin ")?;
    let space = rest.iter().position(|&b| b == b' ')?;
    let (mode, name) = rest.split_at(space);
    let is_mode = (3..=4).contains(&mode.len()) && mode.iter().all(|b| (b'0'..=b'7').contains(b));
    let name = String::from_utf8_lossy(name).trim().to_owned();
    (is_mode && !name.is_empty()).then_some(name)
}

fn read_uu(text: &[u8], start: usize, mut at: usize, name: String) -> Option<Uuencoded> {
    let mut data = Vec::new();
    while at < text.len() {
        let (line, next) = line_at(text, at);
        if line == b"end" {
            return Some(Uuencoded { name, data, start, end: next });
        }
        let value = |byte: u8| byte.wrapping_sub(b' ') & 63;
        if let Some((&count, letters)) = line.split_first() {
            let count = value(count) as usize;
            // A line that is no data: this was text that only began like a file.
            let expected = count.div_ceil(3) * 4;
            if count > 0 && !(expected.saturating_sub(3)..=expected + 2).contains(&letters.len()) {
                return None;
            }
            let before = data.len();
            for group in letters.chunks(4) {
                let bits = (0..4).fold(0u32, |bits, i| bits << 6 | value(group.get(i).copied().unwrap_or(b' ')) as u32);
                data.extend_from_slice(&[(bits >> 16) as u8, (bits >> 8) as u8, bits as u8]);
            }
            data.truncate(before + count);
        }
        at = next;
    }
    None
}

/// The line that starts at `at`, without its end, and where the next one starts.
pub fn line_at(text: &[u8], at: usize) -> (&[u8], usize) {
    let rest = &text[at..];
    let length = rest.iter().position(|&b| b == b'\n').unwrap_or(rest.len());
    let line = &rest[..length];
    let trimmed = line.iter().rposition(|&b| b != b'\r').map_or(0, |last| last + 1);
    (&line[..trimmed], (at + length + 1).min(text.len()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn base64(data: &[u8]) -> String {
        let mut out = String::new();
        encode_base64(data, &mut out);
        out
    }

    #[test]
    fn base64_both_ways() {
        for length in 0..70usize {
            let data: Vec<u8> = (0..length).map(|i| (i * 37) as u8).collect();
            let text = base64(&data);
            assert_eq!(decode_base64(text.as_bytes()), data);
            let wrapped: String = text.as_bytes().chunks(7).map(|c| format!("{}\r\n", String::from_utf8_lossy(c))).collect();
            assert_eq!(decode_base64(wrapped.as_bytes()), data);
            assert_eq!(Encoding::Base64.decoded_size(wrapped.as_bytes()), length);
        }
    }

    #[test]
    fn base64_of_careless_programs() {
        assert_eq!(decode_base64(b"aGk"), b"hi");
        assert_eq!(decode_base64(b"aGk=aGk="), b"hihi");
        assert_eq!(decode_base64(b"a G-k\t=\n!"), b"hi");
        assert_eq!(decode_base64(b""), b"");
        assert_eq!(decode_base64(b"="), b"");
    }

    #[test]
    fn quoted_printable() {
        let decode = |text: &str| String::from_utf8(decode_quoted_printable(text.as_bytes(), false)).unwrap();
        assert_eq!(decode("caf=C3=A9 a=\r\nb=  \nc"), "café abc");
        assert_eq!(decode("1=2 100=% ="), "1=2 100=% ");
        assert_eq!(decode("end  \r\nnext\t\nx"), "end\r\nnext\nx");
        assert_eq!(decode("lower=c3=a9"), "loweré");
        assert_eq!(decode_quoted_printable(b"a_b=5F", true), b"a b_");
    }

    #[test]
    fn uuencode() {
        let text = b"Hello\r\nbegin 644 cat.txt\r\n#0V%T\r\n`\r\nend\r\nBye";
        let found = find_uuencoded(text, 0).unwrap();
        assert_eq!((found.name.as_str(), &found.data[..]), ("cat.txt", &b"Cat"[..]));
        assert_eq!(&text[..found.start], b"Hello\r\n");
        assert_eq!(&text[found.end..], b"Bye");
        assert!(find_uuencoded(b"begin 644 of the story\nand it went on\nend\n", 0).is_none());
        assert!(find_uuencoded(b"begin 644 a\n#0V%T\n", 0).is_none());
    }
}
