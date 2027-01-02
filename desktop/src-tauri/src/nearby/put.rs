//! Sending the files, once the other computer has taken the list.
//!
//! Three threads hand blocks on to each other: one reads the files, one seals, one writes to the network. So each of
//! them only waits for what is really slower. Nothing waits for an answer: the other end speaks only when all is stored,
//! or when it has to stop.
//!
//! For each file of the list, in its order, there comes a 1, its bytes and its checksum; or a 0 if it could not be read.
//! After a break only those come that are not there yet, and of the one in the middle only its rest: see `again`.

use std::fs::{self, File};
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread;
use std::time::Duration;

use rayon::prelude::*;
use rayon::ThreadPool;

use super::again::{sum_front, Beat, Change, Part, There};
use super::end::{End, Reason};
use super::list::{files_in, last_piece, time_of, together, Found, Item, SMALL};
use super::secure::{end_by, hang_up, seal, sum_of, Ears, Link, Lock, Sum, BYTES, CANCEL, DONE, GOES_ON, MOST, PROBLEM, TICK};
use super::transfer::Transfer;

/// Of a file, at a time.
pub const STEP: usize = 1 << 20;
/// As many messages are sealed together.
const BLOCK: usize = 16 * MOST;
/// So many blocks wait for the next thread.
const WAITING: usize = 4;
/// How often something is said when there is nothing to say.
pub const EVERY: Duration = Duration::from_secs(5);
/// So many files are looked at together before it goes on.
const LOOKED_AT: usize = 1024;

struct Block {
    kind: u8,
    bytes: Vec<u8>,
    /// How many files end in it, and how many of its bytes are of files.
    files: u64,
    content: u64,
}

struct Sealed {
    bytes: Vec<u8>,
    files: u64,
    content: u64,
}

/// What is sent, and what is known of how far it is. It stays the same over all connections.
pub struct Parcel {
    pub found: Found,
    /// Of the files that went out, by their place in the list.
    sums: Vec<Option<[u8; 32]>>,
    /// The names of the files that could not be read the last time.
    pub unread: Vec<String>,
    /// The other user has said yes.
    pub is_accepted: bool,
    /// So much was there when it last went on: files, and then bytes.
    pub there: (u64, u64),
}

impl Parcel {
    pub fn new(found: Found) -> Parcel {
        Parcel { sums: vec![None; found.items.len()], found, unread: Vec::new(), is_accepted: false, there: (0, 0) }
    }
}

/// What has still to go out: these files, and of one of them only what is behind this part.
struct Rest {
    files: Vec<usize>,
    part: Option<Part>,
}

/// Sends all that is not there yet, and comes back when it is stored.
pub fn send(link: Link, parcel: &mut Parcel, transfer: &Transfer, pool: &ThreadPool) -> Result<(), End> {
    let Link { stream, hung_up, mut ears, mouth, version, .. } = link;
    let mut beat = Beat::new(mouth, transfer);
    let mut rest = Rest { files: files_in(&parcel.found.items), part: None };
    if version >= GOES_ON {
        rest = agree(&mut ears, &mut beat, parcel, pool).inspect_err(|end| {
            if *end == End::Cancelled {
                let _ = beat.mouth.say(CANCEL, &[]);
                hang_up(&stream);
            }
        })?;
    }
    let (lock, next) = (beat.mouth.lock.clone(), beat.mouth.next);
    let Parcel { found, sums, unread, .. } = parcel;
    let found = &*found;
    let (blocks, blocks_to_seal) = mpsc::sync_channel::<Block>(WAITING);
    let (sealed, sealed_to_write) = mpsc::sync_channel::<Sealed>(WAITING);
    let (is_over, is_all_read) = (AtomicBool::new(false), AtomicBool::new(false));
    let (stream, hung_up, is_over, is_all_read) = (&stream, &*hung_up, &is_over, &is_all_read);
    thread::scope(|scope| {
        let reading = scope.spawn(move || read_all(found, rest, sums, blocks, transfer, is_over, is_all_read, pool));
        scope.spawn(move || seal_all(&lock, next, &blocks_to_seal, &sealed, pool));
        scope.spawn(move || write_all(stream, hung_up, sealed_to_write, transfer, is_over));
        let heard = hear_end(&mut ears, transfer, is_all_read);
        is_over.store(true, Ordering::Relaxed);
        if heard.is_err() {
            // Whoever still writes is not held up any more.
            let _ = stream.shutdown(Shutdown::Both);
        }
        let read = reading.join().unwrap_or(Err(End::Closed));
        // Also when the connection breaks after this: all may be there, only the word of it did not arrive.
        if let Ok(left_out) = &read {
            unread.clone_from(left_out);
        }
        match (heard, read) {
            (Ok(()), read) => read.map(|_| ()),
            // It was heard there. If the connection broke instead, it has still to be said.
            (Err(End::Withdrawn), _) if transfer.is_cancelled() => Err(End::Cancelled),
            // What went wrong here is the reason for all else.
            (_, Err(end @ End::Own { .. })) => Err(end),
            (Err(end), _) => Err(end),
        }
    })
}

