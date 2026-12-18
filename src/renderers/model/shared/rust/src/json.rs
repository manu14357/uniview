//! The little JSON the viewer needs, without a serializer in every engine.

use std::fmt::Write;

pub(crate) fn string(out: &mut String, value: &str) {
    out.push('"');
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => write!(out, "\\u{:04x}", c as u32).expect("writing to a string"),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// JSON has no infinity or NaN; a broken number becomes 0.
pub(crate) fn number(out: &mut String, value: f64) {
    let value = if value.is_finite() { value } else { 0.0 };
    write!(out, "{value}").expect("writing to a string");
}

pub(crate) fn list<T>(out: &mut String, items: impl IntoIterator<Item = T>, mut each: impl FnMut(&mut String, T)) {
    out.push('[');
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        each(out, item);
    }
    out.push(']');
}

#[cfg(test)]
mod tests {
    #[test]
    fn escapes_names() {
        let mut out = String::new();
        super::string(&mut out, "a\"b\\c\n\u{e9}");
        assert_eq!(out, "\"a\\\"b\\\\c\\u000a\u{e9}\"");
    }
}
