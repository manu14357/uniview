//! Rich text. Outlook keeps messages in it, packed, often with the original
//! HTML hidden inside. What is no hidden HTML is turned into HTML here.

use std::collections::HashMap;

use uniview_cfb::text::{code_page_of_charset, decode_code_page};

use crate::html::push_escaped;
use crate::transfer::encode_base64;

/// More groups in groups than this are nonsense.
const MAX_GROUPS: usize = 1000;
/// The most HTML made from one text.
const MAX_OUTPUT: usize = 96 << 20;

/// What both sides of the packing know before they start ([MS-OXRTFCP]).
const DICTIONARY: &[u8; 207] = b"{\\rtf1\\ansi\\mac\\deff0\\deftab720{\\fonttbl;}{\\f0\\fnil \\froman \\fswiss \\fmodern \\fscript \\fdecor MS Sans SerifSymbolArialTimes New RomanCourier{\\colortbl\\red0\\green0\\blue0\r\n\\par \\pard\\plain\\f0\\fs20\\b\\i\\u\\tab\\tx";

/// Unpack the property `PR_RTF_COMPRESSED`.
pub fn unpack(data: &[u8]) -> Option<Vec<u8>> {
    let header = data.first_chunk::<16>()?;
    let size = u32::from_le_bytes([header[4], header[5], header[6], header[7]]) as usize;
    let body = &data[16..];
    if &header[8..12] == b"MELA" {
        return Some(body[..size.min(body.len())].to_vec());
    }
    if &header[8..12] != b"LZFu" {
        return None;
    }
    let mut window = [0u8; 4096];
    window[..DICTIONARY.len()].copy_from_slice(DICTIONARY);
    let mut write = DICTIONARY.len();
    let mut out = Vec::new();
    let mut bytes = body.iter().copied();
    'all: while let Some(flags) = bytes.next() {
        for bit in 0..8 {
            if flags >> bit & 1 == 0 {
                let Some(byte) = bytes.next() else { break 'all };
                window[write] = byte;
                write = (write + 1) % 4096;
                out.push(byte);
                continue;
            }
            let (Some(high), Some(low)) = (bytes.next(), bytes.next()) else { break 'all };
            let mut from = (high as usize) << 4 | low as usize >> 4;
            if from == write {
                break 'all; // the mark of the end
            }
            for _ in 0..(low & 15) + 2 {
                let byte = window[from];
                from = (from + 1) % 4096;
                window[write] = byte;
                write = (write + 1) % 4096;
                out.push(byte);
            }
        }
    }
    Some(out)
}

pub enum Converted {
    Html(String),
    /// The text was plain before Outlook wrapped it.
    Text(String),
}

/// Turn rich text into HTML, or give back the HTML or text that is wrapped in it.
pub fn convert(rtf: &[u8]) -> Converted {
    let mut converter = Converter::default();
    converter.run(rtf);
    converter.finish()
}

enum Token<'a> {
    Open,
    Close,
    Word(&'a str, Option<i32>),
    Symbol(u8),
    /// A byte written as two digits.
    Byte(u8),
    Text(&'a [u8]),
    Binary(&'a [u8]),
}

struct Tokens<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Iterator for Tokens<'a> {
    type Item = Token<'a>;

    fn next(&mut self) -> Option<Token<'a>> {
        while matches!(self.data.get(self.at), Some(b'\r' | b'\n' | 0)) {
            self.at += 1;
        }
        let start = self.at;
        self.at += 1;
        match self.data.get(start)? {
            b'{' => Some(Token::Open),
            b'}' => Some(Token::Close),
            b'\\' => self.control(),
            _ => {
                let rest = &self.data[start..];
                let length = rest.iter().position(|b| matches!(b, b'\\' | b'{' | b'}' | b'\r' | b'\n' | 0)).unwrap_or(rest.len());
                self.at = start + length;
                Some(Token::Text(&rest[..length]))
            }
        }
    }
}

impl<'a> Tokens<'a> {
    fn control(&mut self) -> Option<Token<'a>> {
        let start = self.at;
        let first = *self.data.get(start)?;
        if !first.is_ascii_alphabetic() {
            self.at += 1;
            if first == b'\'' {
                let digit = |at: usize| self.data.get(at).and_then(|&b| (b as char).to_digit(16));
                if let (Some(high), Some(low)) = (digit(self.at), digit(self.at + 1)) {
                    self.at += 2;
                    return Some(Token::Byte((high << 4 | low) as u8));
                }
            }
            return Some(Token::Symbol(first));
        }
        let count = |from: usize, test: fn(&u8) -> bool| self.data[from..].iter().take_while(|b| test(b)).count();
        let word_end = start + count(start, u8::is_ascii_alphabetic);
        let sign = usize::from(self.data.get(word_end) == Some(&b'-'));
        let end = word_end + sign + count((word_end + sign).min(self.data.len()), u8::is_ascii_digit);
        let word = std::str::from_utf8(&self.data[start..word_end]).unwrap_or("");
        let number = std::str::from_utf8(&self.data[word_end..end]).ok().filter(|digits| digits.len() > sign);
        let number = number.map(|digits| digits.parse::<i64>().unwrap_or(0).clamp(i32::MIN as i64, i32::MAX as i64) as i32);
        self.at = if number.is_some() { end } else { word_end };
        if self.data.get(self.at) == Some(&b' ') {
            self.at += 1;
        }
        if word == "bin" {
            let length = number.unwrap_or(0).max(0) as usize;
            let end = self.at.saturating_add(length).min(self.data.len());
            let data = &self.data[self.at..end];
            self.at = end;
            return Some(Token::Binary(data));
        }
        Some(Token::Word(word, number))
    }
}

