//! Writes small `.doc` files for tests.

use super::file::{Streams, Table};
use uniview_cfb::{BinaryKey, Writer};

/// Where the text starts in the main stream, behind the FIB.
const TEXT: usize = 1024;

/// The parts of the text in the order of the file.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Story {
    Body,
    Footnotes,
    Headers,
    Macros,
    Comments,
    Endnotes,
    TextBoxes,
    HeaderTextBoxes,
}

#[derive(Default)]
pub struct Maker {
    text: Vec<u16>,
    /// Where each paragraph ends, its style and changes.
    paragraphs: Vec<(usize, u16, Vec<u8>)>,
    runs: Vec<(usize, Vec<u8>)>,
    tables: Vec<(Table, Vec<u8>)>,
    lengths: [usize; 8],
    sections: Vec<(usize, Vec<u8>)>,
    pub data: Vec<u8>,
    /// Changes of the only piece of the text.
    pub piece: u16,
    /// Letters of one byte.
    pub narrow: bool,
    styles: Vec<Vec<u8>>,
    pub password: Option<&'static str>,
}

/// One change: its number and its value.
pub fn sprm(code: u16, value: &[u8]) -> Vec<u8> {
    [&code.to_le_bytes()[..], value].concat()
}

/// A change whose value says how long it is.
pub fn long(code: u16, value: &[u8]) -> Vec<u8> {
    let length = if code == 0xD608 { (value.len() as u16 + 1).to_le_bytes().to_vec() } else { vec![value.len() as u8] };
    [&code.to_le_bytes()[..], &length, value].concat()
}

pub fn words(numbers: &[i16]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
}

pub fn numbers(numbers: &[i32]) -> Vec<u8> {
    numbers.iter().flat_map(|number| number.to_le_bytes()).collect()
}

/// Positions, then what belongs to each.
pub fn plc(positions: &[usize], items: &[Vec<u8>]) -> Vec<u8> {
    let positions: Vec<i32> = positions.iter().map(|at| *at as i32).collect();
    [numbers(&positions), items.concat()].concat()
}

/// `TDefTable` for cells of these edges, all with thin lines around them.
pub fn cells(edges: &[i16], flags: &[u16]) -> Vec<u8> {
    let mut value = vec![flags.len() as u8];
    value.extend(words(edges));
    for flag in flags {
        value.extend(words(&[*flag as i16, 0]));
        value.extend([4, 1, 1, 0].repeat(4));
    }
    long(0xD608, &value)
}

/// 200 by 200 points with margins of 20, as a section says it.
pub fn small_page() -> Vec<u8> {
    let size = [(0xB01F, 4000), (0xB020, 4000), (0xB021, 400), (0xB022, 400), (0x9023, 400), (0x9024, 400), (0xB017, 100), (0xB018, 100)];
    size.iter().flat_map(|(code, length)| sprm(*code, &words(&[*length]))).collect()
}

impl Maker {
    /// Text with changes of its own.
    pub fn run(&mut self, text: &str, changes: &[u8]) -> &mut Self {
        self.text.extend(text.encode_utf16());
        self.runs.push((self.text.len(), changes.to_vec()));
        self
    }

    /// The mark that ends a paragraph, cell or row.
    pub fn mark(&mut self, mark: char, style: u16, changes: &[u8]) -> &mut Self {
        self.text.push(mark as u16);
        self.runs.push((self.text.len(), Vec::new()));
        self.paragraphs.push((self.text.len(), style, changes.to_vec()));
        self
    }

    pub fn p(&mut self, text: &str) -> &mut Self {
        self.run(text, &[]).mark('\r', 0, &[])
    }

    /// A cell of a table that is not inside another one.
    pub fn cell(&mut self, text: &str) -> &mut Self {
        self.run(text, &[]).mark('\u{7}', 0, &sprm(0x2416, &[1]))
    }

    pub fn row(&mut self, changes: &[u8]) -> &mut Self {
        self.mark('\u{7}', 0, &[sprm(0x2416, &[1]), sprm(0x2417, &[1]), changes.to_vec()].concat())
    }

    /// The section ends here. Its last paragraph must have its mark already,
    /// or the mark is that of the section.
    pub fn section(&mut self, changes: &[u8]) -> &mut Self {
        self.sections.push((self.text.len(), changes.to_vec()));
        self
    }

    /// Everything since the last part belongs to this one.
    pub fn end(&mut self, story: Story) -> &mut Self {
        let before: usize = self.lengths.iter().sum();
        self.lengths[story as usize] = self.text.len() - before;
        self
    }

    pub fn at(&self) -> usize {
        self.text.len()
    }

    pub fn table(&mut self, table: Table, data: Vec<u8>) -> &mut Self {
        self.tables.push((table, data));
        self
    }

    /// The next style: 1 for paragraphs, 2 for text.
    pub fn style(&mut self, kind: u16, based_on: u16, para: &[u8], run: &[u8]) -> &mut Self {
        let part = |data: &[u8]| {
            let mut part = [&(data.len() as u16).to_le_bytes()[..], data].concat();
            part.resize(part.len().next_multiple_of(2), 0);
            part
        };
        let number = self.styles.len() as u16;
        let mut style = words(&[0, (kind | based_on << 4) as i16, 2, 0, 0]);
        style.extend(words(&[1, i16::from(b'S'), 0]));
        if kind == 1 {
            style.extend(part(&[&number.to_le_bytes()[..], para].concat()));
        }
        style.extend(part(run));
        self.styles.push(part(&style));
        self
    }

