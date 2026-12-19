//! Widths and line heights of common Office fonts (see make-font-table.mjs).

use crate::fonts::LineMetrics;
use std::collections::HashMap;
use std::sync::OnceLock;

static TABLE: &[u8] = include_bytes!("fonts.bin");

/// Characters with a width in the table, in the order of CHARACTERS in make-font-table.mjs.
pub const WIDTHS: usize = 95 + 224 + 23 + 8;

#[derive(Clone, Copy)]
pub struct KnownFace {
    pub line: LineMetrics,
    widths: Option<&'static [u8]>,
}

impl KnownFace {
    /// Advance in em; `None` when the table or the font does not have the character.
    pub fn advance(&self, c: char) -> Option<f32> {
        let at = table_index(c)? * 2;
        let bytes = self.widths?.get(at..at + 2)?;
        let units = u16::from_le_bytes([bytes[0], bytes[1]]);
        (units != u16::MAX).then(|| f32::from(units) / 2048.0)
    }
}

fn table_index(c: char) -> Option<usize> {
    let c = c as u32;
    Some(match c {
        0x20..=0x7e => c as usize - 0x20,
        0xa0..=0x17f => 95 + c as usize - 0xa0,
        0x2010..=0x2026 => 319 + c as usize - 0x2010,
        0x2030 => 342,
        0x2032 => 343,
        0x2033 => 344,
        0x2039 => 345,
        0x203a => 346,
        0x20ac => 347,
        0x2122 => 348,
        0x2212 => 349,
        _ => return None,
    })
}

type Faces = HashMap<(&'static str, u8), KnownFace>;

fn faces() -> &'static Faces {
    static FACES: OnceLock<Faces> = OnceLock::new();
    FACES.get_or_init(|| read(TABLE).unwrap_or_default())
}

fn read(mut data: &'static [u8]) -> Option<Faces> {
    let mut take = |n: usize| {
        let (head, rest) = data.split_at_checked(n)?;
        data = rest;
        Some(head)
    };
    let word = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
    let count = word(take(2)?, 0);
    let mut faces = Faces::with_capacity(usize::from(count));
    for _ in 0..count {
        let length = usize::from(take(1)?[0]);
        let name = std::str::from_utf8(take(length)?).ok()?;
        let flags = take(2)?;
        let line = take(6)?;
        let em = |i| f32::from(word(line, i)) / 2048.0;
        let line = LineMetrics { ascent: em(0), descent: em(2), gap: em(4) };
        let widths = if flags[1] & 1 != 0 { Some(take(WIDTHS * 2)?) } else { None };
        faces.insert((name, flags[0]), KnownFace { line, widths });
    }
    Some(faces)
}

/// Fonts with the widths of another one, and fonts whose names changed.
/// The right side is always in the table.
const SAME_WIDTHS: &[(&str, &str)] = &[
    ("carlito", "calibri"),
    ("caladea", "cambria"),
    ("liberation sans", "arial"),
    ("arimo", "arial"),
    ("helvetica", "arial"),
    ("helvetica neue", "arial"),
    ("arial mt", "arial"),
    ("arialmt", "arial"),
    ("liberation sans narrow", "arial narrow"),
    ("liberation serif", "times new roman"),
    ("tinos", "times new roman"),
    ("times", "times new roman"),
    ("timesnewromanpsmt", "times new roman"),
    ("times new roman (body cs)", "times new roman"),
    ("liberation mono", "courier new"),
    ("cousine", "courier new"),
    ("courier", "courier new"),
    ("gelasio", "georgia"),
    ("palatino", "palatino linotype"),
    ("itc bookman", "bookman old style"),
    ("new century schoolbook", "century schoolbook"),
    ("segoe ui variable text", "segoe ui"),
];

