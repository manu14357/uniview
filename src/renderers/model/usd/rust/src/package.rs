//! The files a scene is made of: one, or those in a `.usdz` package.

use std::borrow::Cow;
use std::cell::{OnceCell, RefCell};
use std::collections::HashMap;

use crate::bytes;
use crate::error::ReadError;
use crate::layer::Layer;

struct Entry<'a> {
    /// With the folders it is in.
    name: String,
    data: &'a [u8],
    layer: OnceCell<Option<Layer<'a>>>,
}

pub struct Package<'a> {
    entries: Vec<Entry<'a>>,
    by_name: HashMap<String, usize>,
    /// Files that are in the package but broken, by their place in it.
    broken: RefCell<Vec<usize>>,
}

/// A file as the directory of a zip archive lists it.
struct Listed {
    name: String,
    start: usize,
    size: usize,
    pressed: Option<usize>,
}

/// Holds files that were pressed; packages should not have any.
#[derive(Default)]
pub struct Unpacked(Vec<(String, Vec<u8>)>);

const ZIP: &[u8] = b"PK\x03\x04";

/// Unpacks the USD files that are stored pressed, against the rules.
pub fn unpack(data: &[u8]) -> Result<Unpacked, ReadError> {
    let mut unpacked = Unpacked::default();
    if data.starts_with(ZIP) {
        for file in directory(data)? {
            let Some(size) = file.pressed.filter(|_| is_scene(&file.name)) else {
                continue;
            };
            let packed = data.get(file.start..file.start.saturating_add(file.size)).ok_or_else(incomplete)?;
            let most = size.min(1 << 30);
            let bytes = miniz_oxide::inflate::decompress_to_vec_with_limit(packed, most);
            unpacked.0.push((file.name, bytes.map_err(|_| ReadError::damaged("a file in it cannot be unpacked"))?));
        }
    }
    Ok(unpacked)
}

fn incomplete() -> ReadError {
    ReadError("This USDZ file is incomplete: it ends before its data does.".into())
}

fn is_scene(name: &str) -> bool {
    let end = name.rsplit('.').next().unwrap_or_default();
    ["usd", "usda", "usdc", "usdz"].iter().any(|e| end.eq_ignore_ascii_case(e))
}

/// The files of a zip archive, in their order.
fn directory(data: &[u8]) -> Result<Vec<Listed>, ReadError> {
    // The end record is 22 bytes long and may have a comment behind it.
    let last = data.len().saturating_sub(22);
    let end = (last.saturating_sub(0xFFFF)..=last).rev().find(|at| data[*at..].starts_with(b"PK\x05\x06")).ok_or_else(incomplete)?;
    let read = || {
        let count = bytes::u16(data, end + 10)?;
        let mut at = bytes::u32(data, end + 16)? as usize;
        let mut files = Vec::with_capacity(usize::from(count));
        for _ in 0..count {
            let method = bytes::u16(data, at + 10)?;
            let [size, full] = [20, 24].map(|k| bytes::u32(data, at + k));
            let [name, extra, comment] = [28, 30, 32].map(|k| bytes::u16(data, at + k).map(usize::from));
            let header = bytes::u32(data, at + 42)? as usize;
            let text = data.get(at + 46..at + 46 + name?)?;
            // The local header may have other extra fields than the directory.
            let start = header.checked_add(30)? + usize::from(bytes::u16(data, header + 26)?) + usize::from(bytes::u16(data, header + 28)?);
            let pressed = match method {
                0 => None,
                _ => Some(full? as usize),
            };
            files.push(Listed { name: String::from_utf8_lossy(text).replace('\\', "/"), start, size: size? as usize, pressed });
            at += 46 + name? + extra? + comment?;
        }
        Some(files)
    };
    read().ok_or_else(incomplete)
}

