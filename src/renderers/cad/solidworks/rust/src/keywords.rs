//! Which views are on which sheet. The display data lists the views of all
//! sheets one after the other; how many each sheet has is in a list for search
//! programs.

/// The name of every sheet and the number of its views.
pub fn sheets(keywords: &[u8]) -> Vec<(String, usize)> {
    let text = String::from_utf8_lossy(keywords);
    let mut sheets = Vec::new();
    for part in text.split("<Sheet ").skip(1) {
        let Some((tag, rest)) = part.split_once('>') else { continue };
        if attribute(tag, "Type") != Some("Sheet") {
            continue;
        }
        let views = if tag.ends_with('/') { "" } else { rest.split("</Sheet>").next().unwrap_or_default() };
        sheets.push((plain(attribute(tag, "Name").unwrap_or_default()), views.matches("<View ").count()));
    }
    sheets
}

fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let value = tag.split(&format!("{name}=\"")).nth(1)?;
    value.split('"').next()
}

fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('&') {
        out.push_str(before);
        let entity = after.split_once(';');
        let letter = entity.and_then(|(name, _)| match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => {
                let number = name.strip_prefix('#')?;
                let code = number.strip_prefix('x').map_or_else(|| number.parse().ok(), |hex| u32::from_str_radix(hex, 16).ok());
                char::from_u32(code?)
            }
        });
        match letter.zip(entity) {
            Some((letter, (_, after))) => {
                out.push(letter);
                rest = after;
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out + rest
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_the_views_of_each_sheet() {
        let keywords = br#"<?xml version="1.0"?><Sheet id="1" Name="A &amp; B" Type="Sheet"><View id="2" Name="Front"/><View id="3" Name="Top"></View></Sheet>
            <Sheet id="4" Name="Format" Type="Other"><View id="5" Name="x"/></Sheet><Sheet id="6" Name="C&#228;" Type="Sheet"/>"#;
        assert_eq!(sheets(keywords), [("A & B".to_owned(), 2), ("C\u{e4}".to_owned(), 0)]);
        assert!(sheets(b"").is_empty());
    }
}
