//! Receiving the files, after the user has accepted them.
//!
//! All of it goes into a new folder with a name of our own first, next to where it belongs. Only when everything is there
//! and every checksum is right does it get its real names. If it ends before, that folder is removed with all in it.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use rayon::ThreadPool;

use super::bytes::{hex, random, shown};
use super::end::{broken, End, Reason};
use super::list::{files_in, last_piece, together, Item, Kind, Offer, SMALL};
use super::names::{free_room, new_file, settle};
use super::put::{EVERY, STEP};
use super::secure::{drain, open, sum_of, whole_in, Link, Lock, Mouth, Sum, CANCEL, DONE, PROBLEM, SILENCE, TICK, WHOLE, YES};
use super::transfer::Transfer;

/// What is read from the network at a time.
const IN: usize = 1 << 20;
/// So many pieces from the network wait to be opened, and so many of them are opened at the same time.
const WAITING: usize = 32;
const OPENED: usize = 16;
/// Left free on the drive.
const SPARE: u64 = 64 << 20;
/// What a file takes beside its bytes, roughly.
const EACH: u64 = 4096;
const START: &str = "uniview-nearby-";
const ENDING: &str = ".uniview-part";

/// What has come, and what the other computer could not read.
#[derive(Debug, Default, PartialEq)]
pub struct Received {
    pub made: Vec<PathBuf>,
    pub left_out: Vec<String>,
}

/// The folder for all that is not complete yet.
struct Stage(PathBuf);

impl Stage {
    fn new(folder: &Path) -> Result<Stage, End> {
        let number: [u8; 8] = random().map_err(|words| End::own(words, Reason::Other))?;
        let path = folder.join(format!("{START}{}{ENDING}", hex(&number)));
        fs::create_dir(&path).map_err(|error| End::of_disk(&error, &shown(&folder.to_string_lossy(), 200)))?;
        Ok(Stage(path))
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        // Another program can look at a new file for a moment.
        for wait in [0, 50, 200, 600] {
            thread::sleep(Duration::from_millis(wait));
            match fs::remove_dir_all(&self.0) {
                Ok(()) => return,
                Err(error) if error.kind() == ErrorKind::NotFound => return,
                Err(_) => {}
            }
        }
    }
}

