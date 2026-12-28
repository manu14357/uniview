//! AutoCAD drawings: what the user writes into them with DWGPROPS.

use std::io::BufRead;
use std::path::Path;

use caddyrust::{DwgReadOptions, DwgReader};

use super::{Groups, CUSTOM, DOCUMENT};

/// A larger drawing takes too long to read only for this.
const LARGEST: u64 = 60 << 20;
/// Lines of a DXF file in which its header ends.
const LONGEST_HEADER: usize = 40_000;

/// The versions of the file format, and the AutoCAD that came with them.
const VERSIONS: [(&str, &str); 12] = [
    ("AC1009", "R12"), ("AC1012", "R13"), ("AC1014", "R14"), ("AC1015", "2000"), ("AC1018", "2004"), ("AC1021", "2007"), ("AC1024", "2010"),
    ("AC1027", "2013"), ("AC1032", "2018"), ("AC1006", "R10"), ("AC1004", "R9"), ("AC1002", "R2.5"),
];

fn version(code: &str, groups: &mut Groups) {
    if let Some((_, name)) = VERSIONS.iter().find(|(own, _)| *own == code) {
        groups.add(DOCUMENT, "File format", &format!("AutoCAD {name} ({code})"));
    }
}

pub fn dwg(path: &Path, groups: &mut Groups) -> Option<()> {
    let mut start = [0; 6];
    std::io::Read::read_exact(&mut std::fs::File::open(path).ok()?, &mut start).ok()?;
    version(std::str::from_utf8(&start).ok()?, groups);
    if std::fs::metadata(path).ok()?.len() > LARGEST {
        return None;
    }
    let path = path.to_path_buf();
    // A damaged drawing can stop the reader, which must not stop the app.
    let read = std::thread::Builder::new().stack_size(16 << 20).spawn(move || DwgReader::from_file_with_options(path, DwgReadOptions::display()).ok()?.read().ok());
    let info = read.ok()?.join().ok()??.summary_info;
    let own = [
        ("Title", &info.title), ("Subject", &info.subject), ("Author", &info.author), ("Keywords", &info.keywords), ("Comments", &info.comments),
        ("Last saved by", &info.last_saved_by), ("Revision", &info.revision_number), ("Hyperlink base", &info.hyperlink_base),
    ];
    own.iter().for_each(|(name, value)| groups.add(DOCUMENT, name, value));
    info.custom_properties.iter().for_each(|(name, value)| groups.add(CUSTOM, name, value));
    Some(())
}

/// A DXF file has its header first: a code and a value, each in a line of its own.
pub fn dxf(file: impl BufRead, groups: &mut Groups) -> Option<()> {
    let mut lines = file.split(b'\n').map_while(Result::ok).map(|line| String::from_utf8_lossy(&line).trim().to_string()).take(LONGEST_HEADER);
    let mut variable = String::new();
    let mut tag = String::new();
    while let (Some(code), Some(value)) = (lines.next(), lines.next()) {
        match (code.as_str(), variable.as_str()) {
            ("0", _) if value == "ENDSEC" => break,
            ("9", _) => variable = value,
            (_, "$ACADVER") => version(&value, groups),
            (_, "$LASTSAVEDBY") => groups.add(DOCUMENT, "Last saved by", &value),
            (_, "$PROJECTNAME") => groups.add(DOCUMENT, "Project", &value),
            (_, "$CUSTOMPROPERTYTAG") => tag = value,
            (_, "$CUSTOMPROPERTY") => groups.add(CUSTOM, &tag, &value),
            // In days since 4713 BC, in the time of the place.
            (_, "$TDCREATE") => groups.time(DOCUMENT, "Created", since_1970(value.parse().ok()?)),
            (_, "$TDUPDATE") => groups.time(DOCUMENT, "Last saved", since_1970(value.parse().ok()?)),
            _ => {}
        }
    }
    Some(())
}

/// AutoCAD starts the day at midnight, while the days that astronomers count start at noon.
fn since_1970(days: f64) -> i64 {
    ((days - 2_440_588.0) * 86_400_000.0) as i64
}

#[cfg(test)]
mod tests {
    use super::super::tests::text;
    use super::super::time_of;
    use super::*;

    #[test]
    fn reads_the_header_of_a_dxf_file() {
        let file = "0\r\nSECTION\r\n2\r\nHEADER\r\n9\r\n$ACADVER\r\n1\r\nAC1032\r\n9\r\n$LASTSAVEDBY\r\n1\r\nAda\r\n9\r\n$CUSTOMPROPERTYTAG\r\n1\r\nJob\r\n9\r\n$CUSTOMPROPERTY\r\n1\r\n4711\r\n9\r\n$TDCREATE\r\n40\r\n2460331.5\r\n0\r\nENDSEC\r\n9\r\n$LASTSAVEDBY\r\n1\r\nnobody\r\n";
        let mut groups = Groups::default();
        dxf(file.as_bytes(), &mut groups).unwrap();
        assert_eq!(text(&groups.0, DOCUMENT, "File format"), Some("AutoCAD 2018 (AC1032)"));
        assert_eq!(text(&groups.0, DOCUMENT, "Last saved by"), Some("Ada"));
        assert_eq!(text(&groups.0, CUSTOM, "Job"), Some("4711"));
        assert_eq!(since_1970(2_460_331.5), time_of("2024-01-21T12:00:00Z").unwrap());
    }
}
