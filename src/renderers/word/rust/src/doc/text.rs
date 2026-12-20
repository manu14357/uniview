//! The characters of a document, which a saved file may keep in many pieces.

use super::file::{Plc, Streams, Table};
use std::collections::HashMap;
use std::rc::Rc;
use uniview_cfb::text::{decode_code_page, decode_windows_1252};
use uniview_drawing::data::Data;

pub struct Piece {
    /// Positions in the text.
    pub from: usize,
    pub to: usize,
    /// Where its bytes are in the main stream.
    offset: usize,
    /// Bytes of a character.
    width: usize,
    /// Changes to the properties of all of it.
    pub changes: Rc<[u8]>,
}

impl Piece {
    pub fn offset_of(&self, at: usize) -> usize {
        self.offset + (at - self.from) * self.width
    }

    /// The position in the text of a place in the stream, not before `at`.
    pub fn position_of(&self, offset: usize, at: usize) -> usize {
        (self.from + offset.saturating_sub(self.offset).div_ceil(self.width)).clamp(at, self.to)
    }
}

pub struct Text {
    /// UTF-16, whose units positions count.
    pub units: Vec<u16>,
    pub pieces: Vec<Piece>,
}

impl Text {
    pub fn read(streams: &Streams) -> Text {
        let mut text = Text { units: Vec::new(), pieces: Vec::new() };
        let mut changes: Vec<Rc<[u8]>> = Vec::new();
        let data = streams.table(Table::Pieces);
        let mut at = 0;
        // Sets of changes come first, then the one table.
        while data.u8(at) == 1 {
            let length = usize::from(data.u16(at + 1));
            changes.push(data.part(at + 3, length).into());
            at += 3 + length;
        }
        if data.u8(at) != 2 {
            return text;
        }
        let table = Plc::new(Data(data.part(at + 5, data.u32(at + 1) as usize)), 8);
        let letters = windows_1252();
        let main = Data(&streams.main);
        for i in 0..table.len() {
            let Some((from, to)) = table.range(i) else { break };
            let (place, change) = (table.item(i).u32(2), table.item(i).u16(6));
            let narrow = place & 0x4000_0000 != 0;
            let place = (place & 0x3FFF_FFFF) as usize;
            let (offset, width) = if narrow { (place / 2, 1) } else { (place, 2) };
            // No more than the file has, whatever it says about its length.
            let bytes = main.part(offset, (to - from).saturating_mul(width));
            if from != text.units.len() || bytes.is_empty() || text.units.len() > main.len() {
                break;
            }
            if narrow {
                text.units.extend(bytes.iter().map(|byte| letters[usize::from(*byte)]));
            } else {
                text.units.extend(bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])));
            }
            let changes = if change & 1 != 0 {
                changes.get(usize::from(change >> 1)).cloned().unwrap_or_default()
            } else {
                super::sprm::short(change).map(|bytes| Rc::from(&bytes[..])).unwrap_or_default()
            };
            text.pieces.push(Piece { from, to: text.units.len(), offset, width, changes });
        }
        text
    }

    /// The text of Word 6 and 95.
    pub fn read_old(streams: &Streams) -> String {
        let fib = streams.fib();
        let (from, length) = (fib.u32(24) as usize, fib.u32(52).min(i32::MAX as u32) as usize);
        let mut bytes = Vec::new();
        let pieces = Data(fib.part(fib.u32(0x160) as usize, fib.u32(0x164) as usize));
        let mut at = 0;
        while pieces.u8(at) == 1 {
            at += 3 + usize::from(pieces.u16(at + 1));
        }
        if fib.u16(10) & 4 != 0 && pieces.u8(at) == 2 {
            let table = Plc::new(Data(pieces.part(at + 5, pieces.u32(at + 1) as usize)), 8);
            for i in 0..table.len() {
                let Some((from, to)) = table.range(i) else { break };
                if bytes.len() > fib.len() {
                    break;
                }
                bytes.extend_from_slice(fib.part(table.item(i).u32(2) as usize, to - from));
            }
            bytes.truncate(length);
        } else {
            bytes.extend_from_slice(fib.part(from, length));
        }
        decode_code_page(&bytes, code_page(fib.u16(6)))
    }

    pub fn piece(&self, at: usize) -> Option<usize> {
        let found = self.pieces.partition_point(|piece| piece.to <= at);
        self.pieces.get(found).filter(|piece| piece.from <= at).map(|_| found)
    }

}