/// What the text of a group is for.
#[derive(Clone, Copy, PartialEq, Default)]
enum Purpose {
    #[default]
    Body,
    Nothing,
    Fonts,
    Colors,
    /// A tag of the original HTML.
    Tag,
    Instruction,
    Picture,
}

#[derive(Clone, Copy, PartialEq)]
struct Format {
    bold: bool,
    italic: bool,
    underline: bool,
    strike: bool,
    hidden: bool,
    capitals: bool,
    /// 1 above the line, -1 below it.
    raised: i8,
    /// In half points.
    size: i32,
    font: i32,
    color: usize,
    back: usize,
    /// Number of the link in `links`, from 1.
    link: usize,
}

#[derive(Clone, Copy, PartialEq, Default)]
struct Paragraph {
    align: Option<&'static str>,
    /// In twentieths of a point.
    left: i32,
    right: i32,
    first: i32,
    before: i32,
    after: i32,
    in_table: bool,
    right_to_left: bool,
}

#[derive(Clone, Copy)]
struct State {
    purpose: Purpose,
    format: Format,
    paragraph: Paragraph,
    /// Characters that stand in for a Unicode one, for old programs.
    stand_ins: i32,
    /// Rich text that repeats what the hidden HTML says.
    repeats: bool,
    /// Closes a note in the text.
    note: bool,
}

#[derive(Clone, Copy, PartialEq, Default)]
enum Kind {
    #[default]
    Rich,
    Html,
    Text,
}

struct Font {
    name: String,
    charset: u8,
    code_page: Option<u16>,
}

#[derive(Clone, Copy, Default)]
struct Cell {
    right: i32,
    border: bool,
    color: usize,
    merged: bool,
}

#[derive(Default)]
struct Picture {
    mime: Option<&'static str>,
    data: Vec<u8>,
    half: Option<u8>,
    width: i32,
    height: i32,
}

#[derive(Default)]
struct Converter {
    kind: Kind,
    code_page: u16,
    default_font: i32,
    fonts: Vec<Font>,
    /// Where in `fonts` a number is; the first one counts.
    font_places: HashMap<i32, usize>,
    colors: Vec<Option<[u8; 3]>>,
    color: [Option<u8>; 3],
    links: Vec<String>,
    instruction: String,
    picture: Picture,

    /// Bytes and UTF-16 units of text that wait to be decoded together.
    bytes: Vec<u8>,
    units: Vec<u16>,
    skip: i32,

    out: String,
    /// The paragraph being written, and the format of its last piece.
    line: String,
    span: Option<Format>,
    cell: String,
    cells: Vec<String>,
    /// Bytes in `cells`.
    cells_length: usize,
    layout: Vec<Cell>,
    next_cell: Cell,
    table: String,
    row_open: bool,
}

