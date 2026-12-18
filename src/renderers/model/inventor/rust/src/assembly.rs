//! Which files an assembly is made of. The stream `UFRxDoc` has a table of the
//! files and one of their uses. What is around the entries changes with every
//! version of Inventor, and so they are found by what is in them.

use std::collections::{HashMap, HashSet};

use crate::bytes::{u16_at, u32_at, Reader};
use crate::segment::{Kind, Segment};

/// Longer names are no names.
const MAX_NAME: usize = 1024;
/// Uses are counted from 1 on; more than this is something else.
const MAX_USES: u32 = 0xffff;

/// What `UFRxDoc` says before its tables.
pub struct Document {
    /// The file name of this document when it was saved.
    pub file: String,
    /// The view it was saved in, which tells the hidden parts.
    view: Option<String>,
}

impl Document {
    pub fn read(stream: &[u8]) -> Option<Self> {
        let mut reader = Reader::new(stream, 0);
        let format = reader.u16()?;
        let count = usize::from(reader.u16()?);
        let versions = reader.take(2 * count)?;
        let version = u16_at(versions, 4)?;
        reader.take(32)?;
        reader.text()?;
        reader.take(if format < 10 { 66 } else { 68 })?;
        let file = reader.text()?;
        Some(Self { file, view: view(&mut reader, format, version) })
    }
}

fn view(reader: &mut Reader, format: u16, version: u16) -> Option<String> {
    /// From here on views are listed with what they are.
    const LISTS_VIEWS: u16 = 15;
    let is_long = version == 17 || (format == LISTS_VIEWS && version == 16 && reader.clone().u16()? == 0x100);
    reader.u16()?;
    for _ in 0..reader.count()? {
        reader.u32()?;
        reader.text()?;
        reader.u16()?;
        if is_long {
            reader.u16()?;
            reader.text()?;
        }
    }
    if !is_long {
        for _ in 0..reader.count()? {
            reader.text()?;
            reader.text()?;
        }
        reader.u16()?;
    }
    let views = reader.u16()?;
    if format >= LISTS_VIEWS {
        reader.u16()?;
        for _ in 0..views {
            reader.text()?;
            reader.text()?;
        }
        reader.u32()?;
    }
    (version >= 12).then(|| reader.text())?.filter(|name| !name.is_empty())
}

struct File {
    path: String,
    number: u32,
}

/// One use of a file.
pub struct Use {
    pub path: String,
    /// What the part is called in the assembly, when it has a name of its own.
    pub title: String,
    /// Counts the uses of one file.
    pub instance: u32,
    /// The number by which a view refers to this use.
    key: u32,
}

/// The uses by the number of the part. `parts` are the numbers to look for.
pub fn uses(stream: &[u8], parts: &HashSet<u32>) -> HashMap<u32, Use> {
    let mut uses = HashMap::new();
    let Some((files, end)) = files(stream) else { return uses };
    let mut at = end;
    while at < stream.len() && uses.len() < parts.len() {
        match entry(stream, at, &files, parts) {
            Some((part, found, end)) if !uses.contains_key(&part) => {
                uses.insert(part, found);
                at = end;
            }
            _ => at += 1,
        }
    }
    uses
}

/// The table of files: their count, a caption, a number and the files.
fn files(stream: &[u8]) -> Option<(Vec<File>, usize)> {
    (0..stream.len()).find_map(|at| {
        let count = u32_at(stream, at).filter(|count| (1..0xffff).contains(count))?;
        let mut reader = Reader::new(stream, at + 4);
        name(&mut reader)?;
        reader.u32()?;
        let files: Option<Vec<File>> = (0..count).map(|_| file(&mut reader)).collect();
        Some((files?, reader.at))
    })
}

fn file(reader: &mut Reader) -> Option<File> {
    /// The file is one of a family of parts: its name there follows, and the
    /// number of the file that they all come from.
    const MEMBER: u32 = 0x20;
    let path = name(reader).filter(|path| path.contains('.'))?;
    reader.u32()?;
    name(reader)?;
    reader.u16()?;
    if reader.clone().u32()? > 0xffff {
        reader.u16()?;
    }
    name(reader)?;
    let groups = reader.count()?;
    reader.take(groups.checked_mul(6)?)?;
    reader.u32()?;
    reader.take(16 + 16)?;
    let number = reader.u32()?;
    reader.take(8)?;
    if reader.u32()? & MEMBER != 0 {
        reader.text()?;
        reader.u32()?;
    }
    Some(File { path, number })
}

fn name(reader: &mut Reader) -> Option<String> {
    if reader.clone().u32()? as usize > MAX_NAME {
        return None;
    }
    reader.text().filter(|text| text.chars().all(|c| !c.is_control() && c != char::REPLACEMENT_CHARACTER))
}

/// The entry of a use at this place, if there is one, the part it is for and
/// where its title ends.
fn entry(stream: &[u8], at: usize, files: &[File], parts: &HashSet<u32>) -> Option<(u32, Use, usize)> {
    let mut reader = Reader::new(stream, at);
    if reader.u32()? != 0 {
        return None;
    }
    let (number, part, key, instance) = (reader.u32()?, reader.u32()?, reader.u32()?, reader.u32()?);
    // One byte early all the numbers look like others.
    let is_early = (number | part | key | instance) & 0xff == 0;
    if is_early || !parts.contains(&part) || key == 0 || key > MAX_USES || instance > MAX_USES {
        return None;
    }
    let file = files.iter().find(|file| file.number == number)?;
    let title = name(&mut reader)?;
    Some((part, Use { path: file.path.clone(), title, instance, key }, reader.at))
}

/// The keys of the uses that the view of the document hides. The second number
/// counts what it hides within one of its parts.
pub fn hidden(views: &Segment, document: Option<&Document>) -> (HashSet<u32>, usize) {
    const VIEW: Kind = 0x41a2c29dd211cc99;
    const HIDDEN: Kind = 0x2123c271d21187a9;
    /// Up to this version a number comes before the list.
    const WIDE: u8 = 15;
    let extra = if views.version > WIDE { 0 } else { 4 };
    let active = document.and_then(|document| document.view.as_deref());
    let named = |record: &[u8]| {
        let mut reader = Reader::new(record, 6 + extra);
        Some((reader.text()?, keys(record, reader.at)?))
    };
    let mut lists = views.records().filter(|(kind, _)| *kind == VIEW).filter_map(|(_, record)| named(record));
    let members = lists.find(|(name, _)| Some(name.as_str()) == active).map(|(_, members)| members).unwrap_or_default();
    let mut result = (HashSet::new(), 0);
    for (kind, record) in members.into_iter().filter_map(|member| views.record(member)) {
        if kind == HIDDEN {
            match keys(record, 6 + extra).as_deref() {
                Some([key]) => _ = result.0.insert(*key),
                Some([_, ..]) => result.1 += 1,
                _ => {}
            }
        }
    }
    result
}

/// A list of numbers.
fn keys(record: &[u8], at: usize) -> Option<Vec<u32>> {
    let mut reader = Reader::new(record, at);
    (reader.u16()? == 2 && reader.u16()? == 0x3000).then_some(())?;
    let count = reader.count()?;
    if count > 0 {
        reader.take(8)?;
    }
    Some(reader.take(count * 4)?.chunks_exact(4).filter_map(|b| u32_at(b, 0)).collect())
}

impl Use {
    pub fn is_in(&self, hidden: &HashSet<u32>) -> bool {
        hidden.contains(&self.key)
    }
}
