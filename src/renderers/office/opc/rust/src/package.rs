//! A document: the archive, and what its parts are.

use std::borrow::Cow;
use std::cell::OnceCell;
use std::collections::HashMap;
use std::fmt;

use crate::properties::Properties;
use crate::relationships::Relationships;
use crate::tree::Tree;
use crate::xml::{self, Reader};
use crate::zip::{normal_name, Archive, PartError, PartStream};

/// Why a file is no package. [`fmt::Display`] gives the message for a person,
/// with the code of the engine contract in front.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenError {
    /// No bytes at all.
    Empty,
    /// A package inside a compound file: protected with a password.
    Encrypted,
    /// A compound file that is not a protected package: `doc`, `xls`, `ppt` and
    /// `msg`, whatever the name of the file says. Read it with `uniview-cfb`.
    OldBinary,
    /// Neither a zip archive nor a compound file.
    NotAPackage,
    /// A package without the parts that make it a document.
    Damaged,
}

impl fmt::Display for OpenError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Empty => "[empty] This file is empty.",
            Self::Encrypted => {
                "[password] This file is protected with a password. Open it in Office, remove the password and save it again."
            }
            Self::OldBinary => "[unsupported] This file is in the old binary format of Office.",
            Self::NotAPackage => "[unsupported] This is not an Office file. Its name may have the wrong ending.",
            Self::Damaged => "[damaged] This file is damaged or incomplete. Try to get a fresh copy of it.",
        })
    }
}

impl std::error::Error for OpenError {}

impl From<OpenError> for String {
    fn from(error: OpenError) -> Self {
        error.to_string()
    }
}

/// What kind of document a package is, whatever the name of the file says.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Word,
    Sheet,
    Slides,
}

const COMPOUND: [u8; 8] = [0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1];

/// An open package. Only the directory was read; parts are unpacked when they
/// are asked for and not kept, so callers keep what they need again.
#[derive(Debug)]
pub struct Package {
    bytes: Vec<u8>,
    archive: Archive,
    types: OnceCell<ContentTypes>,
}

#[derive(Debug, Default)]
struct ContentTypes {
    by_extension: HashMap<String, String>,
    by_part: HashMap<String, String>,
}

impl Package {
    pub fn open(bytes: Vec<u8>) -> Result<Self, OpenError> {
        if bytes.is_empty() {
            return Err(OpenError::Empty);
        }
        if bytes.starts_with(&COMPOUND) {
            return Err(if is_encrypted_package(&bytes) { OpenError::Encrypted } else { OpenError::OldBinary });
        }
        match Archive::open(&bytes) {
            Some(archive) => Ok(Self { bytes, archive, types: OnceCell::new() }),
            None if bytes.starts_with(b"PK") => Err(OpenError::Damaged),
            None => Err(OpenError::NotAPackage),
        }
    }

    /// The names of all parts.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.archive.names()
    }

    pub fn contains(&self, part: &str) -> bool {
        self.archive.contains(part)
    }

    /// The unpacked size the archive claims; a hint, not a promise.
    pub fn claimed_size(&self, part: &str) -> Option<usize> {
        self.archive.claimed_size(part)
    }

    /// The bytes of a part, such as a picture.
    pub fn read(&self, part: &str) -> Result<Cow<'_, [u8]>, PartError> {
        self.archive.read(&self.bytes, part)
    }

    /// Unpack a part piece by piece; for very large ones.
    pub fn stream(&self, part: &str) -> Result<PartStream<'_>, PartError> {
        self.archive.stream(&self.bytes, part)
    }

    /// The text of an XML part, or `None` if it is missing or unreadable.
    pub fn xml(&self, part: &str) -> Option<Cow<'_, str>> {
        self.read(part).ok().map(xml::decode)
    }

    /// An XML part as a tree, or `None` if it is missing or has no elements.
    pub fn tree(&self, part: &str) -> Option<Tree> {
        let tree = Tree::parse(self.xml(part)?);
        tree.root().is_some().then_some(tree)
    }

    /// What `part` refers to; empty if it refers to nothing. An empty name
    /// gives the relationships of the package itself.
    pub fn rels(&self, part: &str) -> Relationships {
        let (folder, name) = part.rsplit_once('/').map_or(("", part), |(folder, name)| (folder, name));
        let slash = if folder.is_empty() { "" } else { "/" };
        let rels = format!("{folder}{slash}_rels/{name}.rels");
        self.xml(&rels).map(|text| Relationships::parse(&text, part)).unwrap_or_default()
    }

    /// The content type of a part, such as `image/png`.
    pub fn content_type(&self, part: &str) -> Option<&str> {
        let types = self.types.get_or_init(|| self.read_types());
        let name = normal_name(part);
        let by_extension = || types.by_extension.get(name.rsplit_once('.')?.1);
        types.by_part.get(&name).or_else(by_extension).map(String::as_str)
    }

    fn read_types(&self) -> ContentTypes {
        let mut types = ContentTypes::default();
        let Some(text) = self.xml("[Content_Types].xml") else { return types };
        let mut reader = Reader::new(&text);
        reader.root();
        while let Some(tag) = reader.child(1) {
            let Some(content_type) = tag.attr("ContentType") else { continue };
            match (tag.name, tag.attr("Extension"), tag.attr("PartName")) {
                ("Default", Some(extension), _) => {
                    types.by_extension.insert(extension.to_ascii_lowercase(), content_type.into_owned());
                }
                ("Override", _, Some(part)) => {
                    types.by_part.insert(normal_name(&part), content_type.into_owned());
                }
                _ => {}
            }
        }
        types
    }

    /// The part the document starts with, such as `word/document.xml`.
    pub fn main_part(&self) -> Option<String> {
        let rels = self.rels("");
        let named = rels.first("officeDocument").and_then(|r| r.part()).filter(|part| self.contains(part));
        if let Some(part) = named {
            return Some(part.to_string());
        }
        // The relationship is missing or wrong: look for the part itself.
        let is_main = |part: &&str| {
            let usual = ["word/document.xml", "xl/workbook.xml", "ppt/presentation.xml"];
            usual.contains(&normal_name(part).as_str()) || self.content_type(part).is_some_and(|t| t.ends_with(".main+xml"))
        };
        self.names().find(is_main).map(str::to_string)
    }

    /// What kind of document this is, from its content.
    pub fn kind(&self) -> Option<Kind> {
        let main = self.main_part()?;
        let content_type = self.content_type(&main).unwrap_or("");
        let told = |word: &str| content_type.contains(word);
        // Templates and macro files have types of their own (ms-word.template…).
        if told("wordprocessingml") || told("ms-word") {
            return Some(Kind::Word);
        }
        if told("spreadsheetml") || told("ms-excel") {
            return Some(Kind::Sheet);
        }
        if told("presentationml") || told("ms-powerpoint") {
            return Some(Kind::Slides);
        }
        match xml::Reader::new(&self.xml(&main)?).root()?.name {
            "document" => Some(Kind::Word),
            "workbook" => Some(Kind::Sheet),
            "presentation" => Some(Kind::Slides),
            _ => None,
        }
    }

    /// Title, author and the like. Empty fields where the file says nothing.
    pub fn properties(&self) -> Properties {
        let rels = self.rels("");
        let part = |kind: &str, usual: &str| {
            let named = rels.first(kind).and_then(|r| r.part()).map(str::to_string);
            self.xml(&named.unwrap_or_else(|| usual.to_string())).map(Cow::into_owned)
        };
        Properties::parse(
            part("core-properties", "docProps/core.xml").as_deref().unwrap_or(""),
            part("extended-properties", "docProps/app.xml").as_deref().unwrap_or(""),
        )
    }
}