impl Converter {
    fn run(&mut self, rtf: &[u8]) {
        self.code_page = 1252;
        let plain = Format {
            bold: false,
            italic: false,
            underline: false,
            strike: false,
            hidden: false,
            capitals: false,
            raised: 0,
            size: 24,
            font: 0,
            color: 0,
            back: 0,
            link: 0,
        };
        let mut state = State {
            purpose: Purpose::Body,
            format: plain,
            paragraph: Paragraph::default(),
            stand_ins: 1,
            repeats: false,
            note: false,
        };
        let mut groups: Vec<State> = Vec::new();
        let mut too_deep = 0;
        let mut optional = false;
        for token in (Tokens { data: rtf, at: 0 }) {
            if self.written() > MAX_OUTPUT {
                break;
            }
            let was_optional = std::mem::take(&mut optional);
            match token {
                Token::Text(_) | Token::Byte(_) => {}
                _ => self.flush(&state),
            }
            match token {
                Token::Open if groups.len() < MAX_GROUPS => {
                    groups.push(state);
                    state.note = false;
                }
                Token::Open => too_deep += 1,
                Token::Close if too_deep > 0 => too_deep -= 1,
                Token::Close => {
                    self.close(&state, groups.last());
                    if let Some(before) = groups.pop() {
                        state = before;
                    }
                    self.skip = 0;
                }
                Token::Text(text) => {
                    let skipped = (self.skip.max(0) as usize).min(text.len());
                    self.skip -= skipped as i32;
                    self.add_bytes(&text[skipped..], &state);
                }
                Token::Byte(byte) if self.skip <= 0 => self.add_bytes(&[byte], &state),
                Token::Byte(_) => self.skip -= 1,
                Token::Binary(data) => {
                    if state.purpose == Purpose::Picture {
                        self.picture.data.extend_from_slice(data);
                    }
                }
                Token::Symbol(b'*') => optional = true,
                Token::Symbol(symbol) => match symbol {
                    b'~' => self.text("\u{a0}", &state),
                    b'_' => self.text("\u{2011}", &state),
                    b'-' => self.text("\u{ad}", &state),
                    b'\\' | b'{' | b'}' => self.add_bytes(&[symbol], &state),
                    b'\r' | b'\n' => self.word("par", None, &mut state, false),
                    b'\t' => self.text("\t", &state),
                    _ => {}
                },
                Token::Word("u", Some(number)) => {
                    if self.skip <= 0 {
                        if state.purpose != Purpose::Nothing {
                            self.units.push(number as u16);
                        }
                        self.skip = state.stand_ins;
                    } else {
                        self.skip -= 1;
                    }
                }
                Token::Word(..) if self.skip > 0 => self.skip -= 1,
                Token::Word(word, number) => self.word(word, number, &mut state, was_optional),
            }
        }
        self.flush(&state);
        self.end_paragraph(&state);
    }

    /// Bytes of HTML so far, wherever they wait.
    fn written(&self) -> usize {
        self.out.len() + self.line.len() + self.table.len() + self.cell.len() + self.cells_length
    }

    fn font(&self, number: i32) -> Option<&Font> {
        self.fonts.get(*self.font_places.get(&number)?)
    }

    fn add_bytes(&mut self, bytes: &[u8], state: &State) {
        match state.purpose {
            Purpose::Nothing => {}
            Purpose::Picture => self.add_digits(bytes),
            Purpose::Colors => {
                for _ in bytes.iter().filter(|&&b| b == b';') {
                    let [red, green, blue] = std::mem::take(&mut self.color);
                    let named = red.or(green).or(blue).is_some();
                    self.colors.push(named.then(|| [red, green, blue].map(|part| part.unwrap_or(0))));
                }
            }
            _ => {
                if !self.units.is_empty() {
                    self.flush(state);
                }
                self.bytes.extend_from_slice(bytes);
            }
        }
    }

    /// A picture is written as digits.
    fn add_digits(&mut self, digits: &[u8]) {
        for digit in digits.iter().filter_map(|&b| (b as char).to_digit(16)) {
            match self.picture.half.take() {
                Some(high) => self.picture.data.push(high << 4 | digit as u8),
                None => self.picture.half = Some(digit as u8),
            }
        }
    }

    /// Decode the text that has gathered.
    fn flush(&mut self, state: &State) {
        if !self.units.is_empty() && self.skip <= 0 || !self.units.is_empty() && !self.bytes.is_empty() {
            // A pair of units for one character may still be coming.
            if self.units.len() == 1 && (0xd800..0xdc00).contains(&self.units[0]) && self.bytes.is_empty() {
                return;
            }
        }
        if !self.units.is_empty() {
            let units = std::mem::take(&mut self.units);
            if units.len() == 1 && (0xd800..0xdc00).contains(&units[0]) && self.bytes.is_empty() {
                self.units = units;
                return;
            }
            // Symbol fonts have their characters in a private range.
            let units = units.into_iter().map(|unit| if (0xf020..=0xf0ff).contains(&unit) { symbol(unit as u8) } else { unit });
            let text: String = char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
            self.text(&text, state);
        }
        if !self.bytes.is_empty() {
            let bytes = std::mem::take(&mut self.bytes);
            let font = self.font(state.format.font);
            let text = match font {
                Some(font) if font.charset == 2 && state.purpose == Purpose::Body => {
                    bytes.iter().map(|&b| char::from_u32(symbol(b) as u32).unwrap_or(' ')).collect()
                }
                _ => decode_code_page(&bytes, font.map_or(self.code_page, |font| self.page_of(font))),
            };
            self.text(&text, state);
        }
    }

    fn page_of(&self, font: &Font) -> u16 {
        let page = font.code_page.or_else(|| code_page_of_charset(font.charset));
        match page {
            // "ANSI" is what the document says, unless that has characters of two bytes.
            Some(1252) | None if !matches!(self.code_page, 932 | 936 | 949 | 950) => self.code_page,
            Some(page) if font.charset != 1 => page,
            _ => self.code_page,
        }
    }