/// Line heights of fonts that are not on the computer that made the table,
/// and the font whose widths come closest.
const SIMILAR: &[(&str, &str)] = &[
    ("aptos", "segoe ui"),
    ("aptos display", "segoe ui"),
    ("ms mincho", "ms gothic"),
    ("ms pmincho", "ms pgothic"),
    ("ms ui gothic", "ms pgothic"),
    ("ｍｓ 明朝", "ms gothic"),
    ("ｍｓ ゴシック", "ms gothic"),
    ("ｍｓ ｐゴシック", "ms pgothic"),
    ("ｍｓ ｐ明朝", "ms pgothic"),
    ("yu mincho", "yu gothic"),
    ("游明朝", "yu gothic"),
    ("游ゴシック", "yu gothic"),
    ("游ゴシック light", "yu gothic"),
    ("yu gothic light", "yu gothic"),
    ("yu gothic ui", "segoe ui"),
    ("meiryo", "microsoft yahei"),
    ("宋体", "simsun"),
    ("新宋体", "nsimsun"),
    ("黑体", "simsun"),
    ("simhei", "simsun"),
    ("楷体", "simsun"),
    ("kaiti", "simsun"),
    ("仿宋", "simsun"),
    ("fangsong", "simsun"),
    ("等线", "simsun"),
    ("dengxian", "simsun"),
    ("微软雅黑", "microsoft yahei"),
    ("新細明體", "pmingliu-extb"),
    ("pmingliu", "pmingliu-extb"),
    ("mingliu", "pmingliu-extb"),
    ("標楷體", "pmingliu-extb"),
    ("dfkai-sb", "pmingliu-extb"),
    ("微軟正黑體", "microsoft jhenghei"),
    ("맑은 고딕", "malgun gothic"),
    ("batang", "ms gothic"),
    ("바탕", "ms gothic"),
    ("batangche", "ms gothic"),
    ("gulim", "ms gothic"),
    ("굴림", "ms gothic"),
    ("dotum", "ms gothic"),
    ("돋움", "ms gothic"),
    ("wingdings 2", "wingdings"),
    ("wingdings 3", "wingdings"),
    ("symbolmt", "symbol"),
];

/// Aptos, from what Word writes about it: its lines are as high as Calibri's.
const APTOS: LineMetrics = LineMetrics { ascent: 0.939, descent: 0.282, gap: 0.0 };

/// What is known about a font. `family` is in lower case.
pub struct Known {
    pub face: KnownFace,
    /// Its widths are those of the real font, not of a similar one.
    pub exact: bool,
}

pub fn known(family: &str, style: u8) -> Option<Known> {
    let same = |table: &[(&str, &'static str)]| table.iter().find(|(name, _)| *name == family).map(|(_, same)| *same);
    if let Some(face) = face(family, style).or_else(|| face(same(SAME_WIDTHS)?, style)) {
        return Some(Known { face, exact: true });
    }
    let mut face = face(same(SIMILAR)?, style)?;
    if family.starts_with("aptos") {
        face.line = APTOS;
    }
    Some(Known { face, exact: false })
}

/// A style a font does not have is made from the plain one, with its widths.
fn face(family: &str, style: u8) -> Option<KnownFace> {
    (0..4u8).find_map(|missing| faces().get(&(family, style & !missing)).copied())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_is_read_to_its_end() {
        assert!(faces().len() > 100);
        let calibri = known("calibri", 0).unwrap();
        assert!(calibri.exact);
        assert_eq!((calibri.face.advance('0').unwrap() * 2048.0) as u32, 1038);
        assert!((calibri.face.line.height() - 2500.0 / 2048.0).abs() < 1e-4);
        assert!(calibri.face.advance('中').is_none());
    }

    #[test]
    fn substitutes_have_the_widths_of_the_original() {
        for (name, same) in [("carlito", "calibri"), ("liberation sans", "arial"), ("tinos", "times new roman")] {
            let (a, b) = (known(name, 1).unwrap(), known(same, 1).unwrap());
            for c in "Hamburg 123 äöü –“".chars() {
                assert_eq!(a.face.advance(c), b.face.advance(c));
            }
        }
    }

    #[test]
    fn every_alias_points_into_the_table() {
        for (name, _) in SAME_WIDTHS.iter().chain(SIMILAR) {
            assert!(known(name, 0).is_some(), "{name}");
        }
    }
}
