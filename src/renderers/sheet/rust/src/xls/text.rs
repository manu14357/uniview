//! Texts of `.xls`: Unicode in Excel 97 and later, a code page before.

use uniview_cfb::text::{decode_code_page, decode_utf16_le, decode_windows_1252};

use crate::bytes::Bytes;
use crate::grid::{Run, Strings, NO_XF};

/// How a file writes its texts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Encoding {
    pub biff8: bool,
    pub code_page: u16,
}

impl Encoding {
    /// Characters of one byte each.
    pub fn narrow(&self, bytes: &[u8]) -> String {
        match self.code_page {
            _ if bytes.is_ascii() => bytes.iter().map(|&b| b as char).collect(),
            _ if self.biff8 => bytes.iter().map(|&b| b as char).collect(), // the first 256 of Unicode
            1252 | 0 | 1200 | 32768..=32770 => decode_windows_1252(bytes),
            page => decode_code_page(bytes, page),
        }
    }

    /// A text that begins with its number of characters, in one byte or two.
    pub fn text(&self, b: &mut Bytes, long: bool) -> Option<String> {
        let count = if long { usize::from(b.u16()?) } else { usize::from(b.u8()?) };
        self.characters(b, count)
    }

    /// `count` characters, with the byte before them that says how wide they are.
    pub fn characters(&self, b: &mut Bytes, count: usize) -> Option<String> {
        if !self.biff8 {
            return Some(self.narrow(b.take(count.min(b.0.len()))?));
        }
        if count == 0 && b.is_empty() {
            return Some(String::new());
        }
        let flags = b.u8()?;
        if flags & 8 != 0 {
            b.u16()?;
        }
        if flags & 4 != 0 {
            b.u32()?;
        }
        let length = if flags & 1 != 0 { count * 2 } else { count };
        let bytes = b.take(length.min(b.0.len()))?;
        Some(if flags & 1 != 0 { decode_utf16_le(bytes) } else { self.narrow(bytes) })
    }
}

/// Reads over the borders of records. Characters that go on in the next record
/// begin there with a new byte that says how wide they are.
pub struct Pieces<'a> {
    current: Bytes<'a>,
    rest: std::vec::IntoIter<&'a [u8]>,
}

impl<'a> Pieces<'a> {
    pub fn new(pieces: Vec<&'a [u8]>) -> Pieces<'a> {
        let mut rest = pieces.into_iter();
        Pieces { current: Bytes(rest.next().unwrap_or(&[])), rest }
    }

    fn next_piece(&mut self) -> Option<()> {
        self.current = Bytes(self.rest.next()?);
        Some(())
    }

    fn u8(&mut self) -> Option<u8> {
        while self.current.is_empty() {
            self.next_piece()?;
        }
        self.current.u8()
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes([self.u8()?, self.u8()?]))
    }

    pub fn u32(&mut self) -> Option<u32> {
        Some(u32::from_le_bytes([self.u8()?, self.u8()?, self.u8()?, self.u8()?]))
    }

    fn skip(&mut self, mut count: usize) -> Option<()> {
        while count > 0 {
            if self.current.is_empty() {
                self.next_piece()?;
            }
            let here = count.min(self.current.0.len());
            self.current.take(here);
            count -= here;
        }
        Some(())
    }

    /// Characters into `text`, in UTF-16.
    fn characters(&mut self, mut count: usize, mut wide: bool, text: &mut Vec<u16>) -> Option<()> {
        while count > 0 {
            if self.current.is_empty() {
                self.next_piece()?;
                wide = self.current.u8()? & 1 != 0;
                continue;
            }
            let size = if wide { 2 } else { 1 };
            let here = count.min(self.current.0.len() / size);
            if here == 0 {
                // Half a character: the file is damaged here.
                self.current = Bytes(&[]);
                continue;
            }
            let bytes = self.current.take(here * size)?;
            match wide {
                true => text.extend(bytes.as_chunks().0.iter().map(|&b| u16::from_le_bytes(b))),
                false => text.extend(bytes.iter().map(|&b| u16::from(b))),
            }
            count -= here;
        }
        Some(())
    }

    /// A text with its fonts, put into `table`.
    pub fn rich(&mut self, table: &mut Strings, units: &mut Vec<u16>) -> Option<u32> {
        let count = usize::from(self.u16()?);
        let flags = self.u8()?;
        let runs = if flags & 8 != 0 { usize::from(self.u16()?) } else { 0 };
        let extra = if flags & 4 != 0 { self.u32()? as usize } else { 0 };
        units.clear();
        let read = self.characters(count, flags & 1 != 0, units);
        let text = String::from_utf16_lossy(units);
        let mut fonts = Vec::new();
        if read.is_some() {
            for _ in 0..runs {
                let (Some(at), Some(font)) = (self.u16(), self.u16()) else { break };
                fonts.push((at, font));
            }
            self.skip(extra);
        }
        let number = if fonts.is_empty() { table.push(&text) } else { table.push_rich(&text, runs_of(&text, &fonts)) };
        read.map(|()| number)
    }
}

/// The fonts of a text, which files count in UTF-16 units.
pub fn runs_of(text: &str, fonts: &[(u16, u16)]) -> Vec<Run> {
    let mut runs = Vec::new();
    if fonts.first().is_some_and(|(at, _)| *at > 0) {
        runs.push(Run { start: 0, font: NO_XF });
    }
    let mut places = text.char_indices();
    let (mut units, mut at) = (0usize, 0usize);
    for &(start, font) in fonts {
        while units < usize::from(start) {
            let Some((i, c)) = places.next() else { break };
            units += c.len_utf16();
            at = i + c.len_utf8();
        }
        if at < text.len() {
            runs.push(Run { start: at as u32, font: u32::from(font) });
        }
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_that_changes_its_width_in_the_next_record() {
        // "abcd" whose second half is written with two bytes a character.
        let (first, second) = ([4, 0, 0, b'a', b'b'], [1, b'c', 0, 0xAC, 0x20, 1, 0, 0, b'x']);
        let mut pieces = Pieces::new(vec![&first, &second]);
        let mut table = Strings::default();
        assert_eq!(pieces.rich(&mut table, &mut Vec::new()), Some(0));
        assert_eq!(pieces.rich(&mut table, &mut Vec::new()), Some(1));
        assert_eq!([table.get(0), table.get(1)], ["abc€", "x"]);
        assert_eq!(pieces.rich(&mut table, &mut Vec::new()), None);
    }

    #[test]
    fn fonts_begin_at_characters_not_at_bytes() {
        let runs = runs_of("ä😀b", &[(1, 5), (3, 6), (9, 7)]);
        let run = |start, font| Run { start, font };
        assert_eq!(runs, [run(0, NO_XF), run(2, 5), run(6, 6)]);
    }

    #[test]
    fn old_files_use_a_code_page() {
        let old = Encoding { biff8: false, code_page: 1252 };
        assert_eq!(old.text(&mut Bytes(&[3, b'a', 0x80, 0xE4]), false).as_deref(), Some("a€ä"));
        let new = Encoding { biff8: true, code_page: 1200 };
        assert_eq!(new.text(&mut Bytes(&[2, 0, 1, 0xAC, 0x20, b'x', 0]), true).as_deref(), Some("€x"));
        assert_eq!(new.text(&mut Bytes(&[9, 0, 0, b'x']), true).as_deref(), Some("x"));
    }
}