    fn text(&mut self, text: &str, state: &State) {
        match state.purpose {
            Purpose::Body => {}
            Purpose::Tag => {
                if !state.repeats {
                    self.out.push_str(text);
                }
                return;
            }
            Purpose::Instruction => {
                self.instruction.push_str(text);
                return;
            }
            Purpose::Fonts => {
                if let Some(font) = self.fonts.last_mut() {
                    font.name.push_str(text.trim_end_matches(';'));
                }
                return;
            }
            _ => return,
        }
        match self.kind {
            Kind::Html if state.repeats => {}
            Kind::Html => push_escaped(&mut self.out, text),
            Kind::Text => self.out.push_str(text),
            Kind::Rich if state.format.hidden => {}
            Kind::Rich => {
                self.set_span(state.format);
                push_escaped(&mut self.line, text);
            }
        }
    }

    fn word(&mut self, word: &str, number: Option<i32>, state: &mut State, optional: bool) {
        let on = number != Some(0);
        let value = number.unwrap_or(0);
        match word {
            "htmltag" => state.purpose = Purpose::Tag,
            "htmlrtf" => state.repeats = on,
            "fromhtml" if on => self.kind = Kind::Html,
            "fromtext" => self.kind = Kind::Text,
            "ansicpg" if value > 0 => self.code_page = value as u16,
            "mac" => self.code_page = 10000,
            "pc" => self.code_page = 437,
            "pca" => self.code_page = 850,
            "deff" => {
                self.default_font = value;
                state.format.font = value;
            }
            "uc" => state.stand_ins = value.clamp(0, 16),
            "fonttbl" => state.purpose = Purpose::Fonts,
            "colortbl" => state.purpose = Purpose::Colors,
            "red" | "green" | "blue" => {
                self.color[["red", "green", "blue"].iter().position(|&c| c == word).unwrap_or(0)] = Some(value.clamp(0, 255) as u8);
            }
            "f" if state.purpose == Purpose::Fonts => {
                if self.fonts.len() < 4096 {
                    self.font_places.entry(value).or_insert(self.fonts.len());
                    self.fonts.push(Font { name: String::new(), charset: 1, code_page: None });
                }
            }
            "fcharset" | "cpg" => {
                if let Some(font) = self.fonts.last_mut() {
                    if word == "cpg" {
                        font.code_page = u16::try_from(value).ok().filter(|&page| page != 0);
                    } else {
                        font.charset = value as u8;
                    }
                }
            }
            "field" | "shppict" => {}
            "fldinst" => {
                state.purpose = Purpose::Instruction;
                self.instruction.clear();
            }
            "fldrslt" => {
                if let Some(link) = link_of(&std::mem::take(&mut self.instruction)) {
                    self.links.push(link);
                    state.format.link = self.links.len();
                }
            }
            "pict" => {
                if state.purpose == Purpose::Body && self.kind == Kind::Rich {
                    state.purpose = Purpose::Picture;
                    self.picture = Picture::default();
                }
            }
            "footnote" if !optional => {
                state.note = true;
                self.text(" [", state);
            }
            "stylesheet" | "info" | "header" | "footer" | "headerl" | "headerr" | "headerf" | "footerl" | "footerr" | "footerf"
            | "nonshppict" | "object" | "objdata" | "mhtmltag" | "listtable" | "listoverridetable" | "generator" | "revtbl"
            | "rsidtbl" | "themedata" | "datastore" | "xmlnstbl" | "latentstyles" | "pnseclvl" => {
                // The result of an object is a picture or text to show for it.
                if word != "object" {
                    state.purpose = Purpose::Nothing;
                }
            }
            "result" | "pntext" | "listtext" => {}
            _ if optional => state.purpose = Purpose::Nothing,
            _ if state.purpose == Purpose::Picture => self.picture_word(word, value),
            _ if state.purpose == Purpose::Body || state.purpose == Purpose::Tag => self.body_word(word, number, state),
            _ => {}
        }
    }

    fn picture_word(&mut self, word: &str, value: i32) {
        match word {
            "pngblip" => self.picture.mime = Some("image/png"),
            "jpegblip" => self.picture.mime = Some("image/jpeg"),
            "picwgoal" => self.picture.width = value,
            "pichgoal" => self.picture.height = value,
            _ => {}
        }
    }

