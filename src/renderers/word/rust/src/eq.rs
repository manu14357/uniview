//! `EQ` fields: formulas written as text, such as `EQ \f(1,2)`. Word draws them
//! from the instruction and stores no result. Japanese files write the small
//! readings above words in this way.

use crate::math::{Look, Math, Row, Term};
use crate::model::Content;
use std::rc::Rc;

/// Brackets inside brackets; deeper ones are left out.
const DEEPEST: u32 = 20;
/// Points of a reading whose size the field does not say.
const READING: f32 = 5.0;

/// What the field shows. `text`: the instruction behind its name.
pub fn read(text: &str) -> Option<Content> {
    let mut at = text.trim();
    let mut reading_size = READING;
    // Switches for all fields come first: how the reading stands, its font and size.
    while let Some(rest) = at.strip_prefix("\\*") {
        let rest = rest.trim_start();
        let end = match rest.strip_prefix('"') {
            Some(quoted) => quoted.find('"').map_or(rest.len(), |end| end + 2),
            None => rest.find(|c: char| c.is_whitespace() || c == '\\').unwrap_or(rest.len()),
        };
        if let Some(size) = rest[..end].strip_prefix("hps").and_then(|size| size.parse::<f32>().ok()) {
            reading_size = (size / 2.0).clamp(1.0, 100.0);
        }
        at = rest[end..].trim_start();
    }
    // Where a comma stands inside numbers, parts are separated by `;`.
    let separator = if at.split_once('(').is_some_and(|(_, parts)| parts.contains(';')) { ';' } else { ',' };
    let mut reader = Reader { rest: at.trim_end(), separator };
    let row = reader.row(0, false);
    if let Some((base, reading)) = ruby(&row) {
        return Some(Content::Ruby { base: base.into(), reading: reading.into(), reading_size });
    }
    // Text alone keeps the font of the words around it.
    if let Some(text) = plain(&row) {
        return (!text.is_empty()).then(|| Content::Text(text.into()));
    }
    Some(Content::Math(Rc::new(Math { content: row, display: false })))
}

/// A word with its reading: one above the other in the same place.
fn ruby(row: &[Term]) -> Option<(String, String)> {
    let [Term::Limit { base, limit, above: true }] = row else { return None };
    Some((plain(base)?, plain(limit)?)).filter(|(base, _)| !base.is_empty())
}

/// The text of a row with nothing but text in it.
fn plain(row: &[Term]) -> Option<String> {
    row.iter().map(|term| if let Term::Text { text, .. } = term { Some(text.as_str()) } else { None }).collect()
}

struct Reader<'a> {
    rest: &'a str,
    separator: char,
}

impl<'a> Reader<'a> {
    fn next(&mut self) -> Option<char> {
        let c = self.rest.chars().next()?;
        self.rest = &self.rest[c.len_utf8()..];
        Some(c)
    }

    /// Terms up to the end, or to what ends this part of the brackets.
    fn row(&mut self, depth: u32, inside: bool) -> Row {
        let mut row = Row::new();
        let mut text = String::new();
        while let Some(c) = self.rest.chars().next() {
            if inside && (c == ')' || c == self.separator) {
                break;
            }
            self.next();
            match c {
                '\\' => match self.rest.chars().next() {
                    Some(name) if name.is_ascii_alphabetic() => {
                        push(&mut row, &mut text);
                        self.next();
                        self.element(name.to_ascii_lowercase(), depth, &mut row);
                    }
                    Some(_) => text.extend(self.next()),
                    None => {}
                },
                // Brackets in a text come in pairs.
                '(' if inside && depth < DEEPEST => {
                    text.push('(');
                    push(&mut row, &mut text);
                    let items = self.items(depth + 1);
                    let separator = self.separator;
                    for (i, item) in items.into_iter().enumerate() {
                        if i > 0 {
                            row.push(letters(separator.to_string()));
                        }
                        row.extend(item);
                    }
                    text.push(')');
                }
                _ => text.push(c),
            }
        }
        push(&mut row, &mut text);
        row
    }

    /// The parts in brackets, behind the opening one.
    fn items(&mut self, depth: u32) -> Vec<Row> {
        let mut items = Vec::new();
        loop {
            let item = self.row(depth, true);
            items.push(item);
            match self.next() {
                Some(c) if c == self.separator && items.len() < 1000 => {}
                _ => return items,
            }
        }
    }

