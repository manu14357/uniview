//! Sending the files, once the other computer has taken the list.
//!
//! Three threads hand blocks on to each other: one reads the files, one seals, one writes to the network. So each of
//! them only waits for what is really slower. Nothing waits for an answer: the other end speaks only when all is stored,
//! or when it has to stop.
//!
//! For each file of the list, in its order, there comes a 1, its bytes and its checksum; or a 0 if it could not be read.

use std::fs::File;
use std::io::{ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, SyncSender};
use std::thread;
use std::time::Duration;

use rayon::prelude::*;
use rayon::ThreadPool;

use super::end::{End, Reason};
use super::list::{files_in, last_piece, together, Found, SMALL};
use super::secure::{end_by, seal, sum_of, Ears, Link, Lock, Sum, BYTES, CANCEL, DONE, MOST, PROBLEM, TICK};
use super::transfer::Transfer;

/// Of a file, at a time.
pub const STEP: usize = 1 << 20;
/// As many messages are sealed together.
const BLOCK: usize = 16 * MOST;
/// So many blocks wait for the next thread.
const WAITING: usize = 4;
/// How often something is said when there is nothing to say.
pub const EVERY: Duration = Duration::from_secs(5);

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

/// Gives the names of the files that could not be read.
pub fn send(link: Link, found: &Found, transfer: &Transfer, pool: &ThreadPool) -> Result<Vec<String>, End> {
    let Link { stream, mut ears, mouth, .. } = link;
    let (lock, next) = (mouth.lock.clone(), mouth.next);
    let (blocks, blocks_to_seal) = mpsc::sync_channel::<Block>(WAITING);
    let (sealed, sealed_to_write) = mpsc::sync_channel::<Sealed>(WAITING);
    let (is_over, is_all_read) = (AtomicBool::new(false), AtomicBool::new(false));
    let (stream, is_over, is_all_read) = (&stream, &is_over, &is_all_read);
    thread::scope(|scope| {
        let reading = scope.spawn(move || read_all(found, blocks, transfer, is_over, is_all_read, pool));
        scope.spawn(move || seal_all(&lock, next, &blocks_to_seal, &sealed, pool));
        scope.spawn(move || write_all(stream, sealed_to_write, transfer, is_over));
        let heard = hear_end(&mut ears, transfer, is_all_read);
        is_over.store(true, Ordering::Relaxed);
        if heard.is_err() {
            // Whoever still writes is not held up any more.
            let _ = stream.shutdown(Shutdown::Both);
        }
        let read = reading.join().unwrap_or(Err(End::Closed));
        match (heard, read) {
            (Ok(()), read) => read,
            _ if transfer.is_cancelled() => Err(End::Cancelled),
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
        if transfer.is_cancelled() && is_all_read.load(Ordering::SeqCst) {
            return Err(End::Cancelled);
        }
    }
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

fn read_all(
    found: &Found,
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
        if is_over.load(Ordering::Relaxed) {
            return Err(End::Closed);
        }
        Ok(())
    };
    match read_files(found, &mut filler, &goes_on, pool) {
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

fn read_files(found: &Found, filler: &mut Filler, goes_on: &dyn Fn() -> Result<(), End>, pool: &ThreadPool) -> Result<Vec<String>, End> {
    let files = files_in(&found.items);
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
                let Ok(file) = File::open(place) else {
                    left_out.push(last_piece(place));
                    filler.add(&[0], false)?;
                    continue;
                };
                buffer.resize(STEP, 0);
                send_large(file, place, size, &mut buffer, filler, goes_on, pool)?;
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
        }
    }
    Ok(left_out)
}

/// `None` if it cannot be read, or is shorter than it was.
fn read_small(place: &Path, size: u64) -> Option<(Vec<u8>, [u8; 32])> {
    let mut content = Vec::with_capacity(size as usize);
    File::open(place).ok()?.take(size).read_to_end(&mut content).ok()?;
    let sum = (content.len() as u64 == size).then(|| sum_of(&content))?;
    Some((content, sum))
}

fn send_large(
    mut file: File,
    place: &Path,
    size: u64,
    buffer: &mut [u8],
    filler: &mut Filler,
    goes_on: &dyn Fn() -> Result<(), End>,
    pool: &ThreadPool,
) -> Result<(), End> {
    filler.add(&[1], false)?;
    let mut sum = Sum::new();
    let mut left = size;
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
    filler.add(&sum.end(), false)?;
    filler.block.files += 1;
    Ok(())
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

fn write_all(mut stream: &TcpStream, sealed: Receiver<Sealed>, transfer: &Transfer, is_over: &AtomicBool) {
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
            let _ = stream.shutdown(Shutdown::Both);
            return;
        }
        transfer.moved(block.files, block.content);
    }
    let _ = stream.shutdown(Shutdown::Write);
}
