//! The shape fonts of a drawing: those the app has, and stand-ins for the
//! most used ones of AutoCAD, with the widths of their letters. For others
//! caddyrust uses letters of its own.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use caddyrust::CadDocument;

use crate::letters::{lines_of, Letters, CAPITAL, SPACE};
use crate::shx::{Font, Shape};

const SIMPLEX: &str = include_str!("../fonts/simplex.txt");
const SIMPLEX_CAPITAL: f64 = 21.0;
/// CAD fonts have a wider blank than the Hershey fonts.
const SIMPLEX_BLANK: f64 = 21.0;
/// How much wider `romant` is than `romans`.
const ROMANT: f64 = 1.05;
/// Symbols the angular letters have besides ASCII.
const SYMBOLS: &str =
    "\u{b0}\u{b1}\u{b5}\u{b7}\u{d7}\u{d8}\u{f7}\u{f8}\u{394}\u{3a9}\u{2205}\u{2300}";

/// A font, and the file of it that caddyrust reads.
pub struct FontFile {
    pub font: Font,
    file: Vec<u8>,
}

impl From<Font> for FontFile {
    fn from(font: Font) -> Self {
        let file = font.write();
        Self { font, file }
    }
}

/// The name of a font file without its folder and `.shx`, in lower case.
pub fn plain_name(file: &str) -> String {
    let file = file.rsplit(['/', '\\']).next().unwrap_or(file).trim().to_ascii_lowercase();
    match file.strip_suffix(".shx") {
        Some(name) => name.to_owned(),
        None => file,
    }
}

/// The plain names of the shape fonts a drawing asks for.
pub fn names(doc: &CadDocument) -> Vec<String> {
    let names = doc.text_styles.iter().map(|style| plain_name(&style.font_file));
    let mut names: Vec<String> =
        names.filter(|name| !name.is_empty() && !is_true_type(name)).collect();
    names.sort();
    names.dedup();
    names
}

fn is_true_type(name: &str) -> bool {
    [".ttf", ".ttc", ".otf"].iter().any(|ending| name.ends_with(ending))
}

/// A font by the name a text style has for it. Those in `own`, by their plain
/// names, come before the stand-ins.
pub fn find<'a>(file: &str, own: &'a BTreeMap<String, FontFile>) -> Option<&'a FontFile> {
    let name = plain_name(file);
    own.get(&name).or_else(|| stand_in(&name))
}

/// The fonts for the text styles of a drawing, as caddyrust takes them.
pub fn files(doc: &CadDocument, own: &BTreeMap<String, FontFile>) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::new();
    for style in doc.text_styles.iter() {
        // caddyrust looks for the name just as the style has it.
        if files.iter().any(|(file, _)| *file == style.font_file) {
            continue;
        }
        let font = find(&style.font_file, own);
        files.extend(font.map(|font| (style.font_file.clone(), font.file.clone())));
    }
    files
}

fn stand_in(name: &str) -> Option<&'static FontFile> {
    static FONTS: [OnceLock<FontFile>; 4] = [const { OnceLock::new() }; 4];
    let (index, make): (usize, fn() -> FontFile) = match name {
        "txt" => (0, || angular(false)),
        "monotxt" => (1, || angular(true)),
        "romans" | "romand" | "simplex" | "romans_iv25" => (2, || simplex(1.0)),
        "romant" => (3, || simplex(ROMANT)),
        _ => return None,
    };
    Some(FONTS[index].get_or_init(make))
}

/// The letters of `txt`, or of `monotxt`, where all are equally wide.
fn angular(is_even: bool) -> FontFile {
    let letters = Letters::angular();
    let shape = |letter: char| {
        let shape = letters.get(letter)?;
        let advance = if is_even { CAPITAL } else { shape.width + SPACE };
        Some((letter as u16, Shape { name: String::new(), strokes: shape.strokes, advance }))
    };
    let shapes = (' '..='~').chain(SYMBOLS.chars()).filter_map(shape).collect();
    let font = Font { above: CAPITAL, shapes };
    // The places in the table have tenths.
    FontFile { file: font.write_with(20), font }
}

