//! What is known of files that have only come in part, on the drive: so it can go on after the app was closed.
//!
//! It is with the settings and not with the files, because it has the secret of the transfer. There is a head, then the
//! list, then one note after the other. Of a note that was not written to its end nothing counts.

use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use serde::{Deserialize, Serialize};

use super::again::Change;
use super::bytes::{hex, random, Bytes};
use super::list::{self, Offer};
use super::secure::Secret;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Head {
    /// Of the one who sends, as hexadecimal digits.
    pub key: String,
    /// What it is called.
    pub name: String,
    /// Where the files are until all are there, and where they go then.
    pub stage: PathBuf,
    pub folder: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    /// The secret of the transfer that it belongs to now.
    Secret(Secret),
    /// A file is whole. Its name can be another one than in the list, when that was taken.
    Whole { at: usize, sum: [u8; 32], name: String },
    /// A large one has begun.
    Part { at: usize, name: String },
    /// A file begins again.
    Change(Change),
}

impl Note {
    fn pack(&self, out: &mut Vec<u8>) {
        let mut start = |mark: u8, at: usize| {
            out.push(mark);
            out.extend_from_slice(&(at as u32).to_le_bytes());
        };
        let name = match self {
            Note::Secret(secret) => {
                out.push(0);
                return out.extend_from_slice(secret);
            }
            Note::Change(Change { at, size, modified }) => {
                start(3, *at);
                out.extend_from_slice(&size.to_le_bytes());
                return out.extend_from_slice(&modified.to_le_bytes());
            }
            Note::Whole { at, sum, name } => {
                start(1, *at);
                out.extend_from_slice(sum);
                name
            }
            Note::Part { at, name } => {
                start(2, *at);
                name
            }
        };
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(name.as_bytes());
    }

    fn unpack(rest: &mut Bytes) -> Option<Note> {
        let mark = rest.byte()?;
        if mark == 0 {
            return rest.array().map(Note::Secret);
        }
        let at = u32::from_le_bytes(rest.array()?) as usize;
        let name = |rest: &mut Bytes| {
            let length = usize::from(rest.u16()?);
            rest.text(length).map(str::to_string)
        };
        match mark {
            1 => Some(Note::Whole { at, sum: rest.array()?, name: name(rest)? }),
            2 => Some(Note::Part { at, name: name(rest)? }),
            3 => Some(Note::Change(Change { at, size: rest.u64()?, modified: rest.u64()? })),
            _ => None,
        }
    }
}

pub struct Journal {
    path: PathBuf,
    file: Option<File>,
}

/// What was in one of them.
pub struct Kept {
    pub journal: Journal,
    pub head: Head,
    pub offer: Offer,
    pub notes: Vec<Note>,
    /// How long ago something was last written.
    pub age: Duration,
}

impl Journal {
    /// Without one it only cannot go on after the app was closed. So nothing that fails here ends a transfer.
    pub fn new(place: &Path, head: &Head, offer: &Offer, secret: &Secret) -> Option<Journal> {
        fs::create_dir_all(place).ok()?;
        let path = place.join(hex(&random::<8>().ok()?));
        let mut options = fs::OpenOptions::new();
        options.write(true).create_new(true);
        // On Windows the folder of the app belongs to the user alone already.
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let file = options.open(&path).ok()?;
        let mut journal = Journal { path, file: Some(file) };
        let mut start = serde_json::to_vec(head).ok()?;
        start.push(b'\n');
        start.extend(list::pack(&offer.items));
        Note::Secret(*secret).pack(&mut start);
        journal.write(&start);
        journal.file.is_some().then_some(journal)
    }

    fn write(&mut self, what: &[u8]) {
        // Something half in the middle would make nonsense of all that follows.
        if self.file.as_mut().is_some_and(|file| file.write_all(what).is_err()) {
            self.remove();
        }
    }

    pub fn note(&mut self, notes: &[Note]) {
        let mut out = Vec::new();
        notes.iter().for_each(|note| note.pack(&mut out));
        self.write(&out);
    }

