//! Office documents, SolidWorks files since 2015, FreeCAD and OpenDocument: all keep their properties as XML.

use std::io::{Read, Seek};

use quick_xml::events::Event;
use quick_xml::Reader;
use uniview_solidworks::container::Container;

use super::{time_of, Groups, CUSTOM, DOCUMENT};

/// No list of properties is larger.
const LARGEST: u64 = 8 << 20;

/// The elements of Office, OpenDocument and FreeCAD, without their prefixes, and what they are.
const NAMES: [(&str, &str); 24] = [
    ("title", "Title"),
    ("subject", "Subject"),
    ("creator", "Author"),
    ("initial-creator", "Author"),
    ("lastModifiedBy", "Last saved by"),
    ("keywords", "Keywords"),
    ("keyword", "Keywords"),
    ("description", "Comments"),
    ("category", "Category"),
    ("contentStatus", "Status"),
    ("revision", "Revision"),
    ("version", "Version"),
    ("created", "Created"),
    ("creation-date", "Created"),
    ("modified", "Last saved"),
    ("date", "Last saved"),
    ("lastPrinted", "Printed"),
    ("Application", "Program"),
    ("generator", "Program"),
    ("Company", "Company"),
    ("Manager", "Manager"),
    ("Pages", "Pages"),
    ("Words", "Words"),
    ("Slides", "Slides"),
];

/// Calls `found` with the name, the value of the attribute `name`, and the text of each element that has no others in it.
fn leaves(xml: &str, mut found: impl FnMut(&str, Option<&str>, &str)) {
    let mut reader = Reader::from_str(xml);
    let mut open: Vec<(String, Option<String>)> = Vec::new();
    let mut text = String::new();
    let own = |element: &quick_xml::events::BytesStart| {
        let name = String::from_utf8_lossy(element.local_name().as_ref()).into_owned();
        let label = ["name", "value"].iter().find_map(|key| element.try_get_attribute(key).ok().flatten());
        (name, label.and_then(|label| label.unescape_value().ok()).map(|label| label.into_owned()))
    };
    loop {
        match reader.read_event() {
            Ok(Event::Start(element)) => {
                open.push(own(&element));
                text.clear();
            }
            Ok(Event::Empty(element)) => {
                let (name, label) = own(&element);
                let above = open.last().and_then(|(_, label)| label.clone());
                found(&name, above.as_deref(), label.as_deref().unwrap_or_default());
            }
            Ok(Event::Text(part)) => text.push_str(&part.decode().unwrap_or_default()),
            Ok(Event::GeneralRef(part)) => match part.resolve_char_ref() {
                Ok(Some(letter)) => text.push(letter),
                _ => text.push_str(quick_xml::escape::resolve_predefined_entity(&part.decode().unwrap_or_default()).unwrap_or_default()),
            },
            Ok(Event::CData(part)) => text.push_str(&String::from_utf8_lossy(&part)),
            Ok(Event::End(_)) => {
                let Some((name, label)) = open.pop() else { return };
                // The name of a property is at the element around its value.
                let label = label.or_else(|| open.last().and_then(|(_, label)| label.clone()));
                found(&name, label.as_deref(), &text);
                text.clear();
            }
            Ok(Event::Eof) | Err(_) => return,
            _ => {}
        }
    }
}

/// The properties that all documents can have.
fn document(xml: &str, groups: &mut Groups) {
    leaves(xml, |name, _, text| {
        let Some((_, label)) = NAMES.iter().find(|(own, _)| *own == name) else { return };
        // SolidWorks names its maker as the company of each file, and adds the names of all who saved it before.
        if text.starts_with("Dassault") || groups.has(DOCUMENT, label) {
            return;
        }
        match time_of(text).filter(|_| matches!(*label, "Created" | "Last saved" | "Printed")) {
            Some(at) => groups.time(DOCUMENT, label, at),
            None => groups.add(DOCUMENT, label, text),
        }
    });
}

/// What the user has added, as `<property name="Material"><vt:lpwstr>Steel</vt:lpwstr></property>`.
fn custom(xml: &str, title: &'static str, groups: &mut Groups) {
    leaves(xml, |name, label, text| {
        if name != "property" && name != "propertySection" && !name.starts_with("propertyName") {
            if let Some(label) = label {
                groups.add(title, label, text);
            }
        }
    });
}

/// What SolidWorks itself writes, as `SW-Material`: only what is not said elsewhere.
fn solidworks_own(xml: &str, groups: &mut Groups) {
    leaves(xml, |name, label, text| {
        let Some(label) = label.and_then(|label| label.strip_prefix("SW-")).filter(|_| name != "property") else { return };
        let label = label.split('@').next().unwrap_or(label);
        if matches!(label, "Material" | "Mass" | "Density" | "Volume" | "Surface Area" | "Title" | "Subject" | "Author" | "Keywords" | "Comments" | "Configuration Name") {
            groups.add("SolidWorks", label, text);
        }
    });
}