/// Whether a compound file holds a protected package. Its directory is not
/// read; the name of the stream, in UTF-16, is found anywhere in the file.
fn is_encrypted_package(bytes: &[u8]) -> bool {
    let name: Vec<u8> = "EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes).collect();
    memchr::memmem::find(bytes, &name).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{zip, Random};

    const TYPES: &str = "<Types xmlns='http://schemas.openxmlformats.org/package/2006/content-types'>\
        <Default Extension='PNG' ContentType='image/png'/>\
        <Override PartName='/ppt/Deck.xml' ContentType='application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml'/>\
        </Types>";
    const RELS: &str = "<Relationships xmlns='http://schemas.openxmlformats.org/package/2006/relationships'>\
        <Relationship Id='1' Type='http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument' Target='ppt/deck.xml'/>\
        </Relationships>";

    fn deck() -> Vec<u8> {
        zip(&[("[Content_Types].xml", TYPES), ("_rels/.rels", RELS), ("ppt/deck.xml", "<x/>"), ("ppt/a.png", "")])
    }

    #[test]
    fn knows_its_parts() {
        let package = Package::open(deck()).unwrap();
        assert_eq!(package.main_part().as_deref(), Some("ppt/deck.xml"));
        assert_eq!(package.kind(), Some(Kind::Slides));
        assert_eq!(package.content_type("ppt/a.png"), Some("image/png"));
        assert_eq!(package.content_type("ppt/a.bin"), None);
        assert_eq!(package.rels("ppt/deck.xml").iter().count(), 0);
        assert!(package.tree("ppt/deck.xml").is_some() && package.tree("ppt/a.png").is_none());
    }

    #[test]
    fn finds_the_main_part_without_relationships() {
        let w = "xmlns:w='http://schemas.openxmlformats.org/wordprocessingml/2006/main'";
        let package = Package::open(zip(&[("Word\\Document.xml", &format!("<w:document {w}/>"))])).unwrap();
        assert_eq!(package.main_part().as_deref(), Some("Word/Document.xml"));
        assert_eq!(package.kind(), Some(Kind::Word));
        let package = Package::open(zip(&[("[Content_Types].xml", TYPES), ("ppt/deck.xml", "")])).unwrap();
        assert_eq!(package.kind(), Some(Kind::Slides));
        assert_eq!(Package::open(zip(&[("a", "b")])).unwrap().kind(), None);
    }

    #[test]
    fn says_why_a_file_cannot_be_opened() {
        let error = |bytes: &[u8]| Package::open(bytes.to_vec()).unwrap_err();
        assert_eq!(error(b""), OpenError::Empty);
        assert_eq!(error(b"%PDF-1.7"), OpenError::NotAPackage);
        assert_eq!(error(b"PK\x03\x04"), OpenError::Damaged);
        assert_eq!(error(&COMPOUND), OpenError::OldBinary);
        let name: Vec<u8> = "EncryptedPackage".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(error(&[&COMPOUND[..], &[0; 99], &name].concat()), OpenError::Encrypted);
        assert!(OpenError::Encrypted.to_string().starts_with("[password] "));
    }

    #[test]
    fn survives_damage() {
        let (bytes, mut random) = (deck(), Random(5));
        for _ in 0..5_000 {
            let Ok(package) = Package::open(random.damaged(&bytes)) else { continue };
            let _ = (package.kind(), package.properties(), package.content_type("ppt/a.png"));
            for name in package.names() {
                let _ = (package.tree(name), package.rels(name));
            }
        }
    }
}