impl<'a> Package<'a> {
    pub fn open(data: &'a [u8], unpacked: &'a Unpacked) -> Result<Self, ReadError> {
        let mut package = Self { entries: Vec::new(), by_name: HashMap::new(), broken: RefCell::default() };
        if data.starts_with(ZIP) {
            package.add_archive(data, "", unpacked, 0)?;
        } else {
            package.add(String::new(), data);
        }
        if package.entries.is_empty() {
            return Err(ReadError("This USDZ file holds no USD scene.".into()));
        }
        // The first file is the scene; a broken one is worth its own message.
        let root = &package.entries[0];
        let layer = Layer::read(root.data)?;
        let _ = root.layer.set(Some(layer));
        Ok(package)
    }

    fn add(&mut self, name: String, data: &'a [u8]) {
        self.by_name.entry(name.clone()).or_insert(self.entries.len());
        self.entries.push(Entry { name, data, layer: OnceCell::new() });
    }

    /// Adds the scenes in an archive. Those of one inside another are found
    /// under both names, as `inner.usdz/scene.usdc`, and the first of them as
    /// `inner.usdz`.
    fn add_archive(&mut self, data: &'a [u8], inside: &str, unpacked: &'a Unpacked, depth: usize) -> Result<(), ReadError> {
        for file in directory(data)?.into_iter().filter(|f| is_scene(&f.name)) {
            let bytes = match (file.pressed, depth) {
                (Some(_), 0) => unpacked.0.iter().find(|(name, _)| *name == file.name).map_or(&[][..], |(_, bytes)| bytes),
                _ => data.get(file.start..file.start.saturating_add(file.size)).ok_or_else(incomplete)?,
            };
            let name = format!("{inside}{}", file.name);
            if bytes.starts_with(ZIP) {
                if depth < 4 {
                    let first = self.entries.len();
                    self.add_archive(bytes, &format!("{name}/"), unpacked, depth + 1)?;
                    if first < self.entries.len() {
                        self.by_name.entry(name).or_insert(first);
                    }
                }
            } else {
                self.add(name, bytes);
            }
        }
        Ok(())
    }

    /// The layer stored at a place, unless it is broken.
    pub fn layer(&self, index: usize) -> Option<&Layer<'a>> {
        let entry = &self.entries[index];
        let read = || {
            let layer = Layer::read(entry.data).ok();
            if layer.is_none() {
                self.broken.borrow_mut().push(index);
            }
            layer
        };
        entry.layer.get_or_init(read).as_ref()
    }

    /// Where a file is that the one at `from` refers to.
    pub fn find(&self, from: usize, file: &str) -> Option<usize> {
        // `package.usdz[scene.usdc]` is a file inside another.
        let file: Cow<str> = match file.strip_suffix(']').and_then(|f| f.split_once('[')) {
            Some((outer, inner)) => format!("{outer}/{inner}").into(),
            None => file.into(),
        };
        let folder = self.entries[from].name.rsplit_once('/').map_or("", |(folder, _)| folder);
        let beside = join(folder, &file);
        // Without a leading dot a name may also start at the top.
        self.by_name.get(&beside).or_else(|| self.by_name.get(&join("", &file))).copied()
    }

    /// Names of files that could not be read.
    pub fn broken(&self) -> Vec<String> {
        self.broken.borrow().iter().map(|i| self.entries[*i].name.clone()).collect()
    }
}

/// A name as seen from a folder, without `.` and `..`.
fn join(folder: &str, file: &str) -> String {
    let file = file.replace('\\', "/");
    let mut steps: Vec<&str> = if file.starts_with('/') { Vec::new() } else { folder.split('/').collect() };
    for step in file.split('/') {
        match step {
            ".." => drop(steps.pop()),
            "." => {}
            _ => steps.push(step),
        }
    }
    steps.retain(|step| !step.is_empty());
    steps.join("/")
}

#[cfg(test)]
mod tests {
    use super::join;

    #[test]
    fn joins_names() {
        assert_eq!(join("a/b", "./c.usd"), "a/b/c.usd");
        assert_eq!(join("a/b", "../../../c.usd"), "c.usd");
        assert_eq!(join("a", "/b//c.usd"), "b/c.usd");
    }
}