/// Removes such folders that an app left behind which ended in the middle. Those of a day can still be in use.
pub fn tidy(folder: &Path) {
    let is_ours = |name: &str| {
        let number = name.strip_prefix(START).and_then(|name| name.strip_suffix(ENDING));
        number.is_some_and(|number| number.len() == 16 && number.bytes().all(|byte| byte.is_ascii_hexdigit()))
    };
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(about) = entry.metadata() else { continue };
        let age = about.modified().ok().and_then(|time| SystemTime::now().duration_since(time).ok()).unwrap_or_default();
        if about.is_dir() && is_ours(&entry.file_name().to_string_lossy()) && age > Duration::from_secs(24 * 60 * 60) {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// Receives what was offered into `folder`. `places` are the paths of its items below that.
pub fn receive(link: Link, offer: &Offer, places: &[PathBuf], folder: &Path, transfer: &Transfer, pool: &ThreadPool) -> Result<Received, End> {
    let Link { stream, ears, mut mouth, .. } = link;
    let stage = match prepare(offer, places, folder) {
        Ok(stage) => stage,
        Err(end) => {
            say_why(&mut mouth, &end);
            return Err(end);
        }
    };
    mouth.say(YES, &[])?;
    let (lock, next) = (ears.lock.clone(), ears.next);
    let (pieces, pieces_to_open) = mpsc::sync_channel::<Piece>(WAITING);
    let (opened, blocks) = mpsc::sync_channel::<Result<Vec<u8>, End>>(4);
    let (ends, end) = mpsc::channel::<()>();
    let stream = &stream;
    thread::scope(|scope| {
        scope.spawn(move || {
            read_all(stream, next, &pieces);
            drop(ends);
        });
        scope.spawn(move || open_all(&lock, &pieces_to_open, &opened, pool));
        let mut plain = Plain { blocks, now: Vec::new(), at: 0, transfer, mouth, said: Instant::now() };
        let result = store(&mut plain, offer, places, stage, folder, pool);
        let Plain { blocks, mut mouth, .. } = plain;
        match &result {
            // If this does not arrive, the files are here all the same.
            Ok(_) => drop(mouth.say(DONE, &[])),
            Err(end) => say_why(&mut mouth, end),
        }
        drop(blocks);
        let _ = stream.shutdown(Shutdown::Write);
        // The other end reads the last word and hangs up.
        if !matches!(result, Err(End::Closed | End::Late)) {
            let _ = end.recv_timeout(Duration::from_secs(3));
        }
        let _ = stream.shutdown(Shutdown::Both);
        result
    })
}

fn say_why(mouth: &mut Mouth, end: &End) {
    let _ = match end {
        End::Cancelled => mouth.say(CANCEL, &[]),
        End::Own { tell, .. } => mouth.say(PROBLEM, &[tell.byte()]),
        End::Nonsense => mouth.say(PROBLEM, &[Reason::Damaged.byte()]),
        _ => Ok(()),
    };
}

/// Looks for room, and makes all the folders.
fn prepare(offer: &Offer, places: &[PathBuf], folder: &Path) -> Result<Stage, End> {
    let named = |path: &Path| shown(&path.to_string_lossy(), 200);
    fs::create_dir_all(folder).map_err(|error| End::of_disk(&error, &named(folder)))?;
    let needed = offer.bytes.saturating_add(offer.items.len() as u64 * EACH).saturating_add(SPARE);
    if free_room(folder).is_some_and(|free| free < needed) {
        return Err(End::own("There is not enough room on the drive for these files. Make some room, or choose another folder for received files.", Reason::Room));
    }
    let stage = Stage::new(folder)?;
    let mut folders: BTreeSet<&Path> = BTreeSet::new();
    for (item, place) in offer.items.iter().zip(places) {
        folders.extend(if item.kind == Kind::Folder { Some(place.as_path()) } else { place.parent() });
    }
    for place in folders {
        fs::create_dir_all(stage.0.join(place)).map_err(|error| End::of_disk(&error, &named(place)))?;
    }
    Ok(stage)
}

// ── From the network ───────────────────────────────────────────────────────

enum Piece {
    /// Whole messages, and the number of the first one.
    Sealed(u64, Vec<u8>),
    End(End),
}

fn read_all(mut stream: &TcpStream, first: u64, out: &SyncSender<Piece>) {
    let _ = stream.set_read_timeout(Some(SILENCE));
    // There is always room for the rest of a message.
    let mut buffer = vec![0; IN + WHOLE];
    let (mut filled, mut next) = (0, first);
    let end = loop {
        match stream.read(&mut buffer[filled..]) {
            Ok(0) => break End::Closed,
            Ok(count) => filled += count,
            Err(error) if error.kind() == ErrorKind::Interrupted => continue,
            Err(error) => break broken(error),
        }
        let (length, count) = whole_in(&buffer[..filled]);
        if length == 0 {
            continue;
        }
        if out.send(Piece::Sealed(next, buffer[..length].to_vec())).is_err() {
            // It has ended here. The other end hears of it only if what it sent is read.
            return drain(stream);
        }
        buffer.copy_within(length..filled, 0);
        filled -= length;
        next += count;
    };
    let _ = out.send(Piece::End(end));
}

fn open_all(lock: &Lock, pieces: &Receiver<Piece>, out: &SyncSender<Result<Vec<u8>, End>>, pool: &ThreadPool) {
    while let Ok(first) = pieces.recv() {
        let mut together = vec![first];
        together.extend(pieces.try_iter().take(OPENED - 1));
        let open_one = |piece: Piece| match piece {
            Piece::Sealed(first, bytes) => open(lock, first, &bytes),
            Piece::End(end) => (Vec::new(), Some(end)),
        };
        let opened: Vec<(Vec<u8>, Option<End>)> = pool.install(|| together.into_par_iter().map(open_one).collect());
        for (bytes, end) in opened {
            if !bytes.is_empty() && out.send(Ok(bytes)).is_err() {
                return;
            }
            if let Some(end) = end {
                let _ = out.send(Err(end));
                return;
            }
        }
    }
}

/// The bytes that the other end sent, one after the other.
struct Plain<'a> {
    blocks: Receiver<Result<Vec<u8>, End>>,
    now: Vec<u8>,
    at: usize,
    transfer: &'a Transfer,
    mouth: Mouth,
    /// When something was last said to the other end.
    said: Instant,
}

impl Plain<'_> {
    /// Between two steps: whether it still goes on. The other end hears now and then that it does.
    fn goes_on(&mut self) -> Result<(), End> {
        if self.transfer.is_cancelled() {
            return Err(End::Cancelled);
        }
        if self.said.elapsed() >= EVERY {
            self.said = Instant::now();
            // If that is not possible, the thread that reads knows better why.
            let _ = self.mouth.say(TICK, &[]);
        }
        Ok(())
    }

    fn take(&mut self, out: &mut [u8]) -> Result<(), End> {
        let mut filled = 0;
        while filled < out.len() {
            if self.at == self.now.len() {
                self.goes_on()?;
                match self.blocks.recv_timeout(Duration::from_millis(200)) {
                    Ok(block) => (self.now, self.at) = (block?, 0),
                    Err(RecvTimeoutError::Timeout) => {}
                    Err(RecvTimeoutError::Disconnected) => return Err(End::Closed),
                }
                continue;
            }
            let count = (out.len() - filled).min(self.now.len() - self.at);
            out[filled..filled + count].copy_from_slice(&self.now[self.at..self.at + count]);
            filled += count;
            self.at += count;
        }
        Ok(())
    }

    fn sum(&mut self) -> Result<[u8; 32], End> {
        let mut sum = [0; 32];
        self.take(&mut sum)?;
        Ok(sum)
    }
}