/// Listens until the other end has stored all of it.
fn hear_end(ears: &mut Ears, transfer: &Transfer, is_all_read: &AtomicBool) -> Result<(), End> {
    ears.until(None);
    loop {
        match ears.hear()? {
            (TICK, _) => {}
            (DONE, _) if is_all_read.load(Ordering::SeqCst) => return Ok(()),
            (kind, what) => return Err(end_by(kind, &what)),
        }
        // Until all is read, the thread that reads tells the other end.
        if (transfer.is_cancelled() || transfer.is_left()) && is_all_read.load(Ordering::SeqCst) {
            return Err(End::Closed);
        }
    }
}

// ── What is there already ──────────────────────────────────────────────────

/// Hears what is there, and says which files are not the same any more.
fn agree(ears: &mut Ears, beat: &mut Beat, parcel: &mut Parcel, pool: &ThreadPool) -> Result<Rest, End> {
    let transfer = beat.transfer;
    let goes_on = || !transfer.is_cancelled() && !transfer.is_left();
    // It may have to read all that it has before.
    ears.until(None);
    let there = There::hear(ears, &parcel.found.items, &goes_on)?;
    beat.goes_on()?;
    let is_new = there == There::default();
    let mut changes = if is_new { Vec::new() } else { look_again(parcel, &there, beat, pool)? };
    let mut part = None;
    if let Some((at, length, sum)) = there.part.filter(|(at, ..)| changes.binary_search_by_key(at, |change| change.at).is_err()) {
        part = part_of(&parcel.found.places[at], at, length, &sum, beat, pool)?;
        if part.is_none() {
            let Item { size, modified, .. } = parcel.found.items[at];
            changes.insert(changes.partition_point(|change| change.at < at), Change { at, size, modified });
        }
    }
    beat.mouth.say(BYTES, &Change::pack(&changes))?;

    let items = &mut parcel.found.items;
    parcel.found.bytes = Change::apply(&changes, items).ok_or(End::Nonsense)?;
    let mut is_whole = vec![false; items.len()];
    there.whole.iter().for_each(|(at, _)| is_whole[*at] = true);
    changes.iter().for_each(|change| is_whole[change.at] = false);
    let all = files_in(items);
    let (whole, files): (Vec<usize>, Vec<usize>) = all.iter().partition(|at| is_whole[**at]);
    let bytes = whole.iter().map(|at| items[*at].size).sum::<u64>() + part.as_ref().map_or(0, |part| part.length);
    parcel.there = (whole.len() as u64, bytes);
    transfer.expects(all.len() as u64, parcel.found.bytes);
    transfer.stands(whole.len() as u64, bytes);
    Ok(Rest { files, part })
}

/// The files that are not as they were. One that is whole there can be gone here.
fn look_again(parcel: &Parcel, there: &There, beat: &mut Beat, pool: &ThreadPool) -> Result<Vec<Change>, End> {
    let Parcel { found: Found { items, places, .. }, sums, .. } = parcel;
    let mut changes = Vec::new();
    for files in files_in(items).chunks(LOOKED_AT) {
        // On a network drive each of them takes a while.
        beat.goes_on()?;
        let look = |at: &usize| {
            let about = fs::metadata(&places[*at]).ok().filter(|about| about.is_file())?;
            let (size, modified) = (about.len(), time_of(&about));
            ((size, modified) != (items[*at].size, items[*at].modified)).then_some(Change { at: *at, size, modified })
        };
        changes.extend(pool.install(|| files.par_iter().filter_map(look).collect::<Vec<_>>()));
    }
    // What is there has to be what went out.
    for (at, sum) in &there.whole {
        if sums[*at].is_some_and(|sent| sent != *sum) {
            if let Err(place) = changes.binary_search_by_key(at, |change| change.at) {
                changes.insert(place, Change { at: *at, size: items[*at].size, modified: items[*at].modified });
            }
        }
    }
    Ok(changes)
}

