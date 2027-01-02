//! What a file says of itself: who made it, with which program, and what the
//! user has written into it, such as a part number or a material.

mod compound;
mod drawing;
mod exchange;
mod pdf;
mod picture;
mod xml;

use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::Path;
use std::time::UNIX_EPOCH;

use memmap2::Mmap;
use serde::Serialize;

/// A value with more letters is cut off.
const LONGEST: usize = 2_000;
const MOST_ITEMS: usize = 400;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Value {
    Text(String),
    /// In milliseconds since 1970: the page writes it as the user is used to.
    Time(i64),
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Item {
    pub name: String,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct Group {
    pub title: &'static str,
    pub items: Vec<Item>,
}

/// Collects what is worth to be shown.
#[derive(Default)]
struct Groups(Vec<Group>);

impl Groups {
    /// Leaves out empty values, and those that are there already.
    fn add(&mut self, title: &'static str, name: &str, value: &str) {
        let value = value.trim_matches(|c: char| c.is_whitespace() || c == '\0');
        if !value.is_empty() && !name.trim().is_empty() {
            let cut = value.char_indices().nth(LONGEST).map_or(value.to_string(), |(end, _)| format!("{}…", &value[..end]));
            self.push(title, name, Value::Text(cut));
        }
    }

    fn time(&mut self, title: &'static str, name: &str, at: i64) {
        // Programs write a time of zero, in 1601 or 1980, when there is none.
        const FIRST: i64 = 347_155_200_000; // 1981
        const LAST: i64 = 4_102_444_800_000; // 2100
        if (FIRST..LAST).contains(&at) {
            self.push(title, name, Value::Time(at));
        }
    }

    fn has(&self, title: &str, name: &str) -> bool {
        self.0.iter().any(|group| group.title == title && group.items.iter().any(|item| item.name == name))
    }

    fn push(&mut self, title: &'static str, name: &str, value: Value) {
        let items = match self.0.iter_mut().find(|group| group.title == title) {
            Some(group) => &mut group.items,
            None => {
                self.0.push(Group { title, items: Vec::new() });
                &mut self.0.last_mut().unwrap().items
            }
        };
        let item = Item { name: name.trim().to_string(), value };
        if items.len() < MOST_ITEMS && !items.contains(&item) {
            items.push(item);
        }
    }
}

/// The groups that several kinds of files have.
const DOCUMENT: &str = "Document";
const CUSTOM: &str = "Custom properties";

pub fn read(path: &Path) -> Result<Vec<Group>, String> {
    let about = fs::metadata(path).map_err(|error| error.to_string())?;
    let mut groups = Groups::default();
    let is_away = crate::folders::is_online(&about);
    // To look inside would download it.
    if about.is_file() && !is_away {
        // A file that is damaged, or of another kind than its name says, only has less to tell.
        let _ = inside(path, &mut groups);
    }
    let time = |time: std::io::Result<std::time::SystemTime>| time.ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_millis() as i64);
    groups.time("File", "Created", time(about.created()));
    groups.time("File", "Changed", time(about.modified()));
    if about.permissions().readonly() {
        groups.add("File", "Access", "Read-only");
    }
    if is_away {
        groups.add("File", "Place", "Only in the cloud");
    }
    Ok(groups.0)
}

fn inside(path: &Path, groups: &mut Groups) -> Option<()> {
    let mut start = Vec::new();
    File::open(path).ok()?.take(64 * 1024).read_to_end(&mut start).ok()?;
    let extension = path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "sldprt" | "sldasm" | "slddrw" if !start.starts_with(&compound::SIGNATURE) => {
            // Only what is looked at of a mapped file is read.
            let data = unsafe { Mmap::map(&File::open(path).ok()?) }.ok()?;
            return xml::solidworks(&data, groups);
        }
        "dwg" | "dwt" | "dws" => return drawing::dwg(path, groups),
        "dxf" => return drawing::dxf(BufReader::new(File::open(path).ok()?), groups),
        "eml" | "emlx" | "mht" | "mhtml" => return exchange::mail(&start, groups),
        _ => {}
    }
    if start.starts_with(&compound::SIGNATURE) {
        compound::read(path, groups)
    } else if start.starts_with(b"PK\x03\x04") {
        xml::archive(BufReader::new(File::open(path).ok()?), groups)
    } else if start.starts_with(b"%PDF") || extension == "pdf" {
        let data = unsafe { Mmap::map(&File::open(path).ok()?) }.ok()?;
        pdf::read(&data, groups)
    } else if start.starts_with(b"ISO-10303-21") {
        exchange::step(&start, groups)
    } else if matches!(extension.as_str(), "igs" | "iges") {
        exchange::iges(&start, groups)
    } else if extension.starts_with("x_") || extension.starts_with("xmt_") {
        exchange::parasolid(&start, groups)
    } else if matches!(extension.as_str(), "glb" | "gltf") {
        exchange::gltf(path, &start, groups)
    } else {
        picture::read(path, groups)
    }
}

