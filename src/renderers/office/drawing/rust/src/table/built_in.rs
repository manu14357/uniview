//! The table styles that Office knows by number: files made by other programs
//! name them without having them.

use std::fmt::Write;

#[derive(Clone, Copy)]
enum Family {
    Grid,
    Themed1,
    Themed2,
    Light1,
    Light2,
    Light3,
    Medium1,
    Medium2,
    Medium3,
    Medium4,
    Dark1,
    Dark2,
}

/// The first eight digits of the numbers are enough to tell them apart. The
/// colour is an accent, or 0 for black.
const STYLES: [(&str, Family, u8); 40] = [
    ("5940675A", Family::Grid, 0),
    ("3C2FFA5D", Family::Themed1, 1),
    ("284E427A", Family::Themed1, 2),
    ("69C7853C", Family::Themed1, 3),
    ("775DCB02", Family::Themed1, 4),
    ("35758FB7", Family::Themed1, 5),
    ("08FB837D", Family::Themed1, 6),
    ("D113A9D2", Family::Themed2, 1),
    ("18603FDC", Family::Themed2, 2),
    ("306799F8", Family::Themed2, 3),
    ("E269D01E", Family::Themed2, 4),
    ("327F97BB", Family::Themed2, 5),
    ("638B1855", Family::Themed2, 6),
    ("9D7B26C5", Family::Light1, 0),
    ("3B4B98B0", Family::Light1, 1),
    ("0E3FDE45", Family::Light1, 2),
    ("7E9639D4", Family::Light2, 0),
    ("69012ECD", Family::Light2, 1),
    ("72833802", Family::Light2, 2),
    ("616DA210", Family::Light3, 0),
    ("BC89EF96", Family::Light3, 1),
    ("5DA37D80", Family::Light3, 2),
    ("793D81CF", Family::Medium1, 0),
    ("B301B821", Family::Medium1, 1),
    ("9DCAF9ED", Family::Medium1, 2),
    ("1FECB4D8", Family::Medium1, 3),
    ("1E171933", Family::Medium1, 4),
    ("FABFCF23", Family::Medium1, 5),
    ("10A1B5D5", Family::Medium1, 6),
    ("073A0DAA", Family::Medium2, 0),
    ("5C22544A", Family::Medium2, 1),
    ("21E4AEA4", Family::Medium2, 2),
    ("F5AB1C69", Family::Medium2, 3),
    ("00A15C55", Family::Medium2, 4),
    ("7DF18680", Family::Medium2, 5),
    ("93296810", Family::Medium2, 6),
    ("8EC20E35", Family::Medium3, 0),
    ("D7AC3CCA", Family::Medium4, 0),
    ("E8034E78", Family::Dark1, 0),
    ("5202B0CA", Family::Dark2, 0),
];

/// Writes `a:tblStyle`.
struct Writer(String);

impl Writer {
    /// A part: how its text looks, its fill and its lines (sides, width, colour).
    fn part(&mut self, name: &str, text: (&str, &str), fill: &str, lines: &[(&str, u32, &str)]) {
        let _ = write!(self.0, "<a:{name}>");
        if text != ("", "") {
            let _ = write!(self.0, "<a:tcTxStyle b='{}'>{}</a:tcTxStyle>", text.0, color(text.1));
        }
        self.0.push_str("<a:tcStyle><a:tcBdr>");
        for (sides, width, line) in lines {
            let compound = if *width > 40_000 { " cmpd='dbl'" } else { "" };
            let fill = format!("<a:solidFill>{}</a:solidFill>", color(line));
            for side in sides.split(' ') {
                let _ = write!(self.0, "<a:{side}><a:ln w='{width}'{compound}>{fill}</a:ln></a:{side}>");
            }
        }
        self.0.push_str("</a:tcBdr>");
        if !fill.is_empty() {
            let _ = write!(self.0, "<a:fill><a:solidFill>{}</a:solidFill></a:fill>", color(fill));
        }
        let _ = write!(self.0, "</a:tcStyle></a:{name}>");
    }
}

/// `accent1 tint 20000` as an element.
fn color(text: &str) -> String {
    let mut words = text.split(' ');
    let name = words.next().unwrap_or("");
    if name.is_empty() {
        return String::new();
    }
    let change = words.next().zip(words.next()).map(|(change, value)| format!("<a:{change} val='{value}'/>"));
    format!("<a:schemeClr val='{name}'>{}</a:schemeClr>", change.unwrap_or_default())
}

const ALL: &str = "left right top bottom insideH insideV";
const AROUND: &str = "left right top bottom";