    pub fn remove(&mut self) {
        // Windows does not remove what is open.
        self.file = None;
        let _ = fs::remove_file(&self.path);
    }

    fn load(path: &Path) -> Option<Kept> {
        let content = fs::read(path).ok()?;
        let end = content.iter().position(|byte| *byte == b'\n')?;
        let head = serde_json::from_slice(&content[..end]).ok()?;
        let mut rest = Bytes(&content[end + 1..]);
        let offer = list::kept(&mut rest)?;
        let mut notes = Vec::new();
        let mut good = content.len() - rest.0.len();
        while let Some(note) = Note::unpack(&mut rest) {
            notes.push(note);
            good = content.len() - rest.0.len();
        }
        let age = fs::metadata(path).and_then(|about| about.modified()).ok().and_then(|time| SystemTime::now().duration_since(time).ok());
        let file = open_behind(path, good as u64).ok()?;
        Some(Kept { journal: Journal { path: path.to_path_buf(), file: Some(file) }, head, offer, notes, age: age.unwrap_or_default() })
    }

    /// All that are in a folder. What is none is removed: nobody else writes there.
    pub fn load_all(place: &Path) -> Vec<Kept> {
        let mut all = Vec::new();
        for entry in fs::read_dir(place).into_iter().flatten().flatten() {
            match Journal::load(&entry.path()) {
                Some(kept) => all.push(kept),
                None => drop(fs::remove_file(entry.path())),
            }
        }
        all
    }
}

/// Opens a file to write behind its good part, and cuts the rest off.
fn open_behind(path: &Path, good: u64) -> io::Result<File> {
    use std::io::{Seek, SeekFrom};
    let mut file = fs::OpenOptions::new().write(true).open(path)?;
    if file.metadata()?.len() != good {
        file.set_len(good)?;
    }
    file.seek(SeekFrom::End(0))?;
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::super::list::{Item, Kind};
    use super::*;

    #[test]
    fn keeps_every_note_that_is_whole() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join("unfinished");
        let item = |path: &str| Item { path: path.into(), kind: Kind::File, size: 5, modified: 6 };
        let offer = Offer { items: vec![item("a"), item("ü")], bytes: 10 };
        let head = Head { key: "00ff".into(), name: "Anna".into(), stage: "s".into(), folder: "f".into() };
        let mut journal = Journal::new(&place, &head, &offer, &[9; 32]).unwrap();
        let notes = [
            Note::Whole { at: 0, sum: [1; 32], name: "a (2)".into() },
            Note::Part { at: 1, name: "ü".into() },
            Note::Change(Change { at: 1, size: 7, modified: 8 }),
        ];
        journal.note(&notes[..2]);
        journal.note(&notes[2..]);
        drop(journal);
        let all = [&[Note::Secret([9; 32])], &notes[..]].concat();

        let path = fs::read_dir(&place).unwrap().next().unwrap().unwrap().path();
        let whole = fs::read(&path).unwrap();
        // Cut anywhere in the last note, and then written on.
        for cut in [0, 1, 5, 20] {
            fs::write(&path, &whole[..whole.len() - cut]).unwrap();
            let mut kept = Journal::load_all(&place).pop().unwrap();
            let good = if cut == 0 { 4 } else { 3 };
            assert_eq!((&kept.head, &kept.offer, &kept.notes[..]), (&head, &offer, &all[..good]), "{cut}");
            kept.journal.note(&[Note::Secret([3; 32])]);
            drop(kept);
            let mut kept = Journal::load_all(&place).pop().unwrap();
            assert_eq!(kept.notes.last(), Some(&Note::Secret([3; 32])));
            assert_eq!(kept.notes.len(), good + 1);
            kept.journal.note(&[]);
        }
        // Anything else that is there goes.
        fs::write(&path, &whole[..60]).unwrap();
        assert!(Journal::load_all(&place).is_empty() && !path.exists());
        assert!(Journal::load_all(&folder.path().join("gone")).is_empty());
    }
}