    /// The switches of an element: names, with the number or sign behind them.
    fn switches(&mut self) -> Vec<(String, f32, Option<char>)> {
        let mut found = Vec::new();
        loop {
            self.rest = self.rest.trim_start();
            let Some(rest) = self.rest.strip_prefix('\\') else { return found };
            let length = rest.find(|c: char| !c.is_ascii_alphabetic()).unwrap_or(rest.len()).min(2);
            if length < 2 {
                return found;
            }
            let name = rest[..length].to_ascii_lowercase();
            let is_sign = matches!(&*name, "lc" | "rc" | "bc" | "fc" | "vc");
            self.rest = &rest[length..];
            let mut sign = None;
            let mut number = 0.0;
            if is_sign {
                self.rest = self.rest.trim_start();
                self.rest = self.rest.strip_prefix('\\').unwrap_or(self.rest);
                sign = self.next();
            } else {
                let digits = self.rest.trim_start();
                let end = digits.find(|c: char| !c.is_ascii_digit() && !matches!(c, '-' | '.')).unwrap_or(digits.len());
                if end > 0 {
                    number = digits[..end].parse().unwrap_or(0.0);
                    self.rest = &digits[end..];
                }
            }
            found.push((name, number, sign));
        }
    }

    fn element(&mut self, name: char, depth: u32, out: &mut Row) {
        let mut switches = self.switches();
        let mut items = match self.rest.strip_prefix('(') {
            Some(rest) if depth < DEEPEST => {
                self.rest = rest;
                self.items(depth + 1)
            }
            _ => Vec::new(),
        };
        let mut take = |i: usize| items.get_mut(i).map(std::mem::take).unwrap_or_default();
        let has = |name: &str| switches.iter().any(|(known, ..)| known == name);
        let sign = |name: &str| switches.iter().find(|(known, ..)| known == name).and_then(|(.., sign)| *sign);
        match name {
            'f' => out.push(Term::Fraction { above: take(0), below: take(1), kind: Default::default() }),
            'r' => {
                let (first, second) = (take(0), take(1));
                let (degree, body) = if second.is_empty() { (second, first) } else { (first, second) };
                out.push(Term::Root { degree, body });
            }
            'i' => {
                let usual = if has("su") { '∑' } else if has("pr") { '∏' } else { '∫' };
                let sign = sign("fc").or(sign("vc")).unwrap_or(usual);
                out.push(Term::Big { sign, below: take(0), above: take(1), body: take(2), stacked: !has("in") && sign != '∫' });
            }
            'b' => {
                let both = sign("bc").map(|open| (open, closing(open)));
                let (open, close) = match (both, sign("lc"), sign("rc")) {
                    (Some((open, close)), ..) => (Some(open), Some(close)),
                    (None, None, None) => (Some('('), Some(')')),
                    (None, open, close) => (open, close),
                };
                out.push(Term::Fence { open, between: Some(self.separator), close, items });
            }
            'a' => {
                let columns = switches.iter().find(|(name, ..)| name == "co").map_or(1, |(_, count, _)| (*count as usize).clamp(1, 100));
                let mut rows: Vec<Vec<Row>> = Vec::new();
                for item in items {
                    match rows.last_mut().filter(|row| row.len() < columns) {
                        Some(row) => row.push(item),
                        None => rows.push(vec![item]),
                    }
                }
                out.push(Term::Grid { rows, aligned: false });
            }
            's' => {
                // Several may follow each other: `\s\up 8(a)\do 4(b)`.
                let (mut sub, mut sup) = (Row::new(), Row::new());
                loop {
                    let lowered = switches.iter().any(|(name, ..)| name == "do");
                    if items.len() > 1 {
                        out.push(Term::Grid { rows: items.drain(..).map(|item| vec![item]).collect(), aligned: false });
                    } else if let Some(item) = items.pop() {
                        (if lowered { &mut sub } else { &mut sup }).extend(item);
                    }
                    let here = self.rest;
                    switches = self.switches();
                    match self.rest.strip_prefix('(') {
                        Some(rest) if !switches.is_empty() && depth < DEEPEST => {
                            self.rest = rest;
                            items = self.items(depth + 1);
                        }
                        _ => {
                            self.rest = here;
                            break;
                        }
                    }
                }
                if !sub.is_empty() || !sup.is_empty() {
                    out.push(Term::Script { base: Row::new(), sub, sup, in_front: false });
                }
            }
            'o' => over_each_other(items, out),
            'x' => out.push(Term::Boxed(take(0))),
            'l' => {
                for (i, item) in items.into_iter().enumerate() {
                    if i > 0 {
                        out.push(letters(self.separator.to_string()));
                    }
                    out.extend(item);
                }
            }
            // Only moves what follows.
            'd' => {}
            _ => items.into_iter().for_each(|item| out.extend(item)),
        }
    }
}