/// Which letters the bytes of an old file are, by its language.
fn code_page(language: u16) -> u16 {
    match language {
        0x0404 | 0x0C04 => 950,
        0x0804 | 0x1004 => 936,
        _ => match language & 0x3FF {
            0x11 => 932,
            0x12 => 949,
            0x05 | 0x0E | 0x15 | 0x18 | 0x1A | 0x1B | 0x24 => 1250,
            0x02 | 0x19 | 0x22 | 0x23 | 0x2F => 1251,
            0x08 => 1253,
            0x1F => 1254,
            0x0D => 1255,
            0x01 | 0x20 | 0x29 => 1256,
            0x25..=0x27 => 1257,
            0x1E => 874,
            _ => 1252,
        },
    }
}

/// What every byte of a compressed piece stands for.
fn windows_1252() -> [u16; 256] {
    std::array::from_fn(|byte| {
        let text = decode_windows_1252(&[byte as u8]);
        text.encode_utf16().next().unwrap_or(0xFFFD)
    })
}

/// Pages of 512 bytes that say which properties a stretch of the main stream has.
pub struct PropertyPages {
    /// Where each page starts to count, and its number.
    pages: Vec<(usize, usize)>,
    of_paragraphs: bool,
    known: std::cell::RefCell<HashMap<usize, Rc<Vec<Stretch>>>>,
}

/// A part of the main stream whose text has the same properties.
#[derive(Clone, Copy, Debug)]
pub struct Stretch {
    pub from: usize,
    pub to: usize,
    /// Where they are in the stream, and how long. Empty: the usual ones.
    pub props: (usize, usize),
}

impl PropertyPages {
    pub fn read(streams: &Streams, table: Table) -> Self {
        let pages = Plc::new(streams.table(table), 4);
        let page = |i: usize| (pages.at(i), (pages.item(i).u32(0) & 0x3F_FFFF) as usize);
        PropertyPages {
            pages: (0..pages.len()).map(page).collect(),
            of_paragraphs: matches!(table, Table::ParagraphPages),
            known: Default::default(),
        }
    }

    pub fn find(&self, main: &[u8], offset: usize) -> Option<Stretch> {
        let i = self.pages.partition_point(|(from, _)| *from <= offset).checked_sub(1)?;
        let number = self.pages[i].1;
        let page = self.known.borrow_mut().entry(number).or_insert_with(|| Rc::new(self.page(main, number))).clone();
        let found = page.partition_point(|stretch| stretch.to <= offset);
        page.get(found).filter(|stretch| stretch.from <= offset).copied()
    }

    fn page(&self, main: &[u8], number: usize) -> Vec<Stretch> {
        let start = number.saturating_mul(512);
        let page = Data(Data(main).part(start, 512));
        let count = usize::from(page.u8(511)).min(127);
        let size = if self.of_paragraphs { 13 } else { 1 };
        let one = |i: usize| {
            let at = 2 * usize::from(page.u8(4 * (count + 1) + size * i));
            let length = usize::from(page.u8(at));
            let props = match (at, self.of_paragraphs) {
                (0, _) => (0, 0),
                // The length counts pairs of bytes, and may stand in the second byte.
                (_, true) if length == 0 => (at + 2, 2 * usize::from(page.u8(at + 1))),
                (_, true) => (at + 1, 2 * length - 1),
                (_, false) => (at + 1, length),
            };
            let length = props.1.min(511usize.saturating_sub(props.0));
            Stretch { from: page.u32(4 * i) as usize, to: page.u32(4 * i + 4) as usize, props: (start + props.0, length) }
        };
        (0..count).map(one).collect()
    }
}