    fn body_word(&mut self, word: &str, number: Option<i32>, state: &mut State) {
        let character = match word {
            "tab" => "\t",
            "emdash" => "—",
            "endash" => "–",
            "lquote" => "‘",
            "rquote" => "’",
            "ldblquote" => "“",
            "rdblquote" => "”",
            "bullet" => "•",
            "emspace" => "\u{2003}",
            "enspace" => "\u{2002}",
            "zwj" => "\u{200d}",
            "zwnj" => "\u{200c}",
            "ltrmark" => "\u{200e}",
            "rtlmark" => "\u{200f}",
            _ => "",
        };
        if !character.is_empty() {
            return self.text(character, state);
        }
        let on = number != Some(0);
        let value = number.unwrap_or(0);
        if self.kind != Kind::Rich {
            match word {
                "par" | "line" | "row" | "sect" | "page" if !(self.kind == Kind::Html && state.repeats) => self.out.push('\n'),
                "cell" => self.out.push('\t'),
                "f" => state.format.font = value,
                "plain" => state.format.font = self.default_font,
                _ => {}
            }
            return;
        }
        let format = &mut state.format;
        let paragraph = &mut state.paragraph;
        match word {
            "par" | "sect" | "page" => self.end_paragraph(state),
            "line" => {
                self.set_span(state.format);
                self.line.push_str("<br>");
            }
            "plain" => {
                let (font, link) = (self.default_font, format.link);
                *format = Format { bold: false, italic: false, underline: false, strike: false, hidden: false, capitals: false, raised: 0, size: 24, font, color: 0, back: 0, link };
            }
            "b" => format.bold = on,
            "i" => format.italic = on,
            "ul" | "uldb" | "uld" | "uldash" | "ulw" | "ulwave" | "ulth" => format.underline = on,
            "ulnone" => format.underline = false,
            "strike" | "striked" => format.strike = on,
            "v" | "deleted" => format.hidden = on,
            "caps" => format.capitals = on,
            "super" => format.raised = i8::from(on),
            "sub" => format.raised = -i8::from(on),
            "nosupersub" => format.raised = 0,
            "fs" => format.size = value.clamp(2, 400),
            "f" => format.font = value,
            "cf" => format.color = value.max(0) as usize,
            "highlight" | "cb" | "chcbpat" => format.back = value.max(0) as usize,
            "pard" => *paragraph = Paragraph::default(),
            "qc" => paragraph.align = Some("center"),
            "qr" => paragraph.align = Some("right"),
            "qj" => paragraph.align = Some("justify"),
            "ql" => paragraph.align = None,
            "li" | "lin" => paragraph.left = value.clamp(0, 20_000),
            "ri" | "rin" => paragraph.right = value.clamp(0, 20_000),
            "fi" => paragraph.first = value.clamp(-20_000, 20_000),
            "sb" => paragraph.before = value.clamp(0, 2_000),
            "sa" => paragraph.after = value.clamp(0, 2_000),
            "rtlpar" => paragraph.right_to_left = true,
            "ltrpar" => paragraph.right_to_left = false,
            "intbl" => paragraph.in_table = true,
            "trowd" => {
                self.layout.clear();
                self.next_cell = Cell::default();
            }
            "clbrdrt" | "clbrdrb" | "clbrdrl" | "clbrdrr" => self.next_cell.border = true,
            "clcbpat" => self.next_cell.color = value.max(0) as usize,
            "clmrg" => self.next_cell.merged = true,
            "cellx" if self.layout.len() < 256 => {
                self.next_cell.right = value;
                self.layout.push(std::mem::take(&mut self.next_cell));
            }
            "cell" => {
                state.paragraph.in_table = true;
                self.end_cell_paragraph(state);
                self.cells_length += self.cell.len();
                self.cells.push(std::mem::take(&mut self.cell));
                self.row_open = true;
            }
            "row" => self.end_row(),
            "nestcell" => self.text("\t", state),
            "nestrow" => self.end_paragraph(state),
            _ => {}
        }
    }

    /// A group ends: finish what it was for.
    fn close(&mut self, state: &State, before: Option<&State>) {
        if state.note {
            self.text("]", state);
        }
        if state.purpose == Purpose::Picture && before.is_some_and(|before| before.purpose != Purpose::Picture) {
            let picture = std::mem::take(&mut self.picture);
            if let Some(mime) = picture.mime.filter(|_| !picture.data.is_empty()) {
                let mut format = state.format;
                format.link = 0;
                self.set_span(format);
                self.line.push_str(&format!("<img alt=\"\" src=\"data:{mime};base64,"));
                encode_base64(&picture.data, &mut self.line);
                self.line.push('"');
                if picture.width > 0 && picture.height > 0 {
                    let size = |twips: i32| twips as f32 / 20.0;
                    self.line.push_str(&format!(" style=\"width:{}pt;height:{}pt\"", size(picture.width), size(picture.height)));
                }
                self.line.push('>');
            }
        }
    }