/// Texts in the same place: a reading above a word, a number in a circle, or
/// anything else, which is shown one after the other.
fn over_each_other(mut items: Vec<Row>, out: &mut Row) {
    if let [first, second] = &mut items[..] {
        if let [Term::Script { sup, .. }] = &mut first[..] {
            if !sup.is_empty() && !second.is_empty() {
                out.push(Term::Limit { base: std::mem::take(second), limit: std::mem::take(sup), above: true });
                return;
            }
        }
        if let (Some(one), Some(other)) = (plain(first), plain(second)) {
            let inner = if matches!(one.trim(), "○" | "〇" | "◯") { other } else { one };
            let number = inner.trim().parse().ok().filter(|number| (1..=50).contains(number));
            let is_circled = matches!(plain(first).as_deref().map(str::trim), Some("○" | "〇" | "◯"))
                || matches!(plain(second).as_deref().map(str::trim), Some("○" | "〇" | "◯"));
            if let Some(number) = number.filter(|_| is_circled) {
                out.push(letters(crate::numbers::format_number(number, crate::model::NumberFormat::Circled)));
                return;
            }
        }
    }
    items.into_iter().for_each(|item| out.extend(item));
}

fn closing(open: char) -> char {
    match open {
        '(' => ')',
        '[' => ']',
        '{' => '}',
        '<' => '>',
        other => other,
    }
}

fn letters(text: String) -> Term {
    Term::Text { text, look: Look { upright: true, bold: false, normal: true } }
}

fn push(row: &mut Row, text: &mut String) {
    if !text.is_empty() {
        row.push(letters(std::mem::take(text)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(text: &str) -> String {
        match read(text) {
            Some(Content::Math(math)) => crate::math::plain(&math.content),
            Some(Content::Ruby { base, reading, reading_size }) => format!("{base}[{reading} {reading_size}]"),
            Some(Content::Text(text)) => text.to_string(),
            _ => String::new(),
        }
    }

    #[test]
    fn formulas() {
        assert_eq!(shown(r"x = \f(1,2)"), "x = 1/2");
        assert_eq!(shown(r"\r(3,x+1)"), "√(x+1)");
        assert_eq!(shown(r"\r(y)"), "√y");
        assert_eq!(shown(r"\i\su(i = 1,5,x) "), "∑_(i = 1)^5 x");
        assert_eq!(shown(r"\b\lc\{ (\a\al\co2(1,2,3,4))"), "{1, 2; 3, 4");
        assert_eq!(shown(r"\b\bc\[(a)"), "[a]");
        assert_eq!(shown(r"H\s\do4(2)O f\(x\)"), "H_2O f(x)");
        assert_eq!(shown(r"\f(1,5;2)"), "(1,5)/2");
        assert_eq!(shown(r"\f(1;2)"), "1/2");
    }

    #[test]
    fn readings_and_circles() {
        assert_eq!(shown(r#"\* jc2 \* "Font:MS Mincho" \* hps12 \o\ad(\s\up 9(かん),漢)"#), "漢[かん 6]");
        assert_eq!(shown(r"\o\ac(○,3)"), "③");
        assert_eq!(shown(r"\o(a,/)"), "a/");
    }

    #[test]
    fn strange_formulas() {
        for text in ["", r"\", r"\f", r"\f(", r"\f(1", r"\s\up", r"\b\lc\", r"\*", r#"\* "a"#, ")(", r"\f((,),)", r"\a\co0()", r"\a\co99999999999(1)"] {
            shown(text);
        }
        shown(&r"\f(".repeat(50_000));
        shown(&"(".repeat(50_000));
        shown(&format!(r"\l({}", "(".repeat(50_000)));
        shown(&r"\s\up1(a)".repeat(20_000));
    }
}