pub fn solidworks(data: &[u8], groups: &mut Groups) -> Option<()> {
    let file = Container::open(data)?;
    let mut with = |name: &str, use_it: &mut dyn FnMut(&str, &mut Groups)| {
        if let Some(stream) = file.stream("docProps", name) {
            use_it(&String::from_utf8_lossy(&stream), groups);
        }
    };
    with("core.xml", &mut document);
    with("app.xml", &mut document);
    with("custom.xml", &mut |xml, groups| custom(xml, CUSTOM, groups));
    with("Config-0-Properties.xml", &mut |xml, groups| custom(xml, "Configuration", groups));
    with("ISolidWorksInformation.xml", &mut solidworks_own);
    Some(())
}

pub fn archive(file: impl Read + Seek, groups: &mut Groups) -> Option<()> {
    let mut archive = zip::ZipArchive::new(file).ok()?;
    let mut read = |name: &str| {
        let mut text = Vec::new();
        archive.by_name(name).ok()?.take(LARGEST).read_to_end(&mut text).ok()?;
        Some(String::from_utf8_lossy(&text).into_owned())
    };
    for name in ["docProps/core.xml", "docProps/app.xml", "meta.xml"] {
        if let Some(xml) = read(name) {
            document(&xml, groups);
        }
    }
    if let Some(xml) = read("docProps/custom.xml") {
        custom(&xml, CUSTOM, groups);
    }
    if let Some(xml) = read("Document.xml") {
        freecad(&xml, groups);
    }
    Some(())
}

/// As `<Property name="CreatedBy"><String value="…"/></Property>`, before the objects.
fn freecad(xml: &str, groups: &mut Groups) {
    let start = xml.find("<Objects").map_or(xml, |end| &xml[..end]);
    leaves(start, |name, label, text| {
        let label = match (name, label) {
            ("String", Some("CreatedBy")) => "Author",
            ("String", Some("LastModifiedBy")) => "Last saved by",
            ("String", Some(label @ ("Comment" | "Company" | "Label" | "License" | "Id"))) => label,
            ("String", Some("CreationDate")) => return groups.time(DOCUMENT, "Created", time_of(text).unwrap_or(0)),
            ("String", Some("LastModifiedDate")) => return groups.time(DOCUMENT, "Last saved", time_of(text).unwrap_or(0)),
            _ => return,
        };
        groups.add(DOCUMENT, label, text);
    });
}

#[cfg(test)]
mod tests {
    use super::super::tests::text;
    use super::*;

    #[test]
    fn reads_office_and_custom_properties() {
        let mut groups = Groups::default();
        document(r#"<cp:coreProperties xmlns:cp="a" xmlns:dc="b" xmlns:dcterms="c"><dc:title>Pump &amp; motor</dc:title><dc:creator>Ada</dc:creator><cp:keywords/><dcterms:created>2024-01-21T23:11:26Z</dcterms:created></cp:coreProperties>"#, &mut groups);
        document("<Properties><Application>Microsoft Excel</Application><Company>Dassault Systèmes SolidWorks Corporation</Company></Properties>", &mut groups);
        custom(r#"<Properties xmlns:vt="v"><propertySection name="UserDefinedProperties"><property name="" pid="1"><vt:i2>65001</vt:i2></property><property name="Material" pid="2"><vt:lpwstr>1.4301</vt:lpwstr></property><property name="Finish"><vt:lpwstr/></property></propertySection></Properties>"#, CUSTOM, &mut groups);
        let groups = groups.0;
        assert_eq!(text(&groups, DOCUMENT, "Title"), Some("Pump & motor"));
        assert_eq!(text(&groups, DOCUMENT, "Author"), Some("Ada"));
        assert_eq!(text(&groups, DOCUMENT, "Program"), Some("Microsoft Excel"));
        assert_eq!(text(&groups, DOCUMENT, "Company"), None);
        assert_eq!(text(&groups, CUSTOM, "Material"), Some("1.4301"));
        assert_eq!(groups[1].items.len(), 1, "{groups:?}");
    }

    #[test]
    fn reads_freecad() {
        let mut groups = Groups::default();
        freecad(r#"<Document><Properties><Property name="CreatedBy" type="App::PropertyString"><String value="Grace"/></Property><Property name="Comment"><String value=""/></Property></Properties><Objects><Property name="Label"><String value="Box"/></Property></Objects></Document>"#, &mut groups);
        assert_eq!(text(&groups.0, DOCUMENT, "Author"), Some("Grace"));
        assert_eq!(groups.0[0].items.len(), 1);
    }
}
