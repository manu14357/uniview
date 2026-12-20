//! The streams of a `.doc` file, and where its tables are in them (the FIB).

use super::DAMAGED;
use uniview_cfb::{BinaryKey, CompoundFile};
use uniview_drawing::data::Data;

/// Places of the tables in the list at the end of the FIB.
#[derive(Clone, Copy)]
pub enum Table {
    Styles = 1,
    FootnoteRefs = 2,
    FootnoteTexts = 3,
    Sections = 6,
    Headers = 11,
    RunPages = 12,
    ParagraphPages = 13,
    Fonts = 15,
    Fields = 16,
    HeaderFields = 17,
    FootnoteFields = 18,
    BookmarkNames = 21,
    BookmarkStarts = 22,
    Settings = 31,
    Pieces = 33,
    Shapes = 40,
    HeaderShapes = 41,
    EndnoteRefs = 46,
    EndnoteTexts = 47,
    EndnoteFields = 48,
    Drawings = 50,
    TextBoxes = 56,
    BoxFields = 57,
    HeaderTextBoxes = 58,
    HeaderBoxFields = 59,
    ListDefinitions = 73,
    Lists = 74,
}

pub struct Streams {
    pub main: Vec<u8>,
    pub tables: Vec<u8>,
    /// Pictures and large sets of properties.
    pub data: Vec<u8>,
}

impl Streams {
    /// Word changes the key of its protection that often.
    pub const BLOCK: usize = 512;
    /// The start of the main stream is never encrypted.
    pub const PLAIN: usize = 68;

    pub fn open(file: &CompoundFile<Vec<u8>>, password: Option<&str>) -> Result<Streams, String> {
        let mut main = file.read("WordDocument").map_err(|error| error.to_string())?.into_owned();
        if main.len() < 32 || !matches!(Data(&main).u16(0), 0xA5EC | 0xA5DC | 0xA5DB) {
            return Err(DAMAGED.into());
        }
        let flags = Data(&main).u16(10);
        let name = if flags & 0x200 != 0 { "1Table" } else { "0Table" };
        let read = |name: &str| file.read(name).map(|data| data.into_owned()).unwrap_or_default();
        let (mut tables, mut data) = (read(name), read("Data"));
        if flags & 0x100 != 0 {
            if flags & 0x8000 != 0 || is_old(&main) {
                return Err("[unsupported] This document has a password of an old kind that only Word itself can open. Save it \
                            without the password in Word, and open it again."
                    .into());
            }
            let head = Data(&main).u32(14) as usize;
            let key = BinaryKey::open(Data(&tables).part(0, head), password).map_err(|error| error.to_string())?;
            for (stream, from) in [(&mut main, Self::PLAIN), (&mut tables, head), (&mut data, 0)] {
                let from = from.min(stream.len());
                key.decrypt(from, Self::BLOCK, &mut stream[from..]);
            }
        }
        Ok(Streams { main, tables, data })
    }

    pub fn fib(&self) -> Data<'_> {
        Data(&self.main)
    }

    /// Word 6 and 95, which keep everything in one stream and in another shape.
    pub fn is_old(&self) -> bool {
        is_old(&self.main)
    }

    pub fn table(&self, table: Table) -> Data<'_> {
        let at = 154 + 8 * table as usize;
        // Files of Word 97 have 93 tables, others may have fewer.
        if table as usize >= usize::from(self.fib().u16(152)) {
            return Data(&[]);
        }
        Data(Data(&self.tables).part(self.fib().u32(at) as usize, self.fib().u32(at + 4) as usize))
    }

    /// Where the definitions of list levels start, which stand behind their table.
    pub fn after(&self, table: Table) -> Data<'_> {
        let at = 154 + 8 * table as usize;
        let end = (self.fib().u32(at) as usize).saturating_add(self.fib().u32(at + 4) as usize);
        Data(Data(&self.tables).part(end, usize::MAX))
    }

    /// Lengths of the parts of the text, in their order.
    pub fn lengths(&self) -> Lengths {
        let length = |at: usize| self.fib().u32(at).min(i32::MAX as u32) as usize;
        Lengths {
            body: length(76),
            footnotes: length(80),
            headers: length(84),
            macros: length(88),
            comments: length(92),
            endnotes: length(96),
            text_boxes: length(100),
        }
    }
}

fn is_old(main: &[u8]) -> bool {
    Data(main).u16(2) < 0x6A
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Lengths {
    pub body: usize,
    pub footnotes: usize,
    pub headers: usize,
    macros: usize,
    comments: usize,
    pub endnotes: usize,
    pub text_boxes: usize,
}

impl Lengths {
    pub fn headers_start(&self) -> usize {
        self.body + self.footnotes
    }

    pub fn endnotes_start(&self) -> usize {
        self.headers_start() + self.headers + self.macros + self.comments
    }

    pub fn text_boxes_start(&self) -> usize {
        self.endnotes_start() + self.endnotes
    }

    pub fn header_text_boxes_start(&self) -> usize {
        self.text_boxes_start() + self.text_boxes
    }
}

/// A table of positions, each with some data of `size` bytes (a "PLC").
#[derive(Clone, Copy)]
pub struct Plc<'a> {
    data: Data<'a>,
    size: usize,
    count: usize,
}

impl<'a> Plc<'a> {
    pub fn new(data: Data<'a>, size: usize) -> Self {
        Plc { data, size, count: data.len().saturating_sub(4) / (4 + size) }
    }

    pub fn len(&self) -> usize {
        self.count
    }

    /// Position `i`, of which there is one more than there are items.
    pub fn at(&self, i: usize) -> usize {
        self.data.u32(4 * i) as usize
    }

    pub fn item(&self, i: usize) -> Data<'a> {
        Data(self.data.part(4 * (self.count + 1) + self.size * i, self.size))
    }

    /// The item that stands at this position.
    pub fn search(&self, position: usize) -> Option<usize> {
        let (mut from, mut to) = (0, self.count);
        while from < to {
            let middle = (from + to) / 2;
            if self.at(middle) < position {
                from = middle + 1;
            } else {
                to = middle;
            }
        }
        (from < self.count && self.at(from) == position).then_some(from)
    }

    /// From this item to the next.
    pub fn range(&self, i: usize) -> Option<(usize, usize)> {
        (i < self.count).then(|| (self.at(i), self.at(i + 1))).filter(|(from, to)| from <= to)
    }
}
