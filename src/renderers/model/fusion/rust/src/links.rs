//! Which files a design takes parts from, from a small JSON file next to it.

/// As far as it matters here: numbers and the like are left out.
enum Json {
    Text(String),
    List(Vec<Json>),
    Map(Vec<(String, Json)>),
    Other,
}

struct Reader<'a> {
    text: &'a str,
    at: usize,
}

impl Reader<'_> {
    fn next(&mut self) -> Option<u8> {
        let rest = &self.text.as_bytes()[self.at..];
        self.at += rest.iter().position(|b| !b.is_ascii_whitespace())?;
        self.text.as_bytes().get(self.at).copied()
    }

    fn take(&mut self, wanted: u8) -> bool {
        let found = self.next() == Some(wanted);
        self.at += usize::from(found);
        found
    }

    fn text(&mut self) -> Option<String> {
        self.take(b'"').then_some(())?;
        let mut text = String::new();
        loop {
            let rest = &self.text[self.at..];
            let end = rest.find(['"', '\\'])?;
            text.push_str(&rest[..end]);
            self.at += end + 1;
            if rest.as_bytes()[end] == b'"' {
                return Some(text);
            }
            let kind = rest[end + 1..].chars().next()?;
            self.at += kind.len_utf8();
            match kind {
                'u' => {
                    let code = u32::from_str_radix(self.text.get(self.at..self.at + 4)?, 16).ok()?;
                    self.at += 4;
                    text.push(char::from_u32(code).unwrap_or('?'));
                }
                'n' | 't' | 'r' | 'b' | 'f' => text.push(' '),
                other => text.push(other),
            }
        }
    }

    fn value(&mut self, depth: u32) -> Option<Json> {
        if depth > 32 {
            return None;
        }
        match self.next()? {
            b'"' => self.text().map(Json::Text),
            b'[' => {
                self.at += 1;
                let mut list = Vec::new();
                while !self.take(b']') {
                    list.push(self.value(depth + 1)?);
                    self.take(b',');
                }
                Some(Json::List(list))
            }
            b'{' => {
                self.at += 1;
                let mut map = Vec::new();
                while !self.take(b'}') {
                    let name = self.text()?;
                    self.take(b':').then_some(())?;
                    map.push((name, self.value(depth + 1)?));
                    self.take(b',');
                }
                Some(Json::Map(map))
            }
            _ => {
                let rest = &self.text.as_bytes()[self.at..];
                let size = rest.iter().position(|b| b",]} \r\n\t".contains(b)).unwrap_or(rest.len());
                self.at += size;
                (size > 0).then_some(Json::Other)
            }
        }
    }
}

impl Json {
    fn read(data: &[u8]) -> Option<Self> {
        Reader { text: std::str::from_utf8(data).ok()?, at: 0 }.value(0)
    }

    fn get(&self, name: &str) -> Option<&Self> {
        match self {
            Self::Map(map) => map.iter().find(|entry| entry.0 == name).map(|entry| &entry.1),
            _ => None,
        }
    }

    fn list(&self) -> &[Self] {
        if let Self::List(list) = self { list } else { &[] }
    }

    fn text(&self) -> Option<&str> {
        if let Self::Text(text) = self { Some(text) } else { None }
    }
}

/// The file of an archive with several designs that is the model.
pub fn root(manifest: &[u8]) -> Option<String> {
    Json::read(manifest)?.get("root")?.text().map(str::to_owned)
}

#[derive(Debug, Default, PartialEq)]
pub struct Links {
    /// The name of the design itself.
    pub name: Option<String>,
    /// The name of each link, the file it leads to and the name of that.
    pub links: Vec<(String, String, String)>,
}

pub fn read(data: &[u8]) -> Links {
    let Some(json) = Json::read(data) else { return Links::default() };
    let designs = json.get("designs").map_or(&[][..], Json::list);
    let shown = |design: &Json| design.get("displayName").and_then(Json::text).filter(|name| !name.is_empty()).map(str::to_owned);
    let link = |reference: &Json| {
        let file = reference.get("relativePath")?.text()?;
        let role = reference.get("properties")?.list().iter().find_map(|one| one.get("neutronRole")?.get("value")?.text())?;
        let name = designs.iter().find(|design| design.get("targetFileName").and_then(Json::text) == Some(file)).and_then(shown);
        Some((role.to_owned(), file.to_owned(), name.unwrap_or_default()))
    };
    let links = json.get("references").map_or(&[][..], Json::list).iter().filter_map(link).collect();
    Links { name: designs.first().and_then(shown), links }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_files_of_links() {
        let text = r#" {"a":-1.5e3, "designs":[{"targetFileName":"1.f3d","displayName":"Car"},{"targetFileName":"2.f3d","displayName":"W \"1A"}],
            "references":[{"relativePath":"2.f3d","type":"XREF","properties":[{"neutronRole":{"value":"r1"}},{}]},{"relativePath":"3.f3d"}]}"#;
        let links = read(text.as_bytes());
        assert_eq!(links.name.as_deref(), Some("Car"));
        assert_eq!(links.links, [("r1".to_owned(), "2.f3d".to_owned(), "W \"1A".to_owned())]);
        assert_eq!(root(br#"{"root":"1.f3d"}"#).as_deref(), Some("1.f3d"));
    }

    #[test]
    fn survives_broken_text() {
        let deep = "[".repeat(100_000);
        for text in ["", "{", "{\"a", "[1,", "[}", "\"\\", "{\"designs\":[\"\\u12", &deep] {
            assert_eq!(read(text.as_bytes()), Links::default());
        }
    }
}
