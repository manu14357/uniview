//! Workbooks made for the tests, and an easy way to ask about them.
#![allow(dead_code)] // each test file uses some of it

use uniview_opc::testing::zip;
use uniview_sheet::document::Document;
use uniview_sheet::grid::Range;
use uniview_sheet::open::open;
use uniview_text::{FixedWidths, Fonts};

pub const MAIN: &str = "xmlns='http://schemas.openxmlformats.org/spreadsheetml/2006/main' xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships'";

/// The parts of a workbook whose sheets have the given content, the last one hidden.
pub fn parts(sheets: &[String]) -> Vec<(String, String)> {
    let rel = |id: &str, kind: &str, target: &str| {
        format!("<Relationship Id='{id}' Type='http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}' Target='{target}'/>")
    };
    let wrap = |inner: String| format!("<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'>{inner}</Relationships>");
    let mut list = String::new();
    let mut links = rel("s", "styles", "styles.xml") + &rel("t", "sharedStrings", "sharedStrings.xml");
    let mut parts = Vec::new();
    for (i, sheet) in sheets.iter().enumerate() {
        let state = if i > 0 && i + 1 == sheets.len() { " state='hidden'" } else { "" };
        list += &format!("<sheet name='S{i}' sheetId='{}' r:id='r{i}'{state}/>", i + 1);
        links += &rel(&format!("r{i}"), "worksheet", &format!("worksheets/sheet{i}.xml"));
        parts.push((format!("xl/worksheets/sheet{i}.xml"), format!("<worksheet {MAIN}>{sheet}</worksheet>")));
    }
    parts.extend([
        ("[Content_Types].xml".into(), "<Types/>".into()),
        ("_rels/.rels".into(), wrap(rel("w", "officeDocument", "xl/workbook.xml"))),
        ("xl/workbook.xml".into(), format!("<workbook {MAIN}><sheets>{list}</sheets><definedNames><definedName name='Total'>S1!$B$2:$C$3</definedName></definedNames></workbook>")),
        ("xl/_rels/workbook.xml.rels".into(), wrap(links)),
        ("xl/sharedStrings.xml".into(), format!("<sst {MAIN}><si><t>Plain</t></si><si><r><t>Two </t></r><r><rPr><b/><color rgb='FFFF0000'/></rPr><t>looks</t></r></si></sst>")),
        ("xl/styles.xml".into(), format!("<styleSheet {MAIN}><numFmts count='1'><numFmt numFmtId='170' formatCode='#,##0.00;[Red]-#,##0.00'/></numFmts><fonts count='2'><font><sz val='11'/><name val='Calibri'/></font><font><b/><sz val='11'/><name val='Calibri'/></font></fonts><fills count='3'><fill/><fill/><fill><patternFill patternType='solid'><fgColor rgb='FFFFFF00'/></patternFill></fill></fills><borders count='1'><border/></borders><cellXfs count='5'><xf/><xf numFmtId='170' fontId='1' fillId='2'/><xf numFmtId='14'/><xf><alignment wrapText='1'/></xf><xf numFmtId='9'/></cellXfs></styleSheet>")),
    ]);
    parts
}

pub fn pack(parts: &[(String, String)]) -> Vec<u8> {
    let list: Vec<(&str, &str)> = parts.iter().map(|(name, text)| (name.as_str(), text.as_str())).collect();
    zip(&list)
}

pub fn workbook(sheets: &[&str]) -> Vec<u8> {
    let sheets: Vec<String> = sheets.iter().map(|s| s.to_string()).collect();
    pack(&parts(&sheets))
}

pub struct Open {
    pub document: Document,
    pub fonts: Fonts,
}

pub fn area(r0: u32, c0: u32, r1: u32, c1: u32) -> Range {
    Range { r0, c0, r1, c1 }
}

impl Open {
    pub fn new(data: Vec<u8>, kind: &str) -> Result<Open, String> {
        let (book, source) = open(data, kind)?;
        let mut fonts = Fonts::new(Box::new(FixedWidths));
        let document = Document::new(book, source, 45_000.5, &mut fonts);
        Ok(Open { document, fonts })
    }

    /// Open a sheet and read all of it.
    pub fn read(&mut self, sheet: usize) -> String {
        self.document.head(sheet, &mut self.fonts);
        while !self.document.more(sheet, &mut self.fonts) {}
        self.document.head(sheet, &mut self.fonts)
    }

    pub fn tile(&mut self, sheet: usize, area: Range) -> Block {
        Block::of(&self.document.tile(sheet, area, 0, &mut self.fonts))
    }
}

/// A block of cells, taken apart again.
#[derive(Debug, Default)]
pub struct Block {
    /// Row, column, text, look, width and flags.
    pub cells: Vec<(u32, u32, String, u32, f32, u8)>,
    pub json: String,
}

impl Block {
    fn of(bytes: &[u8]) -> Block {
        if bytes.is_empty() {
            return Block::default();
        }
        let int = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let (count, text, json) = (int(0) as usize, int(4) as usize, int(8) as usize);
        let column = |n: usize, i: usize| 16 + (n * count + i) * 4;
        let texts = 16 + count * 21;
        let units: Vec<u16> = std::str::from_utf8(&bytes[texts..texts + text]).unwrap().encode_utf16().collect();
        let mut start = 0;
        let cells = (0..count).map(|i| {
            let end = int(column(3, i)) as usize;
            let text = String::from_utf16(&units[start..end]).unwrap();
            start = end;
            (int(column(0, i)), int(column(1, i)), text, int(column(2, i)), f32::from_bits(int(column(4, i))), bytes[16 + count * 20 + i])
        });
        let cells = cells.collect();
        assert_eq!(bytes.len(), texts + text + json);
        Block { cells, json: std::str::from_utf8(&bytes[texts + text..]).unwrap().to_string() }
    }

    pub fn text(&self, row: u32, col: u32) -> &str {
        self.cells.iter().find(|c| (c.0, c.1) == (row, col)).map_or("", |c| &c.2)
    }

    pub fn flags(&self, row: u32, col: u32) -> u8 {
        self.cells.iter().find(|c| (c.0, c.1) == (row, col)).map_or(0, |c| c.5)
    }
}