/// Seconds since 1970 of a day and time, in UTC. `None` if there is no such day.
fn seconds(year: i64, month: i64, day: i64, hour: i64, minute: i64, second: i64) -> Option<i64> {
    if !(1900..=2200).contains(&year) || !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 24 || minute > 59 || second > 60 {
        return None;
    }
    // Years start in March here, so that the day that some have comes last.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    Some(((days * 24 + hour) * 60 + minute) * 60 + second)
}

/// Reads times such as `2024-01-21T23:11:26Z`, `D:20240121231126+01'00'` and `20240121.231126`, in milliseconds since 1970.
fn time_of(text: &str) -> Option<i64> {
    let text = text.trim().trim_start_matches("D:");
    let end = text.char_indices().skip(8).find(|(at, c)| "+-Zz".contains(*c) && *at > 9).map_or(text.len(), |(at, _)| at);
    let digits: Vec<i64> = text[..end].split('.').take(2).flat_map(|part| part.bytes()).filter(u8::is_ascii_digit).map(|b| i64::from(b - b'0')).collect();
    let number = |from: usize, to: usize| digits.get(from..to).map(|digits| digits.iter().fold(0, |sum, digit| sum * 10 + digit));
    let at = seconds(number(0, 4)?, number(4, 6)?, number(6, 8)?, number(8, 10).unwrap_or(0), number(10, 12).unwrap_or(0), number(12, 14).unwrap_or(0))?;
    // The time zone, as hours and minutes before or after UTC.
    let zone: Vec<i64> = text[end..].bytes().filter(u8::is_ascii_digit).take(4).map(|b| i64::from(b - b'0')).collect();
    let shift = match zone[..] {
        [a, b, c, d] => ((a * 10 + b) * 60 + c * 10 + d) * 60,
        [a, b] => (a * 10 + b) * 3600,
        _ => 0,
    };
    Some((if text[end..].starts_with('-') { at + shift } else { at - shift }) * 1000)
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn text<'a>(groups: &'a [Group], title: &str, name: &str) -> Option<&'a str> {
        let item = groups.iter().find(|group| group.title == title)?.items.iter().find(|item| item.name == name)?;
        match &item.value {
            Value::Text(text) => Some(text),
            Value::Time(_) => None,
        }
    }

    #[test]
    fn reads_times() {
        assert_eq!(time_of("1970-01-02T00:00:01Z"), Some(86_401_000));
        assert_eq!(time_of("2024-01-21T23:11:26Z"), Some(1_705_878_686_000));
        assert_eq!(time_of("D:20240122001126+01'00'"), Some(1_705_878_686_000));
        assert_eq!(time_of("2024-01-21T18:11:26.123-05:00"), Some(1_705_878_686_000));
        assert_eq!(time_of("20240121.231126"), Some(1_705_878_686_000));
        assert_eq!(time_of("2019:07:23 11:25:20"), Some(1_563_881_120_000));
        assert_eq!(time_of("yesterday"), None);
        assert_eq!(time_of("2024-13-01"), None);
    }

    #[test]
    fn a_damaged_file_only_tells_less() {
        let folder = tempfile::tempdir().unwrap();
        for (name, content) in [("a.ipt", &compound::SIGNATURE[..]), ("b.docx", b"PK\x03\x04rest"), ("c.pdf", b"%PDF-1.7 /Info 9 0 R"), ("d.sldprt", b"nothing"), ("e.stp", b"ISO-10303-21;HEADER;FILE_NAME('"), ("f.dwg", b"AC1032"), ("g.jpg", b"\xff\xd8\xff"), ("h.igs", b""), ("i.glb", b"glTF"), ("j.dxf", b"0\nSECTION")] {
            let path = folder.path().join(name);
            fs::write(&path, content).unwrap();
            let groups = read(&path).unwrap();
            assert!(groups.iter().any(|group| group.title == "File"), "{name}");
        }
        assert!(read(&folder.path().join("gone")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn what_is_only_in_the_cloud_is_not_opened() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("a.stp");
        fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demo/public/samples/nist-ctc-01.stp"), &path).unwrap();
        assert!(read(&path).unwrap().iter().any(|group| group.title == "STEP"));
        crate::folders::mark_online(&path);
        assert_eq!(read(&path).unwrap().iter().map(|group| group.title).collect::<Vec<_>>(), ["File"]);
        assert!(crate::folders::entry(&path).unwrap().is_online);
    }

    /// What the samples of the demo say.
    #[test]
    fn reads_the_samples() {
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../demo/public/samples");
        for (name, title, item) in [("nist-ftc-06.sldprt", DOCUMENT, "Program"), ("nist-ctc-03.ipt", "Inventor", "Part number"), ("nist-ctc-01.stp", "STEP", "File name")] {
            let groups = read(&samples.join(name)).unwrap();
            assert!(text(&groups, title, item).is_some(), "{name}: {groups:#?}");
        }
        for file in fs::read_dir(samples).unwrap().flatten() {
            read(&file.path()).unwrap();
        }
    }
}
