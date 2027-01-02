//! The tags of an XML file, one after the other. The files have millions of
//! small ones and hardly any text.

pub struct Tag<'a> {
    /// Without the short name of its namespace.
    pub name: &'a [u8],
    pub is_end: bool,
    attributes: &'a [u8],
}

pub struct Tags<'a>(pub &'a [u8]);

fn find(data: &[u8], byte: u8) -> Option<usize> {
    data.iter().position(|b| *b == byte)
}

fn local(name: &[u8]) -> &[u8] {
    find(name, b':').map_or(name, |at| &name[at + 1..])
}

impl<'a> Iterator for Tags<'a> {
    type Item = Tag<'a>;

    fn next(&mut self) -> Option<Tag<'a>> {
        loop {
            let data = &self.0[find(self.0, b'<')? + 1..];
            if data.starts_with(b"!--") {
                let end = data.windows(3).position(|part| part == b"-->")?;
                self.0 = &data[end..];
                continue;
            }
            // A value can have this character in it.
            let mut quote = None;
            let end = data.iter().position(|byte| {
                match quote {
                    Some(open) if open == *byte => quote = None,
                    None if matches!(byte, b'"' | b'\'') => quote = Some(*byte),
                    _ => {}
                }
                *byte == b'>' && quote.is_none()
            })?;
            self.0 = &data[end..];
            let tag = &data[..end];
            if tag.starts_with(b"?") || tag.starts_with(b"!") {
                continue;
            }
            let (tag, is_end) = tag.strip_prefix(b"/").map_or((tag, false), |tag| (tag, true));
            let tag = tag.strip_suffix(b"/").unwrap_or(tag);
            let (name, attributes) = tag.split_at(tag.iter().position(u8::is_ascii_whitespace).unwrap_or(tag.len()));
            return Some(Tag { name: local(name), is_end, attributes });
        }
    }
}

impl<'a> Tag<'a> {
    /// The attributes and their values.
    pub fn attributes(&self) -> impl Iterator<Item = (&'a [u8], &'a [u8])> {
        let mut rest = self.attributes;
        std::iter::from_fn(move || {
            let (name, after) = rest.split_at(find(rest, b'=')?);
            let after = after[1..].trim_ascii_start();
            let (quote, after) = after.split_first()?;
            let end = find(after, *quote)?;
            rest = &after[end + 1..];
            Some((local(name.trim_ascii()), &after[..end]))
        })
    }

    pub fn get(&self, name: &str) -> Option<&'a [u8]> {
        self.attributes().find(|(key, _)| *key == name.as_bytes()).map(|(_, value)| value)
    }

    pub fn text(&self, name: &str) -> Option<String> {
        let text = String::from_utf8_lossy(self.get(name)?);
        Some(text.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"))
    }

    pub fn number(&self, name: &str) -> Option<u32> {
        std::str::from_utf8(self.get(name)?).ok()?.trim().parse().ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_tags_and_attributes() {
        let mut tags = Tags(b"<?xml?><!-- <no> --><m:a x = '1>' p:y=\"&lt;&amp;\"> text <b/></m:a><c");
        let a = tags.next().unwrap();
        assert_eq!((a.name, a.get("x"), a.text("y"), a.number("x")), (&b"a"[..], Some(&b"1>"[..]), Some("<&".into()), None));
        let b = tags.next().unwrap();
        assert_eq!((b.name, b.is_end), (&b"b"[..], false));
        assert!(tags.next().unwrap().is_end && tags.next().is_none());
    }
}
