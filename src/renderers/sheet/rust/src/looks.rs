//! The looks of cells that the page knows, each under a number.

use std::collections::HashMap;

use uniview_text::Fonts;

use crate::color::{Color, Rgb};
use crate::json::Json;
use crate::layout::Face;
use crate::style::{Align, Dxf, Styles};

/// What makes up a look. Equal keys give the same number.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Key {
    pub xf: u32,
    /// What the table style makes of it: table and kind of place, 0 outside of tables.
    pub table: (u32, u64),
    /// Conditional formats, the most important one first.
    pub dxfs: Vec<u32>,
    /// The colour a number format asks for.
    pub color: Option<Rgb>,
}

/// What laying out a cell needs to know about its look.
#[derive(Clone, Copy, Debug)]
pub struct Known {
    pub face: Face,
    pub format: u32,
    pub align: Align,
    /// Drawn even when the cell is empty.
    pub visible: bool,
}

#[derive(Debug, Default)]
pub struct Looks {
    /// Looks of cells with nothing but their format, the most frequent ones.
    plain: Vec<Option<u32>>,
    ids: HashMap<Key, u32>,
    known: Vec<Known>,
    json: Vec<String>,
}

impl Looks {
    pub fn len(&self) -> usize {
        self.known.len()
    }

    pub fn is_empty(&self) -> bool {
        self.known.is_empty()
    }

    pub fn get(&self, id: u32) -> &Known {
        &self.known[id as usize]
    }

    /// The looks from number `from` on, as a JSON list.
    pub fn json(&self, from: usize) -> String {
        format!("[{}]", self.json.get(from..).unwrap_or(&[]).join(","))
    }

    /// The look of a cell that only has its own format.
    pub fn plain(&mut self, xf: u32, styles: &Styles, fonts: &mut Fonts) -> u32 {
        let at = (xf as usize).min(styles.xfs.len());
        if self.plain.len() <= at {
            self.plain.resize(styles.xfs.len() + 1, None);
        }
        if let Some(id) = self.plain[at] {
            return id;
        }
        let id = self.look(Key { xf, ..Key::default() }, || None, styles, fonts);
        self.plain[at] = Some(id);
        id
    }

    /// The look of `key`; `table` gives what `key.table` stands for.
    pub fn look(&mut self, key: Key, table: impl FnOnce() -> Option<Dxf>, styles: &Styles, fonts: &mut Fonts) -> u32 {
        if let Some(&id) = self.ids.get(&key) {
            return id;
        }
        let mut look = styles.look(key.xf, std::iter::empty());
        if let Some(table) = table() {
            look.over_table(&table, styles.default_font().color);
        }
        for dxf in key.dxfs.iter().rev().filter_map(|&at| styles.dxfs.get(at as usize)) {
            look.apply(dxf);
        }
        if let Some(rgb) = key.color {
            look.font.color = Color::Rgb(rgb);
        }
        let face = Face::new(&look.font, fonts);
        let mut json = Json::default();
        look.write(&fonts.get(face.font).css, &mut json);
        self.known.push(Known { face, format: look.format, align: look.align, visible: look.is_visible() });
        self.json.push(json.finish());
        let id = self.known.len() as u32 - 1;
        self.ids.insert(key, id);
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use uniview_text::FixedWidths;

    #[test]
    fn equal_looks_have_one_number() {
        let mut styles = Styles::basic();
        styles.dxfs.push(Dxf { bold: Some(true), ..Dxf::default() });
        let mut fonts = Fonts::new(Box::new(FixedWidths));
        let mut looks = Looks::default();
        let plain = looks.plain(0, &styles, &mut fonts);
        assert_eq!(looks.plain(0, &styles, &mut fonts), plain);
        assert_eq!(looks.plain(77, &styles, &mut fonts), looks.plain(99, &styles, &mut fonts), "formats that are not there");
        let key = Key { dxfs: vec![0, 55], ..Key::default() };
        let bold = looks.look(key.clone(), || None, &styles, &mut fonts);
        assert_eq!(looks.look(key, || None, &styles, &mut fonts), bold);
        assert!(looks.json(bold as usize).contains("\"bold\":true"));
        assert_eq!(looks.json(99), "[]");
    }
}
