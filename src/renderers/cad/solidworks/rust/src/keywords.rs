//! How many views there should be. A drawing can be saved without what some of
//! them show, but a list for search programs has all.

/// The name of every sheet and the number of its views.
pub fn sheets(keywords: &[u8]) -> Vec<(String, usize)> {
    let text = String::from_utf8_lossy(keywords);
    let mut sheets = Vec::new();
    for part in text.split("<Sheet ").skip(1) {
        let Some((tag, rest)) = part.split_once('>') else { continue };
        let views = if tag.ends_with('/') { "" } else { rest.split("</Sheet>").next().unwrap_or_default() };
        sheets.push((plain(attribute(tag, "Name").unwrap_or_default()), views.matches("<View ").count()));
    }
    sheets
}

/// The texts of all notes, but not the scales that SolidWorks adds to views and
/// mostly does not show.
pub fn notes(keywords: &[u8]) -> Vec<String> {
    let text = String::from_utf8_lossy(keywords);
    let notes = text.split("<Note>").skip(1).filter_map(|rest| Some(plain(rest.split_once("</Note>")?.0)));
    notes.filter(|note| !note.trim_start().starts_with("SCALE")).collect()
}

/// How many notes have no line in common with these texts, which are what is
/// drawn. Spaces and signs do not count: signs can be drawn in another way.
pub fn missing(notes: &[String], texts: &[String]) -> usize {
    let letters = |text: &str| text.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect::<String>();
    let drawn = letters(&texts.concat());
    let is_missing = |note: &&String| {
        let mut lines = note.lines().map(letters).filter(|line| line.chars().count() > 1).peekable();
        lines.peek().is_some() && !lines.any(|line| drawn.contains(&line))
    };
    notes.iter().filter(is_missing).count()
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
    fn finds_the_notes_that_are_not_drawn() {
        let keywords = b"<Note>M3 Clearance\r\n2 places</Note><Note>SCALE 1 : 1</Note><Note>A &amp; B<MOD-DIAM></Note><Note>A</Note><Note>Not here</Note><Note>";
        let notes = notes(keywords);
        assert_eq!(notes.len(), 4);
        assert_eq!(missing(&notes, &["Clearance M3  clear".into(), "ance".into(), "a&b".into(), " mod-diam".into()]), 1);
        assert_eq!(missing(&notes, &[]), 3);
        assert_eq!(missing(&[], &[]), 0);
    }

    #[test]
    fn counts_the_views_of_each_sheet() {
        let keywords = br#"<?xml version="1.0"?><Sheet id="1" Name="A &amp; B" Type="Sheet"><View id="2" Name="Front"/><View id="3" Name="Top"></View></Sheet>
            <Sheet id="6" Name="C&#228;" Type="Sheet"/>"#;
        assert_eq!(sheets(keywords), [("A & B".to_owned(), 2), ("C\u{e4}".to_owned(), 0)]);
        assert!(sheets(b"").is_empty());
    }
}
