//! What stands before the text: fonts, colours and lists.

use super::look::{Font, ParaLook, Tables, TextLook};
use crate::lists::{Definition, Level, List, Lists, LEVELS};
use crate::model::Suffix;
use crate::numbers::format_of_code;
use crate::props::{Align, Rgb};
use uniview_cfb::text::{code_page_of_charset, decode_code_page};

/// Fonts, colours and lists that a file can have; more are nonsense.
const MOST: usize = 50_000;

/// The table of fonts while it is read.
#[derive(Default)]
pub struct FontDraft {
    number: i32,
    font: Font,
    name: Vec<u8>,
    /// Letters of the name that were given in Unicode, after those before them.
    decoded: String,
}

impl FontDraft {
    pub fn word(&mut self, name: &str, number: Option<i32>, tables: &mut Tables) {
        match name {
            "f" => {
                // Some files forget the semicolon after a name.
                self.finish(tables);
                self.number = number.unwrap_or(0);
            }
            "fcharset" => {
                // 1 is the code page of the computer.
                let charset = number.and_then(|charset| u8::try_from(charset).ok()).filter(|charset| *charset != 1);
                self.font.is_symbol = charset == Some(2);
                self.font.code_page = charset.and_then(code_page_of_charset);
            }
            "cpg" => self.font.code_page = number.and_then(|page| u16::try_from(page).ok()).filter(|page| *page > 0),
            _ => {}
        }
    }

    pub fn text(&mut self, text: &[u8], tables: &mut Tables) {
        for byte in text {
            match byte {
                b';' => self.finish(tables),
                _ if self.name.len() < 1000 => self.name.push(*byte),
                _ => {}
            }
        }
    }

    /// A letter of the name in Unicode.
    pub fn letter(&mut self, letter: char) {
        self.decode();
        if self.decoded.len() < 1000 {
            self.decoded.push(letter);
        }
    }

    fn decode(&mut self) {
        self.decoded.push_str(&decode_code_page(&std::mem::take(&mut self.name), self.font.code_page.unwrap_or(1252)));
    }

    fn finish(&mut self, tables: &mut Tables) {
        self.decode();
        let mut font = std::mem::take(&mut self.font);
        let name = std::mem::take(&mut self.decoded);
        let name = name.trim();
        if !name.is_empty() && tables.fonts.len() < MOST {
            font.name = name.into();
            tables.fonts.insert(self.number, font);
        }
    }
}

/// The table of colours while it is read.
#[derive(Default)]
pub struct ColorDraft {
    color: Option<Rgb>,
}

impl ColorDraft {
    pub fn word(&mut self, name: &str, number: Option<i32>) {
        let part = number.unwrap_or(0).clamp(0, 255) as u8;
        match name {
            "red" => self.color.get_or_insert(Rgb::BLACK).0 = part,
            "green" => self.color.get_or_insert(Rgb::BLACK).1 = part,
            "blue" => self.color.get_or_insert(Rgb::BLACK).2 = part,
            _ => {}
        }
    }

    pub fn text(&mut self, text: &[u8], tables: &mut Tables) {
        for _ in text.iter().filter(|byte| **byte == b';') {
            let color = self.color.take();
            if tables.colors.len() < MOST {
                tables.colors.push(color);
            }
        }
    }
}

/// A letter in the text of a list's level.
pub enum Sign {
    Byte(u8),
    Letter(char),
}

/// The tables of lists while they are read.
#[derive(Default)]
pub struct ListDraft {
    pub lists: Lists,
    definition: Definition,
    level: Level,
    /// The text of the level. Its first byte says how long it is.
    signs: Vec<Sign>,
    list: List,
    level_at: u8,
    starts_over: bool,
}

impl ListDraft {
    /// A group that describes something begins.
    pub fn begin(&mut self, name: &str) {
        match name {
            "list" => self.definition = Definition::default(),
            "listlevel" => {
                self.level = Level { start: 1, ..Level::default() };
                self.signs.clear();
            }
            "listoverride" => (self.list, self.level_at) = (List::default(), 0),
            "lfolevel" => self.starts_over = false,
            _ => {}
        }
    }

    pub fn sign(&mut self, sign: Sign) {
        // The length in front is a byte.
        if self.signs.len() < 256 {
            self.signs.push(sign);
        }
    }

    pub fn word(&mut self, name: &str, number: Option<i32>) {
        let value = number.unwrap_or(0);
        let level = &mut self.level;
        match name {
            "listid" => {
                self.list.definition = value as u32;
                if !self.definition.levels.is_empty() && self.lists.definitions.len() < MOST {
                    self.lists.definitions.insert(value as u32, std::mem::take(&mut self.definition));
                }
            }
            "ls" if value > 0 && self.lists.lists.len() < MOST => {
                self.lists.lists.insert(value as u32, std::mem::take(&mut self.list));
            }
            "listoverridestartat" => self.starts_over = true,
            "levelnfc" | "levelnfcn" => level.format = format_of_code(value.max(0) as u32),
            "leveljc" | "leveljcn" => {
                level.align = match value {
                    1 => Align::Center,
                    2 => Align::End,
                    _ => Align::Start,
                };
            }
            "levelfollow" => {
                level.suffix = match value {
                    1 => Suffix::Space,
                    2 => Suffix::Nothing,
                    _ => Suffix::Tab,
                };
            }
            "levelstartat" => {
                level.start = i64::from(value);
                if self.starts_over {
                    self.list.starts.push((self.level_at, i64::from(value)));
                }
            }
            "levellegal" => level.legal = value == 1,
            "levelnorestart" => level.restart = (value == 1).then_some(0),
            _ => {}
        }
    }

    /// The group of a level ends. `code_page` is the one of the document.
    pub fn end_level(&mut self, text: &TextLook, para: &ParaLook, tables: &Tables, code_page: u16, is_override: bool) {
        let mut level = std::mem::take(&mut self.level);
        level.text = self.text(text, tables, code_page).into();
        level.run = text.props.clone();
        level.para = para.finished();
        level.tabs = para.tabs.clone();
        if is_override {
            self.list.levels.push((self.level_at, level));
        } else if self.definition.levels.len() < LEVELS {
            self.definition.levels.push(level);
        }
    }

    pub fn end_override_level(&mut self) {
        self.level_at = self.level_at.saturating_add(1);
    }

    fn text(&mut self, look: &TextLook, tables: &Tables, code_page: u16) -> String {
        let mut signs = std::mem::take(&mut self.signs).into_iter();
        let Some(Sign::Byte(length)) = signs.next() else { return String::new() };
        let font = tables.fonts.get(&look.font);
        let code_page = font.and_then(|font| font.code_page).unwrap_or(code_page);
        let is_symbol = font.is_some_and(|font| font.is_symbol);
        let (mut out, mut bytes) = (String::new(), Vec::new());
        for sign in signs.take(usize::from(length)) {
            if let Sign::Byte(byte @ 0x20..) = sign {
                if !is_symbol {
                    bytes.push(byte);
                    continue;
                }
            }
            out.push_str(&decode_code_page(&std::mem::take(&mut bytes), code_page));
            match sign {
                // The number of this level.
                Sign::Byte(level) if usize::from(level) < LEVELS => out.extend(['%', char::from(b'1' + level)]),
                Sign::Byte(byte) => out.extend(char::from_u32(0xF000 + u32::from(byte))),
                Sign::Letter(letter) => out.push(letter),
            }
        }
        out.push_str(&decode_code_page(&bytes, code_page));
        out
    }
}
