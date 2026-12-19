//! Equations (OMML, the markup of Word's equation editor) as a tree.

use uniview_opc::xml::{Ns, Reader, Start};

/// An equation.
#[derive(Debug, Default)]
pub struct Math {
    pub content: Vec<Term>,
    /// On a line of its own, where fractions and sums have more room.
    pub display: bool,
}

pub type Row = Vec<Term>;

#[derive(Debug, PartialEq)]
pub enum Term {
    Text {
        text: String,
        look: Look,
    },
    Fraction {
        above: Row,
        below: Row,
        kind: FractionKind,
    },
    /// Raised and lowered letters, behind the base or in front of it.
    Script {
        base: Row,
        sub: Row,
        sup: Row,
        in_front: bool,
    },
    Root {
        degree: Row,
        body: Row,
    },
    /// A sum, integral and so on.
    Big {
        sign: char,
        below: Row,
        above: Row,
        body: Row,
        /// The limits stand under and over the sign instead of behind it.
        stacked: bool,
    },
    Fence {
        open: Option<char>,
        between: Option<char>,
        close: Option<char>,
        items: Vec<Row>,
    },
    /// Rows of cells: matrices, and lines of equations (`aligned`).
    Grid {
        rows: Vec<Vec<Row>>,
        aligned: bool,
    },
    /// A sign over or under the base, stretched to its width if it can be.
    Accent {
        base: Row,
        sign: char,
        above: bool,
        stretched: bool,
    },
    /// Smaller text under or over the base, such as `lim`.
    Limit {
        base: Row,
        limit: Row,
        above: bool,
    },
    Boxed(Row),
}

/// Letters of an equation lean, unless the file says otherwise.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Look {
    pub upright: bool,
    pub bold: bool,
    /// Plain text with its own spaces.
    pub normal: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FractionKind {
    #[default]
    Bar,
    NoBar,
    /// `a/b` on one line.
    Linear,
}

const MAX_NESTING: u32 = 24;

/// Reads `m:oMath` or `m:oMathPara`, which just started.
pub fn read(xml: &mut Reader, display: bool) -> Math {
    Math { content: row(xml, 0), display }
}

/// All terms in the element that just started.
fn row(xml: &mut Reader, nesting: u32) -> Row {
    let mut terms = Row::new();
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        if nesting < MAX_NESTING {
            term(&tag, xml, nesting + 1, &mut terms);
        }
    }
    terms
}

/// The properties of a term by name; switches without a value are "1".
struct Props(Vec<(&'static str, String)>);

const KNOWN: [&str; 13] =
    ["type", "chr", "pos", "vertJc", "limLoc", "begChr", "sepChr", "endChr", "degHide", "subHide", "supHide", "sty", "nor"];

impl Props {
    fn read(xml: &mut Reader) -> Props {
        let mut props = Vec::new();
        let depth = xml.depth();
        while let Some(tag) = xml.child(depth) {
            if let Some(name) = KNOWN.iter().find(|name| **name == tag.name) {
                props.push((*name, tag.attr("val").map_or_else(|| "1".to_string(), |v| v.into_owned())));
            }
        }
        Props(props)
    }

    fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(n, _)| *n == name).map(|(_, value)| value.as_str())
    }

    fn on(&self, name: &str) -> bool {
        self.get(name).is_some_and(|v| matches!(v, "1" | "on" | "true"))
    }

    /// A sign; an empty value means none.
    fn sign(&self, name: &str, usual: char) -> Option<char> {
        match self.get(name) {
            Some(text) => text.chars().next(),
            None => Some(usual),
        }
    }
}