// ── Onto the drive ─────────────────────────────────────────────────────────

/// Writes all files into the stage, and then gives them their names.
fn store(plain: &mut Plain, offer: &Offer, places: &[PathBuf], stage: Stage, folder: &Path, pool: &ThreadPool) -> Result<Received, End> {
    let items = &offer.items;
    let files = files_in(items);
    let mut left_out = Vec::new();
    let mut buffer = Vec::new();
    let mut at = 0;
    while at < files.len() {
        let group = &files[at..at + together(items, &files[at..])];
        at += group.len();
        let mut small = Vec::new();
        for at in group {
            let (item, place) = (&items[*at], stage.0.join(&places[*at]));
            let mut is_there = [0];
            plain.take(&mut is_there)?;
            match is_there {
                [0] => left_out.push(shown(&item.path, 200)),
                [1] if item.size > SMALL => {
                    buffer.resize(STEP, 0);
                    store_large(plain, item, &place, &mut buffer, pool)?;
                }
                [1] => {
                    let mut content = vec![0; item.size as usize];
                    plain.take(&mut content)?;
                    small.push((item, place, content, plain.sum()?));
                }
                _ => return Err(End::Nonsense),
            }
        }
        plain.goes_on()?;
        let transfer = plain.transfer;
        let written: Result<(), End> = pool.install(|| {
            small.par_iter().try_for_each(|(item, place, content, sum)| {
                if sum_of(content) != *sum {
                    return Err(damaged(item));
                }
                let written = new_file(place).and_then(|(_, mut file)| file.write_all(content).map(|()| file));
                finish(&written.map_err(|error| End::of_disk(&error, &named(item)))?, item);
                transfer.moved(1, item.size);
                Ok(())
            })
        });
        written?;
    }
    let mut made = Vec::new();
    let mut tops: Vec<PathBuf> = fs::read_dir(&stage.0)
        .and_then(|entries| entries.map(|entry| entry.map(|entry| entry.path())).collect())
        .map_err(|error| End::of_disk(&error, &last_piece(folder)))?;
    tops.sort_unstable();
    for top in tops {
        let name = settle(&top, folder).map_err(|error| End::of_disk(&error, &last_piece(&top)))?;
        made.push(folder.join(name));
    }
    Ok(Received { made, left_out })
}