/// The letters of `romans` and its like, wider by a factor.
fn simplex(width: f64) -> FontFile {
    let shape = |line: &str| {
        let (letter, rest) = line.split_once(' ')?;
        let (advance, strokes) = rest.split_once(' ')?;
        // Comments have no number here.
        let advance = advance.parse::<f64>().ok()? * width;
        let mut strokes = lines_of(strokes);
        strokes.iter_mut().flatten().for_each(|point| point[0] *= width);
        Some((letter.chars().next()? as u16, Shape { name: String::new(), strokes, advance }))
    };
    let mut shapes: BTreeMap<u16, Shape> = SIMPLEX.lines().filter_map(shape).collect();
    let blank = Shape { advance: SIMPLEX_BLANK * width, ..Shape::default() };
    shapes.insert(' ' as u16, blank);
    let diameter = shapes[&('\u{2300}' as u16)].clone();
    shapes.extend(['\u{d8}', '\u{2205}'].map(|number| (number as u16, diameter.clone())));
    Font { above: SIMPLEX_CAPITAL, shapes }.into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use caddyrust::entities::{EntityType, Text};
    use caddyrust::render::{compile, CompileOptions};
    use caddyrust::tables::TextStyle;
    use caddyrust::types::Vector3;

    #[test]
    fn stand_ins_have_every_letter_of_a_keyboard() {
        for name in ["txt", "monotxt", "romans", "romant"] {
            let font = Font::read(&stand_in(name).unwrap().file).unwrap();
            for letter in (' '..='~').chain(['\u{b0}', '\u{b1}', '\u{2300}', '\u{d8}']) {
                let shape = font.shapes.get(&(letter as u16));
                let shape = shape.unwrap_or_else(|| panic!("no {letter} in {name}"));
                assert_eq!(shape.strokes.is_empty(), letter == ' ', "{letter} in {name}");
                assert!(shape.advance > 0.0);
                for [x, y] in shape.strokes.iter().flatten() {
                    assert!((0.0..=shape.advance * 1.01).contains(x), "{letter} in {name}: {x}");
                    assert!((-0.4..=1.3).contains(&(y / font.above)), "{letter} in {name}: {y}");
                }
            }
        }
        assert!(stand_in("isocp").is_none());
    }

    /// A drawing with one text in a style with this font.
    fn drawing(file: &str, text: &str) -> CadDocument {
        let mut doc = CadDocument::new();
        let mut style = TextStyle::new("S");
        style.font_file = file.into();
        doc.text_styles.add(style).unwrap();
        let mut text = Text::with_value(text, Vector3::ZERO).with_height(6.0);
        text.style = "S".into();
        doc.add_entity(EntityType::Text(text)).unwrap();
        doc
    }

    fn points(doc: &CadDocument, own: &BTreeMap<String, FontFile>) -> Vec<[f64; 2]> {
        let options = CompileOptions { font_files: files(doc, own), ..CompileOptions::default() };
        let scene = compile(doc, &options);
        let points = scene.strokes.iter().flat_map(|stroke| stroke.points.iter());
        points.map(|point| [point.x, point.y].map(|v| (v * 1e6).round() / 1e6)).collect()
    }

    #[test]
    fn text_has_the_letters_of_its_font() {
        let own = BTreeMap::new();
        // The second letter of `txt` starts one height after the first.
        let txt = points(&drawing("C:\\Fonts\\TXT.SHX", "AL"), &own);
        for corner in [[0.0, 0.0], [0.0, 2.0], [2.0, 6.0], [4.0, 2.0], [6.0, 6.0], [10.0, 0.0]] {
            assert!(txt.contains(&corner), "{corner:?} in {txt:?}");
        }
        // "L" of `romans` starts 18 + 4 units of 21 to the height.
        let romans = points(&drawing("romans", "AL"), &own);
        assert!(romans.contains(&[6.285714, 0.0]), "{romans:?}");
    }

    /// Checked with the two points AutoCAD stores for an aligned text.
    #[test]
    fn aligned_text_ends_where_its_lines_do() {
        use caddyrust::entities::{AttachmentPoint, MText, TextHorizontalAlignment};
        let own = BTreeMap::new();
        let ends = |doc: &mut CadDocument| {
            crate::align::align(doc, &own);
            let xs = points(doc, &own).into_iter().map(|point| point[0]);
            xs.fold([f64::MAX, f64::MIN], |[a, b], x| [a.min(x), b.max(x)])
        };
        let near = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-4;
        for (file, side, expected) in [
            ("txt", TextHorizontalAlignment::Right, [-10.0, 0.0]),
            ("txt", TextHorizontalAlignment::Center, [-5.0, 5.0]),
            // "A" draws from 1 to 17 and "L" from 22 to 34 of 21 units.
            ("romans", TextHorizontalAlignment::Center, [-33.0 / 7.0, 33.0 / 7.0]),
            ("romans", TextHorizontalAlignment::Right, [-66.0 / 7.0, 0.0]),
        ] {
            let mut doc = drawing(file, "AL");
            for entity in doc.entities_mut() {
                let EntityType::Text(text) = entity else { continue };
                text.horizontal_alignment = side;
                text.alignment_point = Some(Vector3::ZERO);
            }
            let found = ends(&mut doc);
            assert!(near(found, expected), "{file} {side:?}: {found:?}");
        }
        let mut doc = drawing("txt", "");
        let mut text = MText::new();
        (text.value, text.style, text.height) = ("\\A1;AL\\PA".into(), "S".into(), 6.0);
        text.attachment_point = AttachmentPoint::MiddleCenter;
        doc.add_entity(EntityType::MText(Box::new(text))).unwrap();
        let found = ends(&mut doc);
        assert!(near(found, [-5.0, 5.0]), "{found:?}");
    }

    #[test]
    fn fonts_of_the_app_come_first() {
        let strokes = vec![vec![[0.0, 0.0], [3.0, 3.0]]];
        let shape = Shape { name: String::new(), strokes, advance: 3.0 };
        let font = Font { above: 3.0, shapes: [('A' as u16, shape)].into() };
        let own: BTreeMap<_, _> = [("txt".to_owned(), font.into())].into();
        let doc = drawing("txt.shx", "A");
        let found = points(&doc, &own);
        assert!(found.contains(&[6.0, 6.0]) && !found.contains(&[2.0, 6.0]), "{found:?}");
        assert!(names(&doc).contains(&"txt".to_owned()));
        assert_eq!(plain_name("C:/a\\Fonts\\ROMANS.SHX"), "romans");
    }
}
