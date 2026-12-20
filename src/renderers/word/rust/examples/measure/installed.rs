//! Widths from the fonts of this computer, as a browser on it would give them.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::PathBuf;
use std::rc::Rc;
use uniview_text::{FixedWidths, LineMetrics, Measurer};

struct Face {
    data: Rc<Vec<u8>>,
    tables: HashMap<[u8; 4], usize>,
    chars: HashMap<char, f32>,
}

/// Faces by family in small letters and style: 1 for bold, 2 for italic.
pub struct Installed {
    files: HashMap<(String, u8), (PathBuf, usize)>,
    open: HashMap<(String, u8), Option<Face>>,
}

fn u16_at(data: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_be_bytes(data.get(at..at + 4)?.try_into().ok()?) as usize)
}

/// A part of a file: reading all of every font would take many seconds.
fn part(file: &mut File, at: usize, length: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(at as u64)).ok()?;
    let mut data = Vec::new();
    file.take(length as u64).read_to_end(&mut data).ok()?;
    Some(data)
}

/// Where the faces of a font file or collection start.
fn starts(file: &mut File) -> Option<Vec<usize>> {
    let data = part(file, 0, 300)?;
    if data.get(..4) != Some(b"ttcf") {
        return Some(vec![0]);
    }
    Some((0..u32_at(&data, 8)?.min(64)).filter_map(|i| u32_at(&data, 12 + 4 * i)).collect())
}

fn tables(data: &[u8], start: usize) -> Option<HashMap<[u8; 4], usize>> {
    let count = usize::from(u16_at(data, start + 4)?);
    let entry = |i: usize| {
        let at = start + 12 + 16 * i;
        Some((data.get(at..at + 4)?.try_into().ok()?, u32_at(data, at + 8)?))
    };
    (0..count).map(entry).collect()
}

/// Family and style, from the names meant for Windows.
fn name(file: &mut File, start: usize) -> Option<(String, u8)> {
    let tables = tables(&part(file, start, 2000)?, 0)?;
    let names = part(file, *tables.get(b"name")?, 60_000)?;
    let texts = usize::from(u16_at(&names, 4)?);
    let family = (0..usize::from(u16_at(&names, 2)?)).map(|i| 6 + 12 * i).find(|at| {
        (u16_at(&names, *at), u16_at(&names, at + 4), u16_at(&names, at + 6)) == (Some(3), Some(0x409), Some(1))
    })?;
    let from = texts + usize::from(u16_at(&names, family + 10)?);
    let text = names.get(from..from + usize::from(u16_at(&names, family + 8)?))?;
    let units: Vec<u16> = text.chunks_exact(2).map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect();
    let style = u16_at(&part(file, *tables.get(b"head")? + 44, 2)?, 0)? as u8 & 3;
    Some((String::from_utf16_lossy(&units).to_lowercase(), style))
}

impl Installed {
    pub fn new() -> Self {
        let mut files = HashMap::new();
        for folder in ["C:/Windows/Fonts", "/usr/share/fonts/truetype/liberation", "/Library/Fonts"] {
            for path in std::fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path()) {
                let Ok(mut file) = File::open(&path) else { continue };
                for start in starts(&mut file).unwrap_or_default() {
                    if let Some(key) = name(&mut file, start) {
                        files.entry(key).or_insert_with(|| (path.clone(), start));
                    }
                }
            }
        }
        Installed { files, open: HashMap::new() }
    }

    /// The first installed font of a CSS list.
    fn face(&mut self, css: &str, bold: bool, italic: bool) -> Option<&mut Face> {
        let style = u8::from(bold) | u8::from(italic) << 1;
        let names = css.split(',').map(|name| name.trim().trim_matches('"').to_lowercase());
        let generic = |name: String| match name.as_str() {
            "serif" => "times new roman".to_string(),
            "sans-serif" => "arial".to_string(),
            "monospace" => "courier new".to_string(),
            _ => name,
        };
        let found = names.map(generic).find_map(|name| {
            [style, 0].into_iter().map(|style| (name.clone(), style)).find(|key| self.files.contains_key(key))
        })?;
        let (path, start) = self.files.get(&found)?.clone();
        let load = || {
            let data = Rc::new(std::fs::read(path).ok()?);
            let tables = tables(&data, start)?;
            Some(Face { data, tables, chars: HashMap::new() })
        };
        self.open.entry(found).or_insert_with(load).as_mut()
    }
}

impl Face {
    fn table(&self, name: &[u8; 4]) -> Option<usize> {
        self.tables.get(name).copied()
    }

    fn glyph(&self, c: char) -> Option<usize> {
        let (data, cmap) = (&self.data[..], self.table(b"cmap")?);
        let table = (0..usize::from(u16_at(data, cmap + 2)?)).map(|i| cmap + 4 + 8 * i).find_map(|at| {
            let table = cmap + u32_at(data, at + 4)?;
            (u16_at(data, at) == Some(3) && u16_at(data, table) == Some(4)).then_some(table)
        })?;
        let code = u16::try_from(c as u32).ok()?;
        let segments = usize::from(u16_at(data, table + 6)? / 2);
        let i = (0..segments).find(|i| u16_at(data, table + 14 + 2 * i).is_some_and(|end| end >= code))?;
        let at = |part: usize| u16_at(data, table + 16 + 2 * (segments * part + i));
        let (first, delta, offset) = (at(1)?, at(2)?, usize::from(at(3)?));
        if code < first {
            return None;
        }
        if offset == 0 {
            return Some(usize::from(code.wrapping_add(delta)));
        }
        let place = table + 16 + 2 * (segments * 3 + i) + offset + 2 * usize::from(code - first);
        Some(usize::from(u16_at(data, place)?.wrapping_add(delta)))
    }

    /// As a part of the font size.
    fn advance(&mut self, c: char) -> Option<f32> {
        if let Some(width) = self.chars.get(&c) {
            return Some(*width);
        }
        let glyph = self.glyph(c).filter(|glyph| *glyph > 0)?;
        let last = usize::from(u16_at(&self.data, self.table(b"hhea")? + 34)?).checked_sub(1)?;
        let width = u16_at(&self.data, self.table(b"hmtx")? + 4 * glyph.min(last))?;
        let width = f32::from(width) / self.units()?;
        self.chars.insert(c, width);
        Some(width)
    }

    fn units(&self) -> Option<f32> {
        u16_at(&self.data, self.table(b"head")? + 18).filter(|units| *units > 0).map(f32::from)
    }

    fn line(&self) -> Option<LineMetrics> {
        let (hhea, units) = (self.table(b"hhea")?, self.units()?);
        let value = |at: usize| Some(f32::from(u16_at(&self.data, hhea + at)? as i16) / units);
        Some(LineMetrics { ascent: value(4)?, descent: -value(6)?, gap: value(8)?.max(0.0) })
    }
}

impl Measurer for Installed {
    fn advances(&mut self, css: &str, bold: bool, italic: bool, texts: &str, out: &mut Vec<f32>) {
        let from = out.len();
        FixedWidths.advances(css, bold, italic, texts, out);
        let Some(face) = self.face(css, bold, italic) else { return };
        for (text, width) in texts.split('\n').zip(&mut out[from..]) {
            if let Some(sum) = text.chars().map(|c| face.advance(c)).sum::<Option<f32>>() {
                *width = sum;
            }
        }
    }

    fn line_metrics(&mut self, css: &str, bold: bool, italic: bool) -> Option<LineMetrics> {
        self.face(css, bold, italic)?.line()
    }
}