/// Opens a file behind the part that is there. `None` if that is not the beginning of this file.
fn part_of(place: &Path, at: usize, length: u64, there: &[u8; 32], beat: &mut Beat, pool: &ThreadPool) -> Result<Option<Part>, End> {
    let Ok(mut file) = File::open(place) else { return Ok(None) };
    let Some((sum, front)) = sum_front(&mut file, length, beat, pool)? else { return Ok(None) };
    Ok((front == *there).then_some(Part { at, file, sum, length }))
}

// ── Reading ────────────────────────────────────────────────────────────────

/// Fills blocks, and hands on those that are full.
struct Filler {
    out: SyncSender<Block>,
    block: Block,
}

impl Filler {
    fn empty(capacity: usize) -> Block {
        Block { kind: BYTES, bytes: Vec::with_capacity(capacity), files: 0, content: 0 }
    }

    fn add(&mut self, mut what: &[u8], is_content: bool) -> Result<(), End> {
        while !what.is_empty() {
            let (now, later) = what.split_at(what.len().min(BLOCK - self.block.bytes.len()));
            self.block.bytes.extend_from_slice(now);
            if is_content {
                self.block.content += now.len() as u64;
            }
            what = later;
            if self.block.bytes.len() == BLOCK {
                self.hand_on()?;
            }
        }
        Ok(())
    }

    fn hand_on(&mut self) -> Result<(), End> {
        let block = std::mem::replace(&mut self.block, Self::empty(BLOCK));
        self.out.send(block).map_err(|_| End::Closed)
    }

    /// The last word, in place of what is not handed on yet.
    fn end(&mut self, kind: u8, bytes: Vec<u8>) {
        let _ = self.out.send(Block { kind, bytes, files: 0, content: 0 });
    }
}

#[allow(clippy::too_many_arguments)]
fn read_all(
    found: &Found,
    rest: Rest,
    sums: &mut [Option<[u8; 32]>],
    out: SyncSender<Block>,
    transfer: &Transfer,
    is_over: &AtomicBool,
    is_all_read: &AtomicBool,
    pool: &ThreadPool,
) -> Result<Vec<String>, End> {
    let mut filler = Filler { out, block: Filler::empty(BLOCK) };
    let goes_on = || {
        if transfer.is_cancelled() {
            return Err(End::Cancelled);
        }
        if is_over.load(Ordering::Relaxed) || transfer.is_left() {
            return Err(End::Closed);
        }
        Ok(())
    };
    match read_files(found, rest, sums, &mut filler, &goes_on, pool) {
        Ok(left_out) => {
            // Said before the last block goes: the answer to it can be quick.
            is_all_read.store(true, Ordering::SeqCst);
            filler.hand_on()?;
            Ok(left_out)
        }
        Err(end) => {
            match &end {
                End::Cancelled => filler.end(CANCEL, Vec::new()),
                End::Own { tell, .. } => filler.end(PROBLEM, vec![tell.byte()]),
                _ => {}
            }
            Err(end)
        }
    }
}

