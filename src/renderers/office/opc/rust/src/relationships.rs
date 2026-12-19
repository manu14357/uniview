//! What a part refers to: other parts of the package, and things outside.

use crate::xml::{Ns, Reader};

/// Where a relationship leads. External targets are kept apart so that nobody
/// loads one by mistake: they may only ever become a link the person clicks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Target {
    /// The name of a part, ready for [`Package::read`](crate::Package::read).
    Part(String),
    /// An address outside the file, exactly as it was written. Check its
    /// scheme with [`is_safe_link`] before making it a link.
    External(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Relationship {
    pub id: String,
    /// The last word of its type, the same in strict and transitional files:
    /// `slideLayout`, `image`, `hyperlink`, `officeDocument`, …
    pub kind: String,
    pub target: Target,
}

impl Relationship {
    /// The part it leads to, if it is one of this package.
    pub fn part(&self) -> Option<&str> {
        match &self.target {
            Target::Part(name) => Some(name),
            Target::External(_) => None,
        }
    }

    pub fn external(&self) -> Option<&str> {
        match &self.target {
            Target::Part(_) => None,
            Target::External(address) => Some(address),
        }
    }
}

/// All relationships of one part. Empty if it has none.
#[derive(Clone, Debug, Default)]
pub struct Relationships {
    list: Vec<Relationship>,
}

impl Relationships {
    /// Read a `.rels` part; `source` is the part it belongs to (empty for the
    /// package itself), which relative targets start from.
    pub fn parse(text: &str, source: &str) -> Self {
        let folder = source.rfind('/').map_or("", |at| &source[..at]);
        let mut reader = Reader::new(text);
        let mut list = Vec::new();
        if reader.root().is_some() {
            while let Some(tag) = reader.child(1) {
                if tag.name != "Relationship" || !matches!(tag.ns, Ns::PackageRelationships | Ns::None | Ns::Other) {
                    continue;
                }
                let (Some(id), Some(target)) = (tag.attr("Id"), tag.attr("Target")) else { continue };
                let kind = tag.attr("Type").unwrap_or_default();
                let kind = kind.trim_end_matches('/');
                let kind = kind.rsplit('/').next().unwrap_or(kind).to_string();
                let external = tag.attr("TargetMode").is_some_and(|mode| mode.eq_ignore_ascii_case("External"));
                let target = match external || has_scheme(&target) {
                    true => Target::External(target.into_owned()),
                    false => Target::Part(resolve(folder, &target)),
                };
                list.push(Relationship { id: id.into_owned(), kind, target });
            }
        }
        Self { list }
    }

    pub fn get(&self, id: &str) -> Option<&Relationship> {
        self.list.iter().find(|r| r.id == id)
    }

    /// The part the relationship `id` leads to.
    pub fn part(&self, id: &str) -> Option<&str> {
        self.get(id)?.part()
    }

    /// The first relationship of this kind, for things a part has one of.
    pub fn first(&self, kind: &str) -> Option<&Relationship> {
        self.list.iter().find(|r| r.kind == kind)
    }

    pub fn iter(&self) -> std::slice::Iter<'_, Relationship> {
        self.list.iter()
    }
}

impl<'a> IntoIterator for &'a Relationships {
    type Item = &'a Relationship;
    type IntoIter = std::slice::Iter<'a, Relationship>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// `http:`, `mailto:`, `file:` and so on, also when the file forgot to say
/// that the target is external.
fn has_scheme(target: &str) -> bool {
    let end = target.find([':', '/', '\\', '#', '?']);
    end.is_some_and(|end| {
        end > 1 && target[end..].starts_with(':') && target[..end].bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
    })
}

/// The part name `target` means, seen from `folder`. Never leaves the package.
pub fn resolve(folder: &str, target: &str) -> String {
    let target = target.split(['#', '?']).next().unwrap_or("").replace('\\', "/");
    let mut path: Vec<&str> = Vec::new();
    if !target.starts_with('/') {
        path.extend(folder.split('/').filter(|step| !step.is_empty()));
    }
    for step in target.split('/') {
        match step {
            "" | "." => {}
            ".." => drop(path.pop()),
            _ => path.push(step),
        }
    }
    path.join("/")
}

/// Whether a viewer may open this address when a person clicks it: web pages
/// and mail, never scripts, local files or programs.
pub fn is_safe_link(address: &str) -> bool {
    let address = address.trim_start();
    let scheme = address.split(':').next().unwrap_or("");
    address.len() > scheme.len() && ["http", "https", "mailto"].iter().any(|safe| scheme.eq_ignore_ascii_case(safe))
}

#[cfg(test)]
mod tests {
    use super::*;

    const OFFICE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

    #[test]
    fn keeps_parts_and_addresses_apart() {
        let text = format!(
            "<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'>\
             <Relationship Id='a' Type='{OFFICE}/slideLayout' Target='../slideLayouts/slideLayout1.xml'/>\
             <Relationship Id='b' Type='http://purl.oclc.org/ooxml/officeDocument/relationships/image' Target='/ppt/media/a.png'/>\
             <Relationship Id='c' Type='{OFFICE}/hyperlink' Target='https://example.com/?a=1&amp;b=2' TargetMode='External'/>\
             <Relationship Id='d' Type='{OFFICE}/hyperlink' Target='mailto:a@example.com'/>\
             <Relationship Id='e' Type='{OFFICE}/image' Target='file:///C:/x.png' TargetMode='external'/>\
             <Relationship Type='{OFFICE}/image' Target='no id'/></Relationships>"
        );
        let rels = Relationships::parse(&text, "ppt/slides/slide1.xml");
        assert_eq!(rels.iter().count(), 5);
        assert_eq!(rels.first("slideLayout").unwrap().part(), Some("ppt/slideLayouts/slideLayout1.xml"));
        assert_eq!((rels.get("b").unwrap().kind.as_str(), rels.part("b")), ("image", Some("ppt/media/a.png")));
        assert_eq!(rels.get("c").unwrap().external(), Some("https://example.com/?a=1&b=2"));
        assert_eq!(rels.get("d").unwrap().external(), Some("mailto:a@example.com"));
        assert_eq!(rels.part("e"), None);
        assert!(rels.get("x").is_none());
    }

    #[test]
    fn targets_stay_inside_the_package() {
        assert_eq!(resolve("ppt/slides", "../media/a.png"), "ppt/media/a.png");
        assert_eq!(resolve("ppt", "slides\\slide1.xml"), "ppt/slides/slide1.xml");
        assert_eq!(resolve("ppt/slides", "../../../../etc/passwd"), "etc/passwd");
        assert_eq!(resolve("", "./word/document.xml#top"), "word/document.xml");
        assert_eq!(resolve("ppt", "#slide"), "ppt");
    }

    #[test]
    fn only_web_and_mail_links_are_safe() {
        for address in ["https://example.com", "HTTP://example.com", " mailto:a@example.com"] {
            assert!(is_safe_link(address));
        }
        for address in ["javascript:alert(1)", "file:///C:/a.exe", "vbscript:x", "http", "", "\\\\server\\share", "ppaction://x"] {
            assert!(!is_safe_link(address));
        }
    }
}