    fn set_span(&mut self, format: Format) {
        if self.span == Some(format) {
            return;
        }
        self.end_span();
        let mut style = String::new();
        let mut add = |text: &str| style.push_str(text);
        if format.bold {
            add("font-weight:bold;");
        }
        if format.italic {
            add("font-style:italic;");
        }
        if format.underline || format.strike {
            let line = if format.underline { " underline" } else { "" };
            add(&format!("text-decoration:{}{line};", if format.strike { "line-through" } else { "" }));
        }
        if format.capitals {
            add("text-transform:uppercase;");
        }
        if format.raised != 0 {
            add(if format.raised > 0 { "vertical-align:super;" } else { "vertical-align:sub;" });
        }
        let size = if format.raised != 0 { format.size * 2 / 3 } else { format.size };
        if size != 24 {
            add(&format!("font-size:{}pt;", size as f32 / 2.0));
        }
        if format.font != self.default_font {
            add(&family(self.font(format.font)));
        }
        if let Some(color) = color(&self.colors, format.color) {
            add(&format!("color:{color};"));
        }
        if let Some(color) = color(&self.colors, format.back) {
            add(&format!("background:{color};"));
        }
        if let Some(link) = format.link.checked_sub(1).and_then(|i| self.links.get(i)) {
            self.line.push_str("<a href=\"");
            push_escaped(&mut self.line, link);
            self.line.push_str("\">");
        }
        self.line.push_str(&format!("<span style=\"{style}\">"));
        self.span = Some(format);
    }

    fn end_span(&mut self) {
        if let Some(format) = self.span.take() {
            self.line.push_str(if format.link > 0 { "</span></a>" } else { "</span>" });
        }
    }

    fn take_paragraph(&mut self, paragraph: &Paragraph) -> String {
        self.end_span();
        let mut style = String::new();
        let mut add = |name: &str, twips: i32| {
            if twips != 0 {
                style.push_str(&format!("{name}:{}pt;", twips as f32 / 20.0));
            }
        };
        add("margin-left", paragraph.left);
        add("margin-right", paragraph.right);
        add("text-indent", paragraph.first);
        add("margin-top", paragraph.before);
        add("margin-bottom", paragraph.after);
        if let Some(align) = paragraph.align {
            style.push_str(&format!("text-align:{align};"));
        }
        let line = std::mem::take(&mut self.line);
        let direction = if paragraph.right_to_left { " dir=\"rtl\"" } else { "" };
        format!("<p{direction} style=\"{style}\">{}</p>", if line.is_empty() { "<br>" } else { &line })
    }

    fn end_paragraph(&mut self, state: &State) {
        if self.kind != Kind::Rich {
            return;
        }
        if state.paragraph.in_table {
            return self.end_cell_paragraph(state);
        }
        if self.line.is_empty() && self.span.is_none() && self.out.is_empty() && self.table.is_empty() && self.cells.is_empty() {
            return; // nothing has been written yet
        }
        let paragraph = self.take_paragraph(&state.paragraph);
        self.end_table();
        self.out.push_str(&paragraph);
    }

    fn end_cell_paragraph(&mut self, state: &State) {
        let paragraph = self.take_paragraph(&state.paragraph);
        self.cell.push_str(&paragraph);
    }

    fn end_row(&mut self) {
        let cells = std::mem::take(&mut self.cells);
        self.cells_length = 0;
        self.row_open = false;
        let mut left = 0;
        let mut row = String::from("<tr>");
        let mut at = 0;
        while at < cells.len() {
            let layout = self.layout.get(at).copied().unwrap_or_default();
            let mut right = layout.right;
            let mut span = 1;
            while self.layout.get(at + span).is_some_and(|next| next.merged) {
                right = self.layout[at + span].right;
                span += 1;
            }
            let mut style = format!("width:{}pt;", (right - left).clamp(0, 40_000) as f32 / 20.0);
            if layout.border {
                style.push_str("border:1px solid #888;");
            }
            if let Some(color) = color(&self.colors, layout.color) {
                style.push_str(&format!("background:{color};"));
            }
            let spans = if span > 1 { format!(" colspan=\"{span}\"") } else { String::new() };
            row.push_str(&format!("<td{spans} style=\"{style}\">{}</td>", cells[at]));
            left = right;
            at += span;
        }
        row.push_str("</tr>");
        self.table.push_str(&row);
    }

    fn end_table(&mut self) {
        if self.row_open {
            self.end_row();
        }
        if !self.table.is_empty() {
            let rows = std::mem::take(&mut self.table);
            self.out.push_str(&format!("<table class=\"rtf\">{rows}</table>"));
        }
    }

    fn finish(mut self) -> Converted {
        match self.kind {
            Kind::Html => return Converted::Html(self.out),
            Kind::Text => return Converted::Text(self.out),
            Kind::Rich => {}
        }
        let rest = std::mem::take(&mut self.cell);
        self.end_table();
        // An empty last paragraph is only the end of the text.
        let body = format!("{}{rest}", self.out);
        let body = body.strip_suffix("<p style=\"\"><br></p>").unwrap_or(&body);
        Converted::Html(format!(
            "<style>.rtf p,p.rtf,div.rtf>p{{margin:0}}.rtf{{border-collapse:collapse}}.rtf td{{vertical-align:top;padding:0 5pt}}img{{max-width:100%}}</style>\
             <div class=\"rtf\" style=\"white-space:pre-wrap;font-size:12pt;{}\">{body}</div>",
            family(self.font(self.default_font))
        ))
    }
}

