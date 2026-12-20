//! Workbooks made for the tests, and an easy way to ask about them.
#![allow(dead_code)] // each test file uses some of it

use uniview_drawing::list::describe;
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

/// The parts of a workbook whose first sheet has a shape, a picture and a
/// chart that has no values of its own.
pub fn with_drawings(cells: &str) -> Vec<(String, String)> {
    let mut parts = parts(&[format!("{cells}<drawing r:id='d'/>"), "<sheetData/>".into()]);
    let corner = |name: &str, col: u32, row: u32| {
        format!("<xdr:{name}><xdr:col>{col}</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>{row}</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:{name}>")
    };
    let anchor = |row: u32, content: &str| {
        format!("<xdr:twoCellAnchor>{}{}{content}<xdr:clientData/></xdr:twoCellAnchor>", corner("from", 1, row), corner("to", 4, row + 5))
    };
    let shape = "<xdr:sp><xdr:nvSpPr><xdr:cNvPr id='2' name='a' descr='A green box'/><xdr:cNvSpPr/></xdr:nvSpPr>\
        <xdr:spPr><a:prstGeom prst='ellipse'><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val='00AA00'/></a:solidFill></xdr:spPr>\
        <xdr:txBody><a:bodyPr/><a:p><a:r><a:t>In a shape</a:t></a:r></a:p></xdr:txBody></xdr:sp>";
    let picture = "<xdr:pic><xdr:nvPicPr><xdr:cNvPr id='3' name='p'/><xdr:cNvPicPr/></xdr:nvPicPr>\
        <xdr:blipFill><a:blip r:embed='p'/><a:stretch><a:fillRect/></a:stretch></xdr:blipFill>\
        <xdr:spPr><a:prstGeom prst='rect'><a:avLst/></a:prstGeom></xdr:spPr></xdr:pic>";
    let frame = "<xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id='4' name='c'/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr><xdr:xfrm/>\
        <a:graphic><a:graphicData uri='http://schemas.openxmlformats.org/drawingml/2006/chart'><c:chart r:id='c'/></a:graphicData></a:graphic></xdr:graphicFrame>";
    let spaces = "xmlns:a='http://schemas.openxmlformats.org/drawingml/2006/main' \
        xmlns:r='http://schemas.openxmlformats.org/officeDocument/2006/relationships' xmlns:c='http://schemas.openxmlformats.org/drawingml/2006/chart'";
    let link = |id: &str, kind: &str, target: &str| {
        format!("<Relationship Id='{id}' Type='http://schemas.openxmlformats.org/officeDocument/2006/relationships/{kind}' Target='{target}'/>")
    };
    let links = |inner: String| format!("<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'>{inner}</Relationships>");
    let chart = "<c:chart><c:plotArea><c:barChart><c:barDir val='col'/><c:ser><c:idx val='0'/><c:order val='0'/>\
        <c:tx><c:strRef><c:f>S0!$B$1</c:f></c:strRef></c:tx><c:cat><c:strRef><c:f>S0!$A$2:$A$3</c:f></c:strRef></c:cat>\
        <c:val><c:numRef><c:f>S0!$B$2:$B$3</c:f></c:numRef></c:val></c:ser><c:axId val='1'/><c:axId val='2'/></c:barChart>\
        <c:catAx><c:axId val='1'/><c:axPos val='b'/><c:crossAx val='2'/></c:catAx><c:valAx><c:axId val='2'/><c:axPos val='l'/><c:crossAx val='1'/></c:valAx>\
        </c:plotArea><c:legend><c:legendPos val='r'/></c:legend></c:chart>";
    let drawings = [anchor(1, shape), anchor(8, picture), anchor(15, frame)].concat();
    parts.extend([
        ("xl/worksheets/_rels/sheet0.xml.rels".into(), links(link("d", "drawing", "../drawings/drawing1.xml"))),
        (
            "xl/drawings/drawing1.xml".into(),
            format!("<xdr:wsDr xmlns:xdr='http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing' {spaces}>{drawings}</xdr:wsDr>"),
        ),
        ("xl/drawings/_rels/drawing1.xml.rels".into(), links(link("p", "image", "../media/p.svg") + &link("c", "chart", "../charts/c.xml"))),
        ("xl/media/p.svg".into(), "<svg xmlns='http://www.w3.org/2000/svg' width='10' height='10'/>".into()),
        ("xl/charts/c.xml".into(), format!("<c:chartSpace {spaces}>{chart}</c:chartSpace>")),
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
        let (book, source) = open(data, kind, None)?;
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

    /// What is painted for every drawing of a sheet.
    pub fn drawn(&mut self, sheet: usize) -> Vec<Vec<String>> {
        let count = self.document.head(sheet, &mut self.fonts).matches("\"anchor\"").count();
        let draw = |n| describe(&self.document.draw(sheet, n, (300.0, 200.0), &mut self.fonts).finish());
        (0..count).map(draw).collect()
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