fn term(tag: &Start, xml: &mut Reader, nesting: u32, out: &mut Row) {
    if tag.ns == Ns::Word {
        // A tracked insertion; a deletion is not shown.
        if matches!(tag.name, "ins" | "moveTo" | "smartTag") {
            out.append(&mut row(xml, nesting));
        }
        return;
    }
    if tag.name == "r" {
        return run(xml, out);
    }
    if matches!(tag.name, "oMath" | "e" | "box" | "phant") {
        return out.append(&mut row(xml, nesting));
    }
    // Every other term has properties and a few named parts.
    let mut props = Props(Vec::new());
    let (mut items, mut rows) = (Vec::new(), Vec::new());
    let (mut sub, mut sup, mut other) = (Row::new(), Row::new(), Row::new());
    let depth = xml.depth();
    while let Some(part) = xml.child(depth) {
        match part.name {
            "e" => items.push(row(xml, nesting)),
            "mr" => {
                let mut cells = Vec::new();
                let depth = xml.depth();
                while let Some(cell) = xml.child(depth) {
                    if cell.name == "e" {
                        cells.push(row(xml, nesting));
                    }
                }
                rows.push(cells);
            }
            "sub" | "den" => sub = row(xml, nesting),
            "sup" | "num" => sup = row(xml, nesting),
            "deg" | "lim" | "fName" => other = row(xml, nesting),
            name if name.ends_with("Pr") => props = Props::read(xml),
            _ => {}
        }
    }
    let name = tag.name;
    let mut base = || if items.is_empty() { Row::new() } else { items.remove(0) };
    out.push(match name {
        "f" => Term::Fraction {
            above: sup,
            below: sub,
            kind: match props.get("type") {
                Some("noBar") => FractionKind::NoBar,
                Some("lin" | "skw") => FractionKind::Linear,
                _ => FractionKind::Bar,
            },
        },
        "sSub" | "sSup" | "sSubSup" | "sPre" => Term::Script { base: base(), sub, sup, in_front: name == "sPre" },
        "rad" => {
            if props.on("degHide") {
                other.clear();
            }
            Term::Root { degree: other, body: base() }
        }
        "nary" => {
            let sign = props.sign("chr", '∫').unwrap_or('∫');
            let integral = ('∫'..='∳').contains(&sign);
            Term::Big {
                sign,
                below: if props.on("subHide") { Row::new() } else { sub },
                above: if props.on("supHide") { Row::new() } else { sup },
                body: base(),
                stacked: props.get("limLoc").map_or(!integral, |place| place == "undOvr"),
            }
        }
        "d" => Term::Fence {
            open: props.sign("begChr", '('),
            between: props.sign("sepChr", '|'),
            close: props.sign("endChr", ')'),
            items,
        },
        "m" => Term::Grid { rows, aligned: false },
        "eqArr" => Term::Grid { rows: items.into_iter().map(|row| vec![row]).collect(), aligned: true },
        "acc" => Term::Accent { base: base(), sign: props.sign("chr", '\u{302}').unwrap_or(' '), above: true, stretched: false },
        "bar" => Term::Accent { base: base(), sign: '\u{305}', above: props.get("pos") == Some("top"), stretched: true },
        "groupChr" => {
            Term::Accent { base: base(), sign: props.sign("chr", '⏟').unwrap_or(' '), above: props.get("pos") == Some("top"), stretched: true }
        }
        "limLow" | "limUpp" => Term::Limit { base: base(), limit: other, above: name == "limUpp" },
        "func" => {
            out.append(&mut other);
            out.push(Term::Text { text: "\u{2009}".into(), look: Look { upright: true, ..Look::default() } });
            out.append(&mut base());
            return;
        }
        "borderBox" => Term::Boxed(base()),
        _ => {
            items.into_iter().for_each(|mut item| out.append(&mut item));
            return;
        }
    });
}

fn run(xml: &mut Reader, out: &mut Row) {
    let mut look = Look::default();
    let mut text = String::new();
    let depth = xml.depth();
    while let Some(tag) = xml.child(depth) {
        match (tag.ns, tag.name) {
            (Ns::Math, "rPr") => {
                let props = Props::read(xml);
                look.normal = props.on("nor");
                look.upright = look.normal || matches!(props.get("sty"), Some("p" | "b"));
                look.bold = matches!(props.get("sty"), Some("b" | "bi"));
            }
            (_, "t") => text.push_str(&xml.text()),
            (Ns::Word, "br") => text.push(' '),
            _ => {}
        }
    }
    // `&` marks where the lines of a block are aligned, and is not shown.
    if !look.normal {
        text.retain(|c| c != '&');
    }
    if !text.is_empty() {
        out.push(Term::Text { text, look });
    }
}

/// The equation in one line, for reading aloud and searching.
pub fn plain(row: &[Term]) -> String {
    let mut out = String::new();
    write(row, &mut out);
    out
}