fn family(font: Option<&Font>) -> String {
    let name = font.map_or("", |font| font.name.trim());
    let safe: String = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, ' ' | '-' | '_')).take(64).collect();
    if safe.is_empty() { String::new() } else { format!("font-family:'{safe}',sans-serif;") }
}

fn color(colors: &[Option<[u8; 3]>], index: usize) -> Option<String> {
    let [red, green, blue] = (*colors.get(index)?)?;
    (index > 0).then(|| format!("#{red:02x}{green:02x}{blue:02x}"))
}

/// The character of a symbol font that looks like this one. Only bullets are
/// common in text; the rest stays as it is.
fn symbol(byte: u8) -> u16 {
    match byte {
        0xb7 | 0x6c | 0x9f => '•' as u16,
        0xa7 | 0x6e => '▪' as u16,
        0xd8 => '➢' as u16,
        0xfc => '✓' as u16,
        0x2d => '–' as u16,
        byte => byte as u16,
    }
}

/// The address in a field such as `HYPERLINK "https://..."`.
fn link_of(instruction: &str) -> Option<String> {
    let rest = instruction.trim().strip_prefix("HYPERLINK")?.trim_start();
    let link = match rest.strip_prefix('"') {
        Some(quoted) => quoted.split('"').next()?,
        None => rest.split_whitespace().next()?,
    };
    let lower = link.to_ascii_lowercase();
    ["http://", "https://", "mailto:"].iter().any(|start| lower.starts_with(start)).then(|| link.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(rtf: &str) -> String {
        let Converted::Html(html) = convert(rtf.as_bytes()) else { panic!("text") };
        let start = html.find("<div").and_then(|at| Some(at + html[at..].find('>')? + 1)).unwrap_or(0);
        html[start..].trim_end_matches("</div>").replace(" style=\"\"", "")
    }

    /// Pack without ever pointing back.
    fn pack(text: &[u8]) -> Vec<u8> {
        let body: Vec<u8> = text.chunks(8).flat_map(|chunk| [&[0], chunk].concat()).collect();
        let mut out = (body.len() as u32 + 12).to_le_bytes().to_vec();
        out.extend((text.len() as u32).to_le_bytes());
        out.extend(b"LZFu\0\0\0\0");
        out.extend(body);
        out
    }

    #[test]
    fn unpacks() {
        // The example of the specification, with a reference back in it.
        let packed = [
            0x2d, 0, 0, 0, 0x2b, 0, 0, 0, 0x4c, 0x5a, 0x46, 0x75, 0xf1, 0xc5, 0xc7, 0xa7, 0x03, 0x00, 0x0a, 0x00, 0x72, 0x63,
            0x70, 0x67, 0x31, 0x32, 0x35, 0x42, 0x32, 0x0a, 0xf3, 0x20, 0x68, 0x65, 0x6c, 0x09, 0x00, 0x20, 0x62, 0x77, 0x05,
            0xb0, 0x6c, 0x64, 0x7d, 0x0a, 0x80, 0x0f, 0xa0,
        ];
        assert_eq!(unpack(&packed).unwrap(), b"{\\rtf1\\ansi\\ansicpg1252\\pard hello world}\r\n");
        assert_eq!(unpack(&pack(b"{\\rtf1 hi}")).unwrap(), b"{\\rtf1 hi}");
        assert_eq!(unpack(b"\x10\0\0\0\x03\0\0\0MELA\0\0\0\0abcdef").unwrap(), b"abc");
        assert!(unpack(b"short").is_none());
        for length in 0..packed.len() {
            unpack(&packed[..length]);
        }
    }

    #[test]
    fn gives_back_the_original_html() {
        let rtf = r#"{\rtf1\ansi\ansicpg1252\fromhtml1 \deff0{\fonttbl{\f0\fswiss Arial;}{\f1\fnil\fcharset204 Arial;}}{\*\generator x;}
{\*\htmltag19 <html>}{\*\htmltag34 <head>}{\*\htmltag241 <style>p \{ color: red \}</style>}
{\*\htmltag64 <p>}\htmlrtf {\htmlrtf0 a{\*\htmltag84 &amp;}\htmlrtf &\htmlrtf0 b {\f1 \'cf\'f0}{\*\mhtmltag84 <b>}\htmlrtf }\htmlrtf0
{\*\htmltag72 </p>}\par }"#;
        let Converted::Html(html) = convert(rtf.as_bytes()) else { panic!() };
        assert_eq!(html, "<html><head><style>p { color: red }</style><p>a&amp;b Пр</p>\n");
    }

    #[test]
    fn gives_back_the_original_text() {
        let Converted::Text(text) = convert(br"{\rtf1\ansi\fromtext \deff0{\fonttbl{\f0 Courier;}}\f0 1 < 2\par caf\'e9\tab x}") else { panic!() };
        assert_eq!(text, "1 < 2\ncafé\tx");
    }

    #[test]
    fn writes_formats() {
        let rtf = r"{\rtf1\ansi\deff0{\fonttbl{\f0 Arial;}{\f1\fmodern Courier New;}}{\colortbl;\red255\green0\blue0;}Hello {\b bold} \i x\i0\par{\f1\fs20\cf1 <code>}\par}";
        assert_eq!(
            page(rtf),
            "<p><span>Hello </span><span style=\"font-weight:bold;\">bold</span><span> </span><span style=\"font-style:italic;\">x</span></p>\
             <p><span style=\"font-size:10pt;font-family:'Courier New',sans-serif;color:#ff0000;\">&lt;code&gt;</span></p>"
        );
    }

    #[test]
    fn writes_characters_of_every_kind() {
        assert_eq!(page(r"{\rtf1\uc1 \u26085?\u26412? \uc2\u8364 xx!\u-10179 ??\u-8704 ??}"), "<p><span>日本 €!😀</span></p>");
        assert_eq!(page(r"{\rtf1\ansicpg932{\fonttbl{\f0\fcharset128 MS Gothic;}}\f0\'93\'fa\'96{\'7b}}"), "<p><span>日\u{fffd}{</span></p>");
        assert_eq!(page(r"{\rtf1\ansicpg932{\fonttbl{\f0\fcharset128 G;}}\f0\'93\'fa\'96{}"), "<p><span>日\u{fffd}</span></p>");
        assert_eq!(page(r"{\rtf1 a\~b\_c\{d\}\emdash\lquote\\}"), "<p><span>a\u{a0}b\u{2011}c{d}—‘\\</span></p>");
        assert_eq!(page(r"{\rtf1{\fonttbl{\f0 A;}{\f3\fcharset2 Symbol;}}{\pntext\f3\'b7\tab}one}"), "<p><span style=\"font-family:'Symbol',sans-serif;\">•\t</span><span>one</span></p>");
    }

    #[test]
    fn writes_tables_links_and_pictures() {
        let html = page(r"{\rtf1{\colortbl;\red0\green0\blue255;}\trowd\clbrdrt\clcbpat1\cellx1000\cellx3000\intbl A\cell B\par b\cell\row\pard after\par}");
        assert_eq!(
            html,
            "<table class=\"rtf\"><tr><td style=\"width:50pt;border:1px solid #888;background:#0000ff;\"><p><span>A</span></p></td>\
             <td style=\"width:100pt;\"><p><span>B</span></p><p><span>b</span></p></td></tr></table><p><span>after</span></p>"
        );
        let link = page(r#"{\rtf1{\field{\*\fldinst HYPERLINK "https://x.com/?a=1&b"}{\fldrslt go}} {\field{\*\fldinst HYPERLINK "javascript:alert(1)"}{\fldrslt no}}}"#);
        assert_eq!(link, "<p><a href=\"https://x.com/?a=1&amp;b\"><span>go</span></a><span> no</span></p>");
        let picture = page(r"{\rtf1{\*\shppict{\pict\pngblip\picwgoal200\pichgoal100 8950 4e47}}{\nonshppict{\pict\wmetafile8 00}}}");
        assert_eq!(picture, "<p><span><img alt=\"\" src=\"data:image/png;base64,iVBORw==\" style=\"width:10pt;height:5pt\"></span></p>");
    }

    #[test]
    fn leaves_out_what_is_not_text() {
        assert_eq!(
            page(r"{\rtf1{\stylesheet{\s0 Normal;}}{\info{\title T}}{\header H}{\*\unknown{\deep x}}{\v hidden}Text{\footnote Note}}"),
            "<p><span>Text [Note]</span></p>"
        );
        assert_eq!(page(""), "");
    }

    #[test]
    fn broken_rich_text_does_no_harm() {
        for rtf in ["}}}}", "{{{{", "\\", "\\'", "\\'4", "{\\rtf1\\bin99999999999 x", "\\cell\\row\\cellx1\\cellx9\\clmrg\\cellx10\\cell\\row", "{\\pict\\pngblip 123", "\\u99999999999999?", "\\uc-5\\u8364"] {
            convert(rtf.as_bytes());
        }
        convert("{".repeat(100_000).as_bytes());
        convert(format!("{}text{}", "{\\b ".repeat(5000), "}".repeat(6000)).as_bytes());
    }
}
