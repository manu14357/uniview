//! Title, author and the other things a file says about itself.

use crate::xml::{parse_int, Reader};

/// Empty strings are left out (`None`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Properties {
    pub title: Option<String>,
    pub subject: Option<String>,
    pub author: Option<String>,
    pub last_modified_by: Option<String>,
    pub keywords: Option<String>,
    pub description: Option<String>,
    /// As written, such as `2024-05-01T09:30:00Z`.
    pub created: Option<String>,
    pub modified: Option<String>,
    /// The program that wrote the file, such as `Microsoft Office PowerPoint`.
    pub application: Option<String>,
    pub company: Option<String>,
    /// How many pages Word counted when it last saved the file.
    pub pages: Option<u32>,
}

impl Properties {
    /// From the text of `docProps/core.xml` and `docProps/app.xml`.
    pub fn parse(core: &str, app: &str) -> Self {
        let mut found = Self::default();
        for text in [core, app] {
            let mut reader = Reader::new(text);
            reader.root();
            while let Some(tag) = reader.child(1) {
                let field = match tag.name {
                    "title" => &mut found.title,
                    "subject" => &mut found.subject,
                    "creator" => &mut found.author,
                    "lastModifiedBy" => &mut found.last_modified_by,
                    "keywords" => &mut found.keywords,
                    "description" => &mut found.description,
                    "created" => &mut found.created,
                    "modified" => &mut found.modified,
                    "Application" => &mut found.application,
                    "Company" => &mut found.company,
                    "Pages" => {
                        found.pages = parse_int(&reader.text()).and_then(|n| u32::try_from(n).ok());
                        continue;
                    }
                    _ => continue,
                };
                let text = reader.text();
                let text = text.trim();
                *field = (!text.is_empty()).then(|| text.to_string());
            }
        }
        found
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_both_parts() {
        let core = "<cp:coreProperties xmlns:cp='c' xmlns:dc='d'><dc:title> A &amp; B </dc:title>\
            <dc:creator>Someone</dc:creator><cp:keywords/><dcterms:created>2024-05-01T09:30:00Z</dcterms:created></cp:coreProperties>";
        let app = "<Properties><Application>UniView</Application><Pages>12</Pages><Company> </Company></Properties>";
        let found = Properties::parse(core, app);
        assert_eq!(found.title.as_deref(), Some("A & B"));
        assert_eq!(found.author.as_deref(), Some("Someone"));
        assert_eq!(found.created.as_deref(), Some("2024-05-01T09:30:00Z"));
        assert_eq!((found.keywords, found.company), (None, None));
        assert_eq!((found.application.as_deref(), found.pages), (Some("UniView"), Some(12)));
        assert_eq!(Properties::parse("", "junk"), Properties::default());
    }
}