fn write(row: &[Term], out: &mut String) {
    let group = |row: &[Term], out: &mut String| {
        let simple = matches!(row, [Term::Text { text, .. }] if text.chars().count() == 1);
        out.push_str(if simple { "" } else { "(" });
        write(row, out);
        out.push_str(if simple { "" } else { ")" });
    };
    for term in row {
        match term {
            Term::Text { text, .. } => out.push_str(text),
            Term::Fraction { above, below, .. } => {
                group(above, out);
                out.push('/');
                group(below, out);
            }
            Term::Script { base, sub, sup, .. } => {
                write(base, out);
                for (mark, row) in [('_', sub), ('^', sup)] {
                    if !row.is_empty() {
                        out.push(mark);
                        group(row, out);
                    }
                }
            }
            Term::Root { body, .. } => {
                out.push('√');
                group(body, out);
            }
            Term::Big { sign, below, above, body, .. } => {
                out.push(*sign);
                for (mark, row) in [('_', below), ('^', above)] {
                    if !row.is_empty() {
                        out.push(mark);
                        group(row, out);
                    }
                }
                out.push(' ');
                write(body, out);
            }
            Term::Fence { open, between, close, items } => {
                out.extend(open);
                for (i, item) in items.iter().enumerate() {
                    if i > 0 {
                        out.extend(between);
                    }
                    write(item, out);
                }
                out.extend(close);
            }
            Term::Grid { rows, .. } => {
                for (i, row) in rows.iter().enumerate() {
                    out.push_str(if i > 0 { "; " } else { "" });
                    for (i, cell) in row.iter().enumerate() {
                        out.push_str(if i > 0 { ", " } else { "" });
                        write(cell, out);
                    }
                }
            }
            Term::Accent { base, .. } | Term::Boxed(base) => write(base, out),
            Term::Limit { base, limit, .. } => {
                write(base, out);
                out.push('_');
                group(limit, out);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(inner: &str) -> Math {
        let text = format!(
            "<m:oMath xmlns:m='http://schemas.openxmlformats.org/officeDocument/2006/math' \
             xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'>{inner}</m:oMath>"
        );
        let mut xml = Reader::new(&text);
        xml.root();
        read(&mut xml, false)
    }

    fn r(text: &str) -> String {
        format!("<m:r><m:t>{text}</m:t></m:r>")
    }

    #[test]
    fn reads_terms() {
        let fraction = format!("<m:f><m:num>{}</m:num><m:den>{}</m:den></m:f>", r("a+b"), r("2"));
        let power = format!("<m:sSup><m:e>{}</m:e><m:sup>{}</m:sup></m:sSup>", r("x"), r("2"));
        let sum = format!(
            "<m:nary><m:naryPr><m:chr m:val='∑'/></m:naryPr><m:sub>{}</m:sub><m:sup/><m:e>{power}</m:e></m:nary>",
            r("i")
        );
        let root = format!("<m:rad><m:radPr><m:degHide/></m:radPr><m:deg>{}</m:deg><m:e>{}</m:e></m:rad>", r("3"), r("y"));
        let math = parse(&format!("{}{fraction}{sum}{root}", r("f=")));
        assert_eq!(plain(&math.content), "f=(a+b)/2∑_i x^2√y");
        assert!(matches!(&math.content[2], Term::Big { stacked: true, .. }));
        assert!(matches!(&math.content[3], Term::Root { degree, .. } if degree.is_empty()));
    }

    #[test]
    fn reads_fences_and_grids() {
        let cells = format!("<m:mr><m:e>{}</m:e><m:e>{}</m:e></m:mr><m:mr><m:e>{}</m:e></m:mr>", r("a"), r("b"), r("c"));
        let math = parse(&format!(
            "<m:d><m:dPr><m:begChr m:val='{{'/><m:endChr m:val=''/></m:dPr><m:e><m:m>{cells}</m:m></m:e></m:d>"
        ));
        assert_eq!(plain(&math.content), "{a, b; c");
    }

    #[test]
    fn strange_equations() {
        assert!(parse("").content.is_empty());
        let deep = "<m:e><m:sSup><m:e>".repeat(3000);
        parse(&deep);
        assert_eq!(plain(&parse("<m:unknown><m:e><m:r><m:t>a</m:t></m:r></m:e></m:unknown>").content), "a");
        assert_eq!(plain(&parse("<w:del><m:r><m:t>a</m:t></m:r></w:del><w:ins><m:r><m:t>b</m:t></m:r></w:ins>").content), "b");
    }
}