fn read_files(
    found: &Found,
    rest: Rest,
    sums: &mut [Option<[u8; 32]>],
    filler: &mut Filler,
    goes_on: &dyn Fn() -> Result<(), End>,
    pool: &ThreadPool,
) -> Result<Vec<String>, End> {
    let Rest { files, mut part } = rest;
    let mut left_out = Vec::new();
    let mut buffer = Vec::new();
    let mut at = 0;
    while at < files.len() {
        goes_on()?;
        let group = &files[at..at + together(&found.items, &files[at..])];
        at += group.len();
        if let [one] = group {
            let (place, size) = (&found.places[*one], found.items[*one].size);
            if size > SMALL {
                let begun = part.take_if(|part| part.at == *one);
                let Some(begun) = begun.or_else(|| File::open(place).ok().map(|file| Part { at: *one, file, sum: Sum::new(), length: 0 })) else {
                    left_out.push(last_piece(place));
                    filler.add(&[0], false)?;
                    continue;
                };
                buffer.resize(STEP, 0);
                sums[*one] = Some(send_large(begun, place, size, &mut buffer, filler, goes_on, pool)?);
                continue;
            }
        }
        let read_one = |at: &usize| read_small(&found.places[*at], found.items[*at].size);
        let read: Vec<Option<(Vec<u8>, [u8; 32])>> = pool.install(|| group.par_iter().map(read_one).collect());
        for (content, at) in read.into_iter().zip(group) {
            let Some((content, sum)) = content else {
                left_out.push(last_piece(&found.places[*at]));
                filler.add(&[0], false)?;
                continue;
            };
            filler.add(&[1], false)?;
            filler.add(&content, true)?;
            filler.add(&sum, false)?;
            filler.block.files += 1;
            sums[*at] = Some(sum);
        }
    }
    Ok(left_out)
}

/// `None` if it cannot be read, or is shorter than it was.
pub fn read_small(place: &Path, size: u64) -> Option<(Vec<u8>, [u8; 32])> {
    let mut content = Vec::with_capacity(size as usize);
    File::open(place).ok()?.take(size).read_to_end(&mut content).ok()?;
    let sum = (content.len() as u64 == size).then(|| sum_of(&content))?;
    Some((content, sum))
}

/// Gives the checksum of the whole file.
fn send_large(
    begun: Part,
    place: &Path,
    size: u64,
    buffer: &mut [u8],
    filler: &mut Filler,
    goes_on: &dyn Fn() -> Result<(), End>,
    pool: &ThreadPool,
) -> Result<[u8; 32], End> {
    filler.add(&[1], false)?;
    let Part { mut file, mut sum, length, .. } = begun;
    let mut left = size - length;
    while left > 0 {
        goes_on()?;
        let length = left.min(buffer.len() as u64) as usize;
        let block = &mut buffer[..length];
        file.read_exact(block).map_err(|error| {
            let words = match error.kind() {
                ErrorKind::UnexpectedEof => format!("“{}” was changed while it was sent. Try again.", last_piece(place)),
                _ => format!("“{}” could not be read to its end: {error}", last_piece(place)),
            };
            End::own(words, Reason::Source)
        })?;
        pool.install(|| sum.add(block));
        filler.add(block, true)?;
        left -= length as u64;
    }
    let sum = sum.end();
    filler.add(&sum, false)?;
    filler.block.files += 1;
    Ok(sum)
}

// ── Sealing and writing ────────────────────────────────────────────────────

fn seal_all(lock: &Lock, first: u64, blocks: &Receiver<Block>, out: &SyncSender<Sealed>, pool: &ThreadPool) {
    let mut next = first;
    loop {
        let block = match blocks.recv_timeout(EVERY) {
            Ok(block) => block,
            // A slow drive is no reason to hang up.
            Err(RecvTimeoutError::Timeout) => Block { kind: TICK, bytes: Vec::new(), files: 0, content: 0 },
            Err(RecvTimeoutError::Disconnected) => return,
        };
        let Ok((bytes, count)) = pool.install(|| seal(lock, next, block.kind, &block.bytes)) else { return };
        next += count;
        if out.send(Sealed { bytes, files: block.files, content: block.content }).is_err() {
            return;
        }
    }
}

fn write_all(mut stream: &TcpStream, hung_up: &AtomicBool, sealed: Receiver<Sealed>, transfer: &Transfer, is_over: &AtomicBool) {
    while let Ok(block) = sealed.recv() {
        if stream.write_all(&block.bytes).is_err() {
            drop(sealed);
            // The other end may have said why, and it is heard on another thread.
            for _ in 0..40 {
                if is_over.load(Ordering::Relaxed) {
                    return;
                }
                thread::sleep(Duration::from_millis(50));
            }
            hung_up.store(true, Ordering::Relaxed);
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
        transfer.moved(block.files, block.content);
    }
    let _ = stream.shutdown(Shutdown::Write);
}