    pub fn finish(&mut self) -> Vec<u8> {
        if self.lengths[0] == 0 {
            self.end(Story::Body);
        }
        if self.sections.is_empty() {
            self.sections.push((self.lengths[0], small_page()));
        }
        let mut main = vec![0u8; TEXT];
        let width = if self.narrow { 1 } else { 2 };
        for unit in &self.text {
            main.extend(&unit.to_le_bytes()[..width]);
        }
        let place = |at: usize| TEXT + at * width;

        // Every page of properties has one stretch.
        let mut pages = |stretches: Vec<(usize, Vec<u8>)>, size: usize| {
            let mut starts = vec![TEXT];
            let mut items = Vec::new();
            for (to, props) in stretches {
                main.resize(main.len().next_multiple_of(512), 0);
                items.push(numbers(&[main.len() as i32 / 512]));
                let mut page = [0u8; 512];
                page[..8].copy_from_slice(&numbers(&[starts[starts.len() - 1] as i32, place(to) as i32]));
                let at = (510 - props.len()) & !1;
                page[8] = if size == 1 && props.len() == 1 { 0 } else { (at / 2) as u8 };
                page[at..at + props.len()].copy_from_slice(&props);
                page[511] = 1;
                main.extend(page);
                starts.push(place(to));
            }
            plc(&starts, &items)
        };
        let runs = self.runs.iter().map(|(to, changes)| (*to, [&[changes.len() as u8][..], changes].concat())).collect();
        let runs = pages(runs, 1);
        let paragraph = |(to, style, changes): &(usize, u16, Vec<u8>)| {
            let mut props = [&[0, 0][..], &style.to_le_bytes(), changes].concat();
            props.resize(props.len().next_multiple_of(2), 0);
            props[1] = (props.len() / 2 - 1) as u8;
            (*to, props)
        };
        let paragraphs = pages(self.paragraphs.iter().map(paragraph).collect(), 13);

        let mut sections = Vec::new();
        for (_, changes) in &self.sections {
            let at = main.len() as i32;
            sections.push([&[0, 0][..], &at.to_le_bytes(), &[0; 6]].concat());
            main.extend((changes.len() as u16).to_le_bytes());
            main.extend(changes);
        }
        let ends: Vec<usize> = [0].into_iter().chain(self.sections.iter().map(|(at, _)| *at)).collect();

        let offset = if self.narrow { TEXT as u32 * 2 | 0x4000_0000 } else { TEXT as u32 };
        let piece = [&[0, 0][..], &offset.to_le_bytes(), &self.piece.to_le_bytes()].concat();
        let pieces = plc(&[0, self.text.len()], &[piece]);
        let pieces = [&[2][..], &(pieces.len() as u32).to_le_bytes(), &pieces].concat();

        let mut head = words(&[self.styles.len() as i16, 10, 0, 0, 0, 0, 0, 0, 0]);
        head.resize(18, 0);
        let styles = [words(&[18]), head, self.styles.concat()].concat();

        let mut tables = match self.password {
            // For the password "secret".
            Some(_) => HEADER.to_vec(),
            None => Vec::new(),
        };
        main[0..4].copy_from_slice(&[0xEC, 0xA5, 0xC1, 0]);
        main[11] = 2 | u8::from(self.password.is_some());
        main[14..18].copy_from_slice(&(tables.len() as u32).to_le_bytes());
        for (i, length) in self.lengths.iter().enumerate() {
            main[76 + 4 * i..80 + 4 * i].copy_from_slice(&(*length as u32).to_le_bytes());
        }
        main[152] = 93;
        let usual = [
            (Table::RunPages, runs),
            (Table::ParagraphPages, paragraphs),
            (Table::Sections, plc(&ends, &sections)),
            (Table::Pieces, pieces),
            (Table::Styles, styles),
        ];
        for (table, data) in usual.iter().chain(&self.tables) {
            let at = 154 + 8 * *table as usize;
            main[at..at + 8].copy_from_slice(&numbers(&[tables.len() as i32, data.len() as i32]));
            tables.extend(data);
        }
        if let Some(password) = self.password {
            let key = BinaryKey::open(&HEADER, Some(password)).unwrap();
            key.decrypt(Streams::PLAIN, Streams::BLOCK, &mut main[Streams::PLAIN..]);
            key.decrypt(HEADER.len(), Streams::BLOCK, &mut tables[HEADER.len()..]);
            key.decrypt(0, Streams::BLOCK, &mut self.data);
        }
        Writer::new().stream("WordDocument", &main).stream("1Table", &tables).stream("Data", &self.data).finish()
    }
}

const HEADER: [u8; 52] = [
    1, 0, 1, 0, 1, 8, 15, 22, 29, 36, 43, 50, 57, 64, 71, 78, 85, 92, 99, 106, 233, 55, 177, 150, 119, 164, 83, 149, 117, 20, 25,
    201, 17, 246, 236, 204, 129, 162, 222, 250, 176, 102, 141, 68, 4, 204, 211, 29, 51, 142, 180, 1,
];