/// The style with this number, as a file would have it.
pub fn style(id: &str) -> Option<String> {
    let start = id.trim_start_matches('{').get(..8)?;
    let (_, family, accent) = STYLES.iter().find(|(known, ..)| known.eq_ignore_ascii_case(start))?;
    let main = if *accent == 0 { "dk1".to_string() } else { format!("accent{accent}") };
    let main = main.as_str();
    let share = |change: &str, share: u32| format!("{main} {change} {share}");
    let (light, middle, veil) = (share("tint", 20_000), share("tint", 40_000), share("alpha", 20_000));
    let (same, bold) = (("", ""), ("on", ""));
    let mut w = Writer("<a:tblStyle>".into());
    match family {
        Family::Grid => w.part("wholeTbl", ("off", "tx1"), "", &[(ALL, 12_700, "tx1")]),
        Family::Themed1 => {
            w.part("wholeTbl", ("off", "dk1"), "", &[(ALL, 9525, main)]);
            w.part("band1H", same, &share("alpha", 40_000), &[]);
            w.part("band1V", same, &share("alpha", 40_000), &[]);
            w.part("lastRow", bold, "", &[("top", 12_700, main)]);
            w.part("firstRow", ("on", "lt1"), main, &[]);
        }
        Family::Themed2 => {
            w.part("wholeTbl", ("off", "lt1"), main, &[]);
            w.part("band1H", same, "lt1 alpha 20000", &[]);
            w.part("band1V", same, "lt1 alpha 20000", &[]);
            w.part("firstCol", bold, "", &[("right", 12_700, "lt1")]);
            w.part("lastRow", bold, "", &[("top", 12_700, "lt1")]);
            w.part("firstRow", bold, "", &[("bottom", 12_700, "lt1")]);
        }
        Family::Light1 => {
            w.part("wholeTbl", ("off", "tx1"), "", &[("top bottom", 12_700, main)]);
            w.part("band1H", same, &veil, &[]);
            w.part("band1V", same, &veil, &[]);
            w.part("lastCol", bold, "", &[]);
            w.part("firstCol", bold, "", &[]);
            w.part("lastRow", bold, "", &[("top", 12_700, main)]);
            w.part("firstRow", bold, "", &[("bottom", 12_700, main)]);
        }
        Family::Light2 => {
            w.part("wholeTbl", ("off", "tx1"), "", &[(AROUND, 12_700, main)]);
            w.part("band1H", same, "", &[("top bottom", 12_700, main)]);
            w.part("band1V", same, "", &[("left right", 12_700, main)]);
            w.part("lastCol", bold, "", &[]);
            w.part("firstCol", bold, "", &[]);
            w.part("lastRow", bold, "", &[("top", 50_800, main)]);
            w.part("firstRow", ("on", "bg1"), main, &[]);
        }
        Family::Light3 => {
            w.part("wholeTbl", ("off", "tx1"), "", &[(ALL, 12_700, main)]);
            w.part("band1H", same, &veil, &[]);
            w.part("band1V", same, &veil, &[]);
            w.part("lastCol", bold, "", &[]);
            w.part("firstCol", bold, "", &[]);
            w.part("lastRow", bold, "", &[("top", 50_800, main)]);
            w.part("firstRow", ("on", main), "", &[("bottom", 25_400, main)]);
        }
        Family::Medium1 => {
            w.part("wholeTbl", ("off", "dk1"), "lt1", &[("left right top bottom insideH", 12_700, main)]);
            w.part("band1H", same, &light, &[]);
            w.part("band1V", same, &light, &[]);
            w.part("lastCol", bold, "", &[]);
            w.part("firstCol", bold, "", &[]);
            w.part("lastRow", bold, "lt1", &[("top", 50_800, main)]);
            w.part("firstRow", ("on", "lt1"), main, &[]);
        }
        Family::Medium2 => {
            w.part("wholeTbl", ("off", "dk1"), &light, &[(ALL, 12_700, "lt1")]);
            w.part("band1H", same, &middle, &[]);
            w.part("band1V", same, &middle, &[]);
            w.part("lastCol", ("on", "lt1"), main, &[]);
            w.part("firstCol", ("on", "lt1"), main, &[]);
            w.part("lastRow", ("on", "lt1"), main, &[("top", 38_100, "lt1")]);
            w.part("firstRow", ("on", "lt1"), main, &[("bottom", 38_100, "lt1")]);
        }
        Family::Medium3 => {
            w.part("wholeTbl", ("off", "dk1"), "lt1", &[("top bottom", 25_400, "dk1")]);
            w.part("band1H", same, "dk1 tint 20000", &[]);
            w.part("band1V", same, "dk1 tint 20000", &[]);
            w.part("lastCol", ("on", "lt1"), main, &[]);
            w.part("firstCol", ("on", "lt1"), main, &[]);
            w.part("lastRow", bold, "lt1", &[("top", 50_800, "dk1")]);
            w.part("firstRow", ("on", "lt1"), main, &[("bottom", 25_400, "dk1")]);
        }
        Family::Medium4 => {
            w.part("wholeTbl", ("off", "dk1"), &light, &[(ALL, 12_700, main)]);
            w.part("band1H", same, &middle, &[]);
            w.part("band1V", same, &middle, &[]);
            w.part("lastCol", bold, "", &[]);
            w.part("firstCol", bold, "", &[]);
            w.part("lastRow", bold, &light, &[("top", 25_400, main)]);
            w.part("firstRow", ("on", main), &light, &[]);
        }
        Family::Dark1 => {
            w.part("wholeTbl", ("off", "lt1"), &share("tint", 80_000), &[]);
            w.part("band1H", same, &share("tint", 60_000), &[]);
            w.part("band1V", same, &share("tint", 60_000), &[]);
            w.part("firstCol", bold, "", &[("right", 25_400, "lt1")]);
            w.part("lastRow", bold, "", &[("top", 25_400, "lt1")]);
            w.part("firstRow", bold, "dk1", &[("bottom", 25_400, "lt1")]);
        }
        Family::Dark2 => {
            w.part("wholeTbl", ("off", "dk1"), &light, &[]);
            w.part("band1H", same, &middle, &[]);
            w.part("band1V", same, &middle, &[]);
            w.part("lastRow", bold, &light, &[("top", 50_800, "dk1")]);
            w.part("firstRow", ("on", "lt1"), main, &[]);
        }
    }
    w.0.push_str("</a:tblStyle>");
    Some(w.0)
}
