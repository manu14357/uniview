//! Receiving the files, after the user has accepted them.
//!
//! All of it goes into a new folder with a name of our own first, next to where it belongs. Only when everything is there
//! and every checksum is right does it get its real names. If it ends before, that folder is removed with all in it. Only
//! when the connection breaks does it stay, with a journal of what is whole in it: see `again` and `journal`.

use std::collections::{BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::net::{Shutdown, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use rayon::prelude::*;
use rayon::ThreadPool;

use super::again::{sum_front, Beat, Change, Part, There};
use super::bytes::{hex, random, shown};
use super::end::{End, Reason};
use super::journal::{Head, Journal, Kept, Note};
use super::list::{self, files_in, last_piece, together, Item, Kind, Offer, SMALL};
use super::names::{free_room, new_file, settle};
use super::put::{read_small, STEP};
use super::secure::{
    drain, hang_up, open, read_some, sum_of, whole_in, Ears, Link, Lock, Mouth, Secret, Sum, BYTES, CANCEL, DONE, GOES_ON, PROBLEM, WHOLE, YES,
};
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
/// So long something that came only in part is kept.
pub const KEPT: Duration = Duration::from_secs(24 * 60 * 60);
const START: &str = "uniview-nearby-";
const ENDING: &str = ".uniview-part";

/// What has come, and what the other computer could not read.
#[derive(Debug, Default, PartialEq)]
pub struct Received {
    pub made: Vec<PathBuf>,
    pub left_out: Vec<String>,
}

/// The folder for all that is not complete yet.
struct Stage {
    path: PathBuf,
    journal: Option<Journal>,
    /// It stays when it is dropped: it may go on later.
    is_kept: bool,
}

impl Stage {
    fn new(folder: &Path) -> Result<Stage, End> {
        let number: [u8; 8] = random().map_err(|words| End::own(words, Reason::Other))?;
        let path = folder.join(format!("{START}{}{ENDING}", hex(&number)));
        fs::create_dir(&path).map_err(|error| End::of_disk(&error, &shown(&folder.to_string_lossy(), 200)))?;
        Ok(Stage { path, journal: None, is_kept: false })
    }

    fn note(&mut self, notes: &[Note]) {
        if let Some(journal) = self.journal.as_mut().filter(|_| !notes.is_empty()) {
            journal.note(notes);
        }
    }
}

impl Drop for Stage {
    fn drop(&mut self) {
        if self.is_kept {
            return;
        }
        if let Some(mut journal) = self.journal.take() {
            journal.remove();
        }
        // Another program can look at a new file for a moment.
        for wait in [0, 50, 200, 600] {
            thread::sleep(Duration::from_millis(wait));
            match fs::remove_dir_all(&self.path) {
                Ok(()) => return,
                Err(error) if error.kind() == ErrorKind::NotFound => return,
                Err(_) => {}
            }
        }
    }
}

/// Whether a folder has such a name as ours.
fn is_ours(path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let number = name.strip_prefix(START).and_then(|name| name.strip_suffix(ENDING));
    number.is_some_and(|number| number.len() == 16 && number.bytes().all(|byte| byte.is_ascii_hexdigit()))
}

/// Removes such folders that an app left behind which ended in the middle. Those of a day can still be in use, and those in
/// `kept` may go on.
pub fn tidy(folder: &Path, kept: &[PathBuf]) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let Ok(about) = entry.metadata() else { continue };
        let age = about.modified().ok().and_then(|time| SystemTime::now().duration_since(time).ok()).unwrap_or_default();
        if about.is_dir() && is_ours(&entry.path()) && !kept.contains(&entry.path()) && age > KEPT {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

/// What is being received, over all connections.
pub struct Unfinished {
    pub offer: Offer,
    /// Where its items are below the stage, and later below `folder`.
    places: Vec<PathBuf>,
    pub folder: PathBuf,
    stage: Stage,
    /// The checksums of the files that are whole, by their place in the list.
    whole: Vec<Option<[u8; 32]>>,
    /// The large file that has begun and is not whole.
    part: Option<usize>,
    /// False after a new start, until all has been read back from the drive.
    is_checked: bool,
}

impl Unfinished {
    /// Looks for room, and makes all the folders.
    pub fn new(offer: Offer, places: Vec<PathBuf>, folder: PathBuf) -> Result<Unfinished, End> {
        let stage = prepare(&offer, &places, &folder)?;
        Ok(Unfinished { whole: vec![None; offer.items.len()], offer, places, folder, stage, part: None, is_checked: true })
    }

    /// From now on it can go on also when the app was closed in between. `place` is for the journals.
    pub fn keeps_journal(&mut self, place: &Path, key: &[u8; 32], name: &str, secret: &Secret) {
        let head = Head { key: hex(key), name: name.to_string(), stage: self.stage.path.clone(), folder: self.folder.clone() };
        self.stage.journal = Journal::new(place, &head, &self.offer, secret);
    }

    /// What was in a journal. `None` if it is no good, and then all of it is removed.
    pub fn from_journal(kept: Kept) -> Option<(Unfinished, Secret)> {
        let Kept { journal, head, offer, notes, .. } = kept;
        // Nothing else is ever removed, whatever the journal says.
        if !is_ours(&head.stage) || head.stage.parent() != Some(head.folder.as_path()) {
            let mut journal = journal;
            journal.remove();
            return None;
        }
        let stage = Stage { path: head.stage, journal: Some(journal), is_kept: false };
        let whole = vec![None; offer.items.len()];
        let mut all = Unfinished { places: list::local(&offer.items)?, offer, folder: head.folder, stage, whole, part: None, is_checked: false };
        let mut last = None;
        for note in notes {
            match note {
                Note::Secret(secret) => last = Some(secret),
                Note::Whole { at, sum, name } => {
                    all.has_name(at, &name)?;
                    all.whole[at] = Some(sum);
                    all.part = all.part.filter(|part| *part != at);
                }
                Note::Part { at, name } => {
                    all.has_name(at, &name)?;
                    all.part = Some(at);
                }
                Note::Change(change) => {
                    *all.whole.get_mut(change.at)? = None;
                    all.part = all.part.filter(|part| *part != change.at);
                    all.offer.bytes = Change::apply(&[change], &mut all.offer.items)?;
                }
            }
        }
        last.map(|secret| {
            all.keeps(true);
            (all, secret)
        })
    }

    fn has_name(&mut self, at: usize, name: &str) -> Option<()> {
        let place = self.places.get_mut(at)?;
        let mut pieces = Path::new(name).components();
        let is_name = matches!((pieces.next(), pieces.next()), (Some(Component::Normal(_)), None));
        is_name.then(|| place.set_file_name(name))
    }

    pub fn stage(&self) -> &Path {
        &self.stage.path
    }

    pub fn belongs_to(&mut self, secret: &Secret) {
        self.stage.note(&[Note::Secret(*secret)]);
    }

    /// Whether it stays when it is dropped.
    pub fn keeps(&mut self, is_kept: bool) {
        self.stage.is_kept = is_kept;
    }

    /// So many files are whole.
    pub fn here(&self) -> u64 {
        self.whole.iter().flatten().count() as u64
    }

    fn path(&self, at: usize) -> PathBuf {
        self.stage.path.join(&self.places[at])
    }

    /// Says what is there, hears what has changed since, and makes ready for the rest.
    fn agree(&mut self, ears: &mut Ears, beat: &mut Beat, pool: &ThreadPool) -> Result<Option<Part>, End> {
        let transfer = beat.transfer;
        if !self.stage.path.is_dir() {
            // Somebody has removed it.
            (self.whole, self.part) = (vec![None; self.places.len()], None);
            fs::create_dir_all(&self.stage.path).map_err(|error| End::of_disk(&error, &last_piece(&self.folder)))?;
        }
        make_folders(&self.offer, &self.places, &self.stage.path)?;
        if !self.is_checked {
            self.check(beat, pool)?;
            self.is_checked = true;
        }
        let (mut part, sum) = self.read_part(beat, pool)?.unzip();
        let whole = self.whole.iter().enumerate().filter_map(|(at, sum)| Some((at, (*sum)?))).collect();
        let there = There { whole, part: part.as_ref().zip(sum).map(|(part, sum)| (part.at, part.length, sum)) };
        beat.mouth.say(BYTES, &there.pack())?;

        ears.until(None);
        let changes = Change::hear(ears, &self.offer.items, &|| !transfer.is_cancelled() && !transfer.is_left())?;
        for change in &changes {
            if self.part == Some(change.at) {
                (self.part, part) = (None, None);
                remove(&self.path(change.at))?;
            }
            if self.whole[change.at].take().is_some() {
                remove(&self.path(change.at))?;
            }
        }
        self.offer.bytes = Change::apply(&changes, &mut self.offer.items).ok_or(End::Nonsense)?;
        self.stage.note(&changes.into_iter().map(Note::Change).collect::<Vec<_>>());

        let sizes = self.offer.items.iter().zip(&self.whole).filter(|(_, sum)| sum.is_some()).map(|(item, _)| item.size);
        let bytes = sizes.sum::<u64>() + part.as_ref().map_or(0, |part| part.length);
        has_room(self.offer.bytes.saturating_sub(bytes), self.offer.items.len() as u64 - self.here(), &self.folder)?;
        transfer.expects(files_in(&self.offer.items).len() as u64, self.offer.bytes);
        transfer.stands(self.here(), bytes);
        Ok(part)
    }

    /// Opens the large file that was in the middle, behind what is there of it. With the checksum of that.
    fn read_part(&mut self, beat: &mut Beat, pool: &ThreadPool) -> Result<Option<(Part, [u8; 32])>, End> {
        let Some(at) = self.part else { return Ok(None) };
        let path = self.path(at);
        if let Ok(mut file) = fs::OpenOptions::new().read(true).write(true).open(&path) {
            let length = file.metadata().map_or(0, |about| about.len()).min(self.offer.items[at].size);
            // Checksums are made of whole steps.
            let length = length - length % STEP as u64;
            if length > 0 && file.set_len(length).is_ok() {
                if let Some((sum, front)) = sum_front(&mut file, length, beat, pool)? {
                    return Ok(Some((Part { at, file, sum, length }, front)));
                }
            }
        }
        self.part = None;
        remove(&path)?;
        Ok(None)
    }

    /// Nobody knows what has happened to the files since the app was closed. What is not as the journal says comes again, and
    /// what it does not know of is removed: else it would get a real name in the end.
    fn check(&mut self, beat: &mut Beat, pool: &ThreadPool) -> Result<(), End> {
        let begun = |at: &usize| self.whole[*at].is_some() || self.part == Some(*at);
        let known: HashSet<PathBuf> = (0..self.places.len()).filter(begun).map(|at| self.path(at)).collect();
        let mut folders = vec![self.stage.path.clone()];
        while let Some(folder) = folders.pop() {
            beat.goes_on()?;
            for entry in fs::read_dir(&folder).map_err(|error| End::of_disk(&error, &last_piece(&folder)))?.flatten() {
                if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                    folders.push(entry.path());
                } else if !known.contains(&entry.path()) {
                    remove(&entry.path())?;
                }
            }
        }
        let items = &self.offer.items;
        let files: Vec<usize> = files_in(items).into_iter().filter(|at| self.whole[*at].is_some()).collect();
        let (mut wrong, mut at) = (Vec::new(), 0);
        while at < files.len() {
            beat.goes_on()?;
            let group = &files[at..at + together(items, &files[at..])];
            at += group.len();
            let has_size = |at: &usize| fs::metadata(self.path(*at)).is_ok_and(|about| about.len() == items[*at].size);
            if let [one] = group {
                if items[*one].size > SMALL {
                    let file = File::open(self.path(*one)).ok().filter(|_| has_size(one));
                    let sum = match file {
                        Some(mut file) => sum_front(&mut file, items[*one].size, beat, pool)?.map(|(_, sum)| sum),
                        None => None,
                    };
                    wrong.extend((sum != self.whole[*one]).then_some(*one));
                    continue;
                }
            }
            let is_wrong = |at: &&usize| {
                let sum = read_small(&self.path(**at), items[**at].size).filter(|_| has_size(at)).map(|(_, sum)| sum);
                sum != self.whole[**at]
            };
            wrong.extend(pool.install(|| group.par_iter().filter(is_wrong).copied().collect::<Vec<_>>()));
        }
        for at in wrong {
            self.whole[at] = None;
            remove(&self.path(at))?;
        }
        Ok(())
    }
}

/// Removes a file that has to come again.
fn remove(path: &Path) -> Result<(), End> {
    let mut result = Ok(());
    // Another program can look at it for a moment.
    for wait in [0, 50, 200, 600] {
        thread::sleep(Duration::from_millis(wait));
        result = fs::remove_file(path);
        match &result {
            Err(error) if error.kind() != ErrorKind::NotFound => {}
            _ => return Ok(()),
        }
    }
    result.map_err(|error| End::of_disk(&error, &last_piece(path)))
}

/// Receives all that is not there yet, and gives it its real names.
pub fn receive(link: Link, unfinished: &mut Unfinished, transfer: &Transfer, pool: &ThreadPool) -> Result<Received, End> {
    let Link { stream, hung_up, mut ears, mouth, version, .. } = link;
    let mut beat = Beat::new(mouth, transfer);
    let agreed = beat.mouth.say(YES, &[]).and_then(|()| match version {
        GOES_ON.. => unfinished.agree(&mut ears, &mut beat, pool),
        _ => Ok(None),
    });
    let part = agreed.inspect_err(|end| {
        say_why(&mut beat.mouth, end);
        if !end.is_break() {
            hang_up(&stream);
        }
    })?;
    let (lock, next) = (ears.lock.clone(), ears.next);
    let (pieces, pieces_to_open) = mpsc::sync_channel::<Piece>(WAITING);
    let (opened, blocks) = mpsc::sync_channel::<Result<Vec<u8>, End>>(4);
    let (ends, end) = mpsc::channel::<()>();
    let (stream, hung_up) = (&stream, &*hung_up);
    thread::scope(|scope| {
        scope.spawn(move || {
            read_all(stream, hung_up, next, &pieces);
            drop(ends);
        });
        scope.spawn(move || open_all(&lock, &pieces_to_open, &opened, pool));
        let mut plain = Plain { blocks, now: Vec::new(), at: 0, beat };
        let result = store(&mut plain, unfinished, part, pool);
        let Plain { blocks, beat: Beat { mut mouth, .. }, .. } = plain;
        match &result {
            // If this does not arrive, the files are here all the same.
            Ok(_) => drop(mouth.say(DONE, &[])),
            Err(end) => say_why(&mut mouth, end),
        }
        drop(blocks);
        let _ = stream.shutdown(Shutdown::Write);
        // The other end reads the last word and hangs up.
        if !result.as_ref().is_err_and(End::is_break) {
            let _ = end.recv_timeout(Duration::from_secs(3));
        }
        hung_up.store(true, Ordering::Relaxed);
        let _ = stream.shutdown(Shutdown::Both);
        result
    })
}

/// What the other end is told about an end, also later when it comes back after a break. `None` if there is nothing to say.
pub fn word_of(end: &End) -> Option<(u8, Vec<u8>)> {
    match end {
        // Said back when it came from there: then it is known that it was heard.
        End::Cancelled | End::Withdrawn => Some((CANCEL, Vec::new())),
        End::Own { tell, .. } => Some((PROBLEM, vec![tell.byte()])),
        End::Nonsense => Some((PROBLEM, vec![Reason::Damaged.byte()])),
        _ => None,
    }
}

pub fn say_why(mouth: &mut Mouth, end: &End) {
    if let Some((kind, what)) = word_of(end) {
        let _ = mouth.say(kind, &what);
    }
}

/// Whether there is room for so many bytes in so many files.
fn has_room(bytes: u64, count: u64, folder: &Path) -> Result<(), End> {
    let needed = bytes.saturating_add(count.saturating_mul(EACH)).saturating_add(SPARE);
    if free_room(folder).is_some_and(|free| free < needed) {
        return Err(End::own("There is not enough room on the drive for these files. Make some room, or choose another folder for received files.", Reason::Room));
    }
    Ok(())
}

fn make_folders(offer: &Offer, places: &[PathBuf], stage: &Path) -> Result<(), End> {
    let mut folders: BTreeSet<&Path> = BTreeSet::new();
    for (item, place) in offer.items.iter().zip(places) {
        folders.extend(if item.kind == Kind::Folder { Some(place.as_path()) } else { place.parent() });
    }
    for place in folders {
        fs::create_dir_all(stage.join(place)).map_err(|error| End::of_disk(&error, &shown(&place.to_string_lossy(), 200)))?;
    }
    Ok(())
}

fn prepare(offer: &Offer, places: &[PathBuf], folder: &Path) -> Result<Stage, End> {
    fs::create_dir_all(folder).map_err(|error| End::of_disk(&error, &shown(&folder.to_string_lossy(), 200)))?;
    has_room(offer.bytes, offer.items.len() as u64, folder)?;
    let stage = Stage::new(folder)?;
    make_folders(offer, places, &stage.path)?;
    Ok(stage)
}

// ── From the network ───────────────────────────────────────────────────────

enum Piece {
    /// Whole messages, and the number of the first one.
    Sealed(u64, Vec<u8>),
    End(End),
}

fn read_all(stream: &TcpStream, hung_up: &AtomicBool, first: u64, out: &SyncSender<Piece>) {
    // There is always room for the rest of a message.
    let mut buffer = vec![0; IN + WHOLE];
    let (mut filled, mut next) = (0, first);
    let end = loop {
        match read_some(stream, &mut buffer[filled..], None, hung_up) {
            Ok(count) => filled += count,
            Err(end) => break end,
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
    beat: Beat<'a>,
}

impl Plain<'_> {
    fn take(&mut self, out: &mut [u8]) -> Result<(), End> {
        let mut filled = 0;
        while filled < out.len() {
            if self.at == self.now.len() {
                self.beat.goes_on()?;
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

/// The name of a file that was made, and its path below the stage if that is another one than planned.
fn name_it(path: &Path, place: &mut PathBuf) -> String {
    let name = path.file_name().unwrap_or_default();
    if place.file_name() != Some(name) {
        place.set_file_name(name);
    }
    name.to_string_lossy().into_owned()
}

/// Writes all files that are still to come into the stage, and then gives all of them their names.
fn store(plain: &mut Plain, unfinished: &mut Unfinished, mut begun: Option<Part>, pool: &ThreadPool) -> Result<Received, End> {
    let Unfinished { offer: Offer { items, .. }, places, folder, stage, whole, part, .. } = unfinished;
    let (items, folder) = (&*items, &*folder);
    let files: Vec<usize> = files_in(items).into_iter().filter(|at| whole[*at].is_none()).collect();
    let mut left_out = Vec::new();
    let mut buffer = Vec::new();
    let mut at = 0;
    while at < files.len() {
        let group = &files[at..at + together(items, &files[at..])];
        at += group.len();
        let mut small = Vec::new();
        for at in group {
            let item = &items[*at];
            let mut is_there = [0];
            plain.take(&mut is_there)?;
            match is_there {
                // What has begun is there on the other end too.
                [0] if *part != Some(*at) => left_out.push(shown(&item.path, 200)),
                [1] if item.size > SMALL => {
                    buffer.resize(STEP, 0);
                    let begun = match begun.take_if(|begun| begun.at == *at) {
                        Some(begun) => begun,
                        None => {
                            let (path, file) = new_file(&stage.path.join(&places[*at])).map_err(|error| End::of_disk(&error, &named(item)))?;
                            let name = name_it(&path, &mut places[*at]);
                            stage.note(&[Note::Part { at: *at, name }]);
                            *part = Some(*at);
                            Part { at: *at, file, sum: Sum::new(), length: 0 }
                        }
                    };
                    let sum = store_large(plain, item, begun, &mut buffer, pool)?;
                    (whole[*at], *part) = (Some(sum), None);
                    stage.note(&[Note::Whole { at: *at, sum, name: last_name(&places[*at]) }]);
                }
                [1] => {
                    let mut content = vec![0; item.size as usize];
                    plain.take(&mut content)?;
                    small.push((*at, stage.path.join(&places[*at]), content, plain.sum()?));
                }
                _ => return Err(End::Nonsense),
            }
        }
        plain.beat.goes_on()?;
        let transfer = plain.beat.transfer;
        let write = |(at, place, content, sum): &(usize, PathBuf, Vec<u8>, [u8; 32])| {
            let item = &items[*at];
            if sum_of(content) != *sum {
                return Err(damaged(item));
            }
            let written = new_file(place).and_then(|(path, mut file)| file.write_all(content).map(|()| (path, file)));
            let (path, file) = written.map_err(|error| End::of_disk(&error, &named(item)))?;
            finish(&file, item);
            transfer.moved(1, item.size);
            Ok((*at, path, *sum))
        };
        let written = pool.install(|| small.par_iter().map(write).collect::<Result<Vec<_>, End>>())?;
        let mut notes = Vec::with_capacity(written.len());
        for (at, path, sum) in written {
            whole[at] = Some(sum);
            notes.push(Note::Whole { at, sum, name: name_it(&path, &mut places[at]) });
        }
        stage.note(&notes);
    }
    // All is there. From here on nothing can go on that ends in the middle: it would come twice.
    if let Some(mut journal) = stage.journal.take() {
        journal.remove();
    }
    let mut made = Vec::new();
    let mut tops: Vec<PathBuf> = fs::read_dir(&stage.path)
        .and_then(|entries| entries.map(|entry| entry.map(|entry| entry.path())).collect())
        .map_err(|error| End::of_disk(&error, &last_piece(folder)))?;
    tops.sort_unstable();
    for top in tops {
        let name = settle(&top, folder).map_err(|error| End::of_disk(&error, &last_piece(&top)))?;
        made.push(folder.join(name));
    }
    // Empty now. Gone before the other end hears that all is done; if that fails, it is tried again when it is dropped.
    let _ = fs::remove_dir(&stage.path);
    Ok(Received { made, left_out })
}

/// Writes what is still to come of a file, and gives its checksum.
fn store_large(plain: &mut Plain, item: &Item, begun: Part, buffer: &mut [u8], pool: &ThreadPool) -> Result<[u8; 32], End> {
    let Part { mut file, mut sum, length, .. } = begun;
    let mut left = item.size - length;
    while left > 0 {
        plain.beat.goes_on()?;
        let length = left.min(buffer.len() as u64) as usize;
        plain.take(&mut buffer[..length])?;
        let block = &buffer[..length];
        let (written, ()) = pool.install(|| rayon::join(|| file.write_all(block), || sum.add(block)));
        written.map_err(|error| End::of_disk(&error, &named(item)))?;
        plain.beat.transfer.moved(0, length as u64);
        left -= length as u64;
    }
    let sum = sum.end();
    if plain.sum()? != sum {
        return Err(damaged(item));
    }
    finish(&file, item);
    plain.beat.transfer.moved(1, 0);
    Ok(sum)
}

fn last_name(place: &Path) -> String {
    place.file_name().unwrap_or_default().to_string_lossy().into_owned()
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
        tidy(folder.path(), &[]);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 4);
        tidy(&folder.path().join("gone"), &[]);
    }

    #[test]
    fn a_stage_goes_with_all_in_it() {
        let folder = tempfile::tempdir().unwrap();
        let stage = Stage::new(folder.path()).unwrap();
        fs::create_dir(stage.path.join("a")).unwrap();
        fs::write(stage.path.join("a").join("b"), "b").unwrap();
        drop(stage);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
        let mut kept = Stage::new(folder.path()).unwrap();
        kept.is_kept = true;
        drop(kept);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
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
