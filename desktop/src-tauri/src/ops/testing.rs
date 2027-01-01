//! What the tests of this module share. Nothing here touches the real Recycle Bin.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use tempfile::TempDir;

use super::bin::{Bin, Binned};
use super::work::{Choice, Host, Question};
use super::{files, held};
use crate::item::Progress;

/// A folder with these files and what is in them. A name that ends with `/` is a folder.
pub fn tree(entries: &[(&str, &str)]) -> (TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let root = files::exact(&folder.path().canonicalize().unwrap());
    add(&root, entries);
    (folder, root)
}

pub fn add(root: &Path, entries: &[(&str, &str)]) {
    for (name, contents) in entries {
        // In our form of the path only `\` parts names on Windows.
        let path = name.split('/').filter(|piece| !piece.is_empty()).fold(root.to_path_buf(), |path, piece| path.join(piece));
        if name.ends_with('/') {
            fs::create_dir_all(path).unwrap();
        } else {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, contents).unwrap();
        }
    }
}

/// All that is below a folder, such as `sub/` and `sub/a=contents`. Links are `name->`.
pub fn listing(root: &Path) -> Vec<String> {
    fn go(folder: &Path, start: &str, found: &mut Vec<String>) {
        for item in files::read(folder).unwrap().0 {
            let name = format!("{start}{}", files::name_of(&item.path));
            match files::kind_of(&item.about) {
                files::Kind::Folder => {
                    found.push(format!("{name}/"));
                    go(&item.path, &format!("{name}/"), found);
                }
                files::Kind::Link => found.push(format!("{name}->")),
                _ => found.push(format!("{name}={}", String::from_utf8_lossy(&fs::read(&item.path).unwrap()))),
            }
        }
    }
    let mut found = Vec::new();
    go(root, "", &mut found);
    found.sort();
    found
}

/// Answers each question in the same way, and can end after some bytes.
pub struct FakeHost {
    pub answer: Choice,
    pub most_bytes: u64,
    pub bytes: AtomicU64,
    pub files: AtomicU64,
    pub asked: AtomicU64,
    pub skipped: AtomicU64,
    pub problems: Mutex<Vec<String>>,
}

impl FakeHost {
    pub fn new() -> FakeHost {
        let none = || AtomicU64::new(0);
        FakeHost { answer: Choice::Cancel, most_bytes: u64::MAX, bytes: none(), files: none(), asked: none(), skipped: none(), problems: Mutex::default() }
    }

    pub fn problems(&self) -> Vec<String> {
        held(&self.problems).clone()
    }
}

impl Progress for FakeHost {
    fn goes_on(&self) -> bool {
        self.bytes.load(Ordering::SeqCst) < self.most_bytes
    }
    fn bytes(&self, count: u64) {
        self.bytes.fetch_add(count, Ordering::SeqCst);
    }
    fn starts(&self, _: &Path) {}
    fn file_done(&self) {
        self.files.fetch_add(1, Ordering::SeqCst);
    }
}

impl Host for FakeHost {
    fn adds(&self, _: u64, _: u64) {}
    fn ends_count(&self) {}
    fn waits_for_count(&self) {}
    fn leaves_out(&self, _: u64, _: u64) {}
    // Would let an ended one go on again.
    fn takes_back(&self, _: u64) {}
    fn skips(&self) {
        self.skipped.fetch_add(1, Ordering::SeqCst);
    }
    fn fails(&self, _: &Path, reason: String) {
        held(&self.problems).push(reason);
    }
    fn asks(&self, _: Question) -> Choice {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.answer
    }
    fn is_ended(&self) -> bool {
        !self.goes_on()
    }
    fn lets_go(&self, _: &Path) {}
}

/// A bin that is only a folder.
pub struct FakeBin {
    folder: TempDir,
    pub is_there: bool,
    pub restores: bool,
    count: AtomicU64,
}

impl FakeBin {
    pub fn new() -> FakeBin {
        FakeBin { folder: tempfile::tempdir().unwrap(), is_there: true, restores: true, count: AtomicU64::new(0) }
    }

    fn place(&self, number: i64) -> PathBuf {
        files::exact(self.folder.path()).join(number.to_string())
    }
}

impl Bin for FakeBin {
    fn is_for(&self, _: &Path) -> bool {
        self.is_there
    }
    fn can_restore(&self) -> bool {
        self.restores
    }
    fn put(&self, path: &Path) -> Result<Binned, String> {
        assert!(self.is_there, "there is no bin");
        let number = self.count.fetch_add(1, Ordering::SeqCst) as i64;
        fs::rename(path, self.place(number)).map_err(|error| error.to_string())?;
        Ok(Binned { path: path.to_path_buf(), since: number, until: number, own: None })
    }
    fn restore(&self, items: &[Binned]) -> Vec<Result<PathBuf, String>> {
        assert!(items.is_empty() || self.restores);
        let bring = |item: &Binned| files::rename_new(&self.place(item.since), &item.path).map(|()| item.path.clone()).map_err(|error| error.to_string());
        items.iter().map(bring).collect()
    }
}
