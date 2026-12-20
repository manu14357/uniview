//! Cells and formulas as OpenDocument writes them: `$'My sheet'.$A$1:.B2`.

use crate::grid::Range;

/// CSS pixels of a length such as `2.5cm`.
pub fn length(text: &str) -> Option<f64> {
    let text = text.trim();
    let at = text.find(|c: char| c.is_ascii_alphabetic() || c == '%').unwrap_or(text.len());
    let number = text[..at].trim().parse::<f64>().ok().filter(|n| n.is_finite())?;
    let unit = match &text[at..] {
        "cm" => 96.0 / 2.54,
        "mm" => 96.0 / 25.4,
        "in" | "inch" => 96.0,
        "pt" => 96.0 / 72.0,
        "pc" => 16.0,
        "px" => 1.0,
        _ => return None,
    };
    Some(number * unit)
}

/// Where the quoted parts of a text are not, `c` is looked for.
fn split_at(text: &str, wanted: char) -> Option<(&str, &str)> {
    let mut quoted = false;
    let at = text.char_indices().find(|&(_, c)| {
        quoted ^= c == '\'';
        !quoted && c == wanted
    })?;
    Some((&text[..at.0], &text[at.0 + wanted.len_utf8()..]))
}

/// The name of the sheet, which may be empty, and the cell behind it.
fn corner(text: &str) -> (String, &str) {
    let Some((sheet, cell)) = split_at(text, '.') else { return (String::new(), text) };
    let sheet = sheet.trim_start_matches('$');
    let name = sheet.strip_prefix('\'').and_then(|name| name.strip_suffix('\'')).unwrap_or(sheet);
    (name.replace("''", "'"), cell)
}

/// A range and the sheet it is in; the name is empty when none is given.
pub fn range(text: &str) -> Option<(String, Range)> {
    let (from, to) = split_at(text.trim(), ':').unwrap_or((text.trim(), ""));
    let (sheet, from) = corner(from);
    let to = if to.is_empty() { from } else { corner(to).1 };
    Some((sheet, Range::parse(&format!("{from}:{to}"))?))
}

/// The ranges of a list with spaces between them.
pub fn ranges(text: &str) -> Vec<Range> {
    let mut quoted = false;
    let parts = text.split(|c| {
        quoted ^= c == '\'';
        !quoted && c == ' '
    });
    parts.filter_map(|part| range(part).map(|(_, range)| range)).collect()
}

/// A place as links in other workbooks name it: `'My sheet'!A1:B2`.
pub fn excel_place(text: &str) -> String {
    let (from, to) = split_at(text, ':').unwrap_or((text, ""));
    let (sheet, from) = corner(from);
    let to = if to.is_empty() { String::new() } else { format!(":{}", corner(to).1) };
    match sheet.as_str() {
        "" => format!("{from}{to}"),
        _ => format!("'{}'!{from}{to}", sheet.replace('\'', "''")),
    }
}

/// A formula as Excel writes it: `[.A1]` becomes `A1`, semicolons commas.
pub fn formula(text: &str) -> String {
    let text = text.strip_prefix("of:").unwrap_or(text);
    let mut out = String::new();
    let (mut quoted, mut reference) = (false, None::<String>);
    for c in text.strip_prefix('=').unwrap_or(text).chars() {
        match (&mut reference, c) {
            (Some(inside), ']') => {
                out.push_str(&excel_place(inside));
                reference = None;
            }
            (Some(inside), c) => inside.push(c),
            (None, '[') if !quoted => reference = Some(String::new()),
            (None, ';') if !quoted => out.push(','),
            (None, c) => {
                quoted ^= c == '"';
                out.push(c);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges_of_sheets() {
        let ab = Range { r0: 0, c0: 0, r1: 1, c1: 1 };
        assert_eq!(range("$Sheet1.$A$1:.$B$2"), Some(("Sheet1".into(), ab)));
        assert_eq!(range("'it''s: 1.5'.A1:'it''s: 1.5'.B2"), Some(("it's: 1.5".into(), ab)));
        assert_eq!(range("A1:B2"), Some((String::new(), ab)));
        assert_eq!(range("Sheet1.A1"), Some(("Sheet1".into(), Range::cell(0, 0))));
        assert_eq!(range("Sheet1.#REF!"), None);
        assert_eq!(ranges("'a b'.A1:'a b'.B2 One.C3"), [ab, Range::cell(2, 2)]);
    }

    #[test]
    fn formulas() {
        assert_eq!(formula("of:=IF([.A1]>[$Two.B$2];\"a;[b]\";SUM([.A1:.B2]))"), "IF(A1>'Two'!B$2,\"a;[b]\",SUM(A1:B2))");
    }

    #[test]
    fn lengths() {
        assert_eq!(length("1in"), Some(96.0));
        assert_eq!(length("2.54cm").map(f64::round), Some(96.0));
        assert_eq!(length("-72pt"), Some(-96.0));
        assert_eq!([length("120%"), length(""), length("cm")], [None; 3]);
    }
}