fn store_large(plain: &mut Plain, item: &Item, place: &Path, buffer: &mut [u8], pool: &ThreadPool) -> Result<(), End> {
    let (_, mut file) = new_file(place).map_err(|error| End::of_disk(&error, &named(item)))?;
    let mut sum = Sum::new();
    let mut left = item.size;
    while left > 0 {
        plain.goes_on()?;
        let length = left.min(buffer.len() as u64) as usize;
        plain.take(&mut buffer[..length])?;
        let block = &buffer[..length];
        let (written, ()) = pool.install(|| rayon::join(|| file.write_all(block), || sum.add(block)));
        written.map_err(|error| End::of_disk(&error, &named(item)))?;
        plain.transfer.moved(0, length as u64);
        left -= length as u64;
    }
    if plain.sum()? != sum.end() {
        return Err(damaged(item));
    }
    finish(&file, item);
    plain.transfer.moved(1, 0);
    Ok(())
}

fn named(item: &Item) -> String {
    shown(item.path.rsplit('/').next().unwrap_or_default(), 120)
}

fn damaged(item: &Item) -> End {
    End::own(format!("“{}” did not arrive as it was sent, so nothing was kept. Try again.", named(item)), Reason::Damaged)
}

/// The time and the mark that the file had.
fn finish(file: &File, item: &Item) {
    if let Some(time) = UNIX_EPOCH.checked_add(Duration::from_millis(item.modified)).filter(|_| item.modified > 0) {
        let _ = file.set_modified(time);
    }
    #[cfg(unix)]
    if item.kind == Kind::Program {
        use std::os::unix::fs::PermissionsExt;
        let _ = file.set_permissions(fs::Permissions::from_mode(0o755));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_only_what_it_left_behind_itself() {
        let folder = tempfile::tempdir().unwrap();
        let old = SystemTime::now() - Duration::from_secs(30 * 60 * 60);
        let make = |name: &str, time: Option<SystemTime>| {
            let path = folder.path().join(name);
            fs::write(&path, "").unwrap();
            if let Some(time) = time {
                fs::OpenOptions::new().write(true).open(&path).unwrap().set_modified(time).unwrap();
            }
        };
        // Files with such names are not ours, and a new folder can be in use.
        make("uniview-nearby-0123456789abcdef.uniview-part", Some(old));
        make("photos.uniview-part", Some(old));
        fs::create_dir(folder.path().join("uniview-nearby-fedcba9876543210.uniview-part")).unwrap();
        fs::create_dir(folder.path().join("uniview-nearby-mine.uniview-part")).unwrap();
        tidy(folder.path());
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 4);
        tidy(&folder.path().join("gone"));
    }

    #[test]
    fn a_stage_goes_with_all_in_it() {
        let folder = tempfile::tempdir().unwrap();
        let stage = Stage::new(folder.path()).unwrap();
        fs::create_dir(stage.0.join("a")).unwrap();
        fs::write(stage.0.join("a").join("b"), "b").unwrap();
        drop(stage);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
        assert!(Stage::new(&folder.path().join("gone")).is_err());
    }

    #[test]
    fn needs_room() {
        let folder = tempfile::tempdir().unwrap();
        let item = Item { path: "a".into(), kind: Kind::File, size: u64::MAX / 2, modified: 0 };
        let offer = Offer { bytes: item.size, items: vec![item] };
        if free_room(folder.path()).is_some() {
            assert!(matches!(prepare(&offer, &["a".into()], folder.path()), Err(End::Own { tell: Reason::Room, .. })));
        }
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }
}
