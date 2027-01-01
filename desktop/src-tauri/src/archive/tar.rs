//! TAR files, by themselves or packed as a whole with gzip. They have no list: one file follows the other, each with its
//! name before it. In a plain one the contents are skipped; a packed one has to be unpacked to see what is in it.

use std::cell::Cell;
use std::collections::HashMap;
use std::fmt;
use std::io::{self, BufWriter, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::UNIX_EPOCH;

use flate2::read::MultiGzDecoder;
use flate2::write::GzEncoder;
use flate2::Compression;
use tar::{Builder, EntryType, Header};

use super::paths::{clean, Kind};
use super::source::Source;
use super::{in_threads, in_words, last_piece, read_in_words, threads_for, Directory, Entry, Key, Out, Packed, Packer, Place, QUIET, STEP, TOGETHER};
use crate::item::Progress;

/// No more than this is unpacked to see what is in an archive, and no more files than these are listed.
const MOST_UNPACKED: u64 = 8 << 30;
const MOST_FILES: usize = 4_000_000;
/// What stands between two files, such as a long name, is kept in memory by the library, however long it says it is.
const MOST_BETWEEN: u64 = 4 << 20;
/// Names are far apart in an archive of large files.
const SMALL_STEP: usize = 1 << 14;

#[derive(Debug)]
struct TooLarge;

impl fmt::Display for TooLarge {
    fn fmt(&self, out: &mut fmt::Formatter<'_>) -> fmt::Result {
        out.write_str("there is too much in it")
    }
}

impl std::error::Error for TooLarge {}

fn archive_in_words(error: &io::Error, archive: &Path, kind: Kind) -> String {
    let name = last_piece(archive);
    if error.get_ref().is_some_and(|cause| cause.is::<TooLarge>()) {
        return format!("“{name}” is too large to open like a folder: unpacked it has more than 8 GB, or more than 4 million files.");
    }
    if error.raw_os_error().is_some() {
        return in_words(error, archive, "read");
    }
    format!("“{name}” is damaged, or not a {} file.", kind.name())
}

// ── Reading ────────────────────────────────────────────────────────────────

enum Stream<'a> {
    Plain(Source<'a>),
    Packed(Box<MultiGzDecoder<Source<'a>>>),
}

/// What the library reads from, and how much more it may read.
struct Tape<'a> {
    stream: Stream<'a>,
    at: u64,
    /// Of all.
    left: u64,
    /// Until the next file.
    between: &'a Cell<u64>,
}

impl Read for Tape<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        let most = self.left.min(self.between.get());
        if most == 0 {
            return Err(io::Error::other(TooLarge));
        }
        let most = usize::try_from(most).unwrap_or(usize::MAX).min(out.len());
        let count = match &mut self.stream {
            Stream::Plain(source) => source.read(&mut out[..most])?,
            Stream::Packed(source) => source.read(&mut out[..most])?,
        };
        self.at += count as u64;
        self.left -= count as u64;
        self.between.set(self.between.get() - count as u64);
        Ok(count)
    }
}

/// The library only ever goes forward, from where it is. In a packed stream that means to unpack what is between.
impl Seek for Tape<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        if let Stream::Plain(source) = &mut self.stream {
            self.at = source.seek(to)?;
            return Ok(self.at);
        }
        let SeekFrom::Current(by) = to else { return Err(ErrorKind::Unsupported.into()) };
        let mut by = u64::try_from(by).map_err(|_| ErrorKind::Unsupported)?;
        let mut buffer = [0u8; 1 << 15];
        while by > 0 {
            let most = usize::try_from(by).unwrap_or(usize::MAX).min(buffer.len());
            match self.read(&mut buffer[..most]) {
                Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
                Ok(count) => by -= count as u64,
                Err(error) if error.kind() == ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(self.at)
    }
}

/// Goes through all that is in an archive, in its order. `each` gets the number, what is known of it (nothing if it is
/// neither a file, a folder nor a link), and its content, and says whether to go on.
fn go_through(
    source: Source<'_>,
    kind: Kind,
    left: u64,
    each: &mut dyn FnMut(usize, Option<Entry>, &mut dyn Read) -> io::Result<bool>,
) -> io::Result<()> {
    let between = Cell::new(MOST_BETWEEN);
    let stream = if kind == Kind::TarGz { Stream::Packed(Box::new(MultiGzDecoder::new(source))) } else { Stream::Plain(source) };
    let mut archive = tar::Archive::new(Tape { stream, at: 0, left, between: &between });
    for (index, entry) in archive.entries_with_seek()?.enumerate() {
        let mut entry = entry?;
        // Its content, and what comes before the next one.
        let stored = if entry.header().entry_type().is_gnu_sparse() { entry.header().entry_size()? } else { entry.size() };
        between.set(stored.saturating_add(MOST_BETWEEN));
        let about = described(index, &mut entry);
        if !each(index, about, &mut entry)? {
            break;
        }
    }
    Ok(())
}

/// Newer archives have exact times beside those in seconds.
fn exact_time<R: Read>(entry: &mut tar::Entry<'_, R>) -> Option<u64> {
    let time = entry.pax_extensions().ok()??.flatten().find(|one| one.key_bytes() == b"mtime")?;
    let seconds: f64 = time.value().ok()?.parse().ok()?;
    (seconds > 0.0).then_some((seconds * 1000.0) as u64)
}

fn described<R: Read>(index: usize, entry: &mut tar::Entry<'_, R>) -> Option<Entry> {
    let exact = exact_time(entry);
    let header = entry.header();
    let kind = header.entry_type();
    let is_link = kind.is_symlink() || kind.is_hard_link();
    let is_file = kind.is_file() || kind.is_contiguous() || kind.is_gnu_sparse();
    let name = entry.path_bytes();
    // Old archives tell a folder only by its name.
    let is_folder = kind.is_dir() || (is_file && name.ends_with(b"/"));
    if !is_link && !is_file && !is_folder {
        return None;
    }
    let mut path = clean(&String::from_utf8_lossy(&name))?;
    if is_folder {
        path.push('/');
    }
    let in_seconds = || header.mtime().ok()?.checked_mul(1000);
    Some(Entry {
        path,
        index,
        start: if kind.is_gnu_sparse() { 0 } else { entry.raw_file_position() },
        size: if is_file && !is_folder { entry.size() } else { 0 },
        modified: exact.or_else(in_seconds).unwrap_or(0),
        is_locked: false,
        is_link,
        is_program: is_file && header.mode().is_ok_and(|mode| mode & 0o111 != 0),
    })
}

pub fn read(key: Key, kind: Kind) -> Result<Directory, String> {
    let source = Source::open(&key.path, &QUIET).map_err(|error| in_words(&error, &key.path, "read"))?;
    let (source, left) = if kind == Kind::TarGz { (source, MOST_UNPACKED) } else { (source.in_steps_of(SMALL_STEP), u64::MAX) };
    let mut entries = Vec::new();
    let done = go_through(source, kind, left, &mut |index, about, _| {
        if index >= MOST_FILES {
            return Err(io::Error::other(TooLarge));
        }
        entries.extend(about);
        Ok(true)
    });
    done.map_err(|error| archive_in_words(&error, &key.path, kind))?;
    // A file that was put into the archive again stands at its end, and that one counts.
    entries.reverse();
    Ok(Directory::new(key, kind, entries))
}

pub fn take_out(directory: &Directory, files: &[Out<'_>], progress: &dyn Progress, place: &Place<'_>) -> Result<(), String> {
    let source = directory.source(progress)?;
    if directory.kind == Kind::Tar && files.iter().all(|(entry, _)| entry.start > 0) {
        return in_threads(files.len(), TOGETHER, threads_for(files.len()), || {
            let mut source = source.clone();
            let mut buffer = vec![0u8; STEP];
            move |at: usize| {
                let entry = files[at].0;
                if let Err(error) = source.seek(SeekFrom::Start(entry.start)) {
                    return place(at, Err(read_in_words(&error, &entry.path)), &mut buffer);
                }
                let mut content = source.by_ref().take(entry.size);
                place(at, Ok(&mut content), &mut buffer)
            }
        });
    }
    // All of them in one pass.
    let numbers: HashMap<usize, usize> = files.iter().enumerate().map(|(at, (entry, _))| (entry.index, at)).collect();
    let mut left = numbers.len();
    let mut buffer = vec![0u8; STEP];
    let mut problem = None;
    let done = go_through(source, directory.kind, u64::MAX, &mut |index, _, content| {
        let Some(at) = numbers.get(&index) else { return Ok(true) };
        left -= 1;
        match place(*at, Ok(content), &mut buffer) {
            Ok(goes_on) => Ok(goes_on && left > 0),
            Err(error) => {
                problem = Some(error);
                Ok(false)
            }
        }
    });
    match problem {
        Some(problem) => Err(problem),
        None => done.map_err(|error| archive_in_words(&error, &directory.key.path, directory.kind)),
    }
}

// ── Packing ────────────────────────────────────────────────────────────────

/// What has to be written at the end of a file.
pub trait End: Write {
    fn end(self) -> io::Result<()>;
}

impl<W: Write> End for BufWriter<W> {
    fn end(mut self) -> io::Result<()> {
        self.flush()
    }
}

impl<W: End> End for GzEncoder<W> {
    fn end(self) -> io::Result<()> {
        self.finish()?.end()
    }
}

pub struct TarPacker<W: End> {
    builder: Builder<W>,
    /// Of the file that is written.
    size: u64,
}

impl<W: End> TarPacker<W> {
    pub fn plain(file: W) -> Self {
        Self { builder: Builder::new(file), size: 0 }
    }

    fn begin(&mut self, item: &Packed, kind: EntryType, size: u64) -> io::Result<()> {
        let mut header = Header::new_gnu();
        header.set_entry_type(kind);
        header.set_size(size);
        header.set_mode(mode_of(item));
        header.set_uid(0);
        header.set_gid(0);
        let changed = item.about.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok());
        header.set_mtime(changed.map_or(0, |time| time.as_secs()));
        if !item.name.is_ascii() {
            // Other programs read a name that is only in the header in the letters of their own system.
            self.builder.append_pax_extensions([("path", item.name.as_bytes())])?;
        }
        // The content follows, piece by piece.
        self.builder.append_data(&mut header, &item.name, io::empty())?;
        self.size = size;
        Ok(())
    }
}

impl<W: End> TarPacker<GzEncoder<W>> {
    /// Quick rather than small.
    pub fn packed(file: W) -> Self {
        Self::plain(GzEncoder::new(file, Compression::fast()))
    }
}

#[cfg(unix)]
fn mode_of(item: &Packed) -> u32 {
    use std::os::unix::fs::PermissionsExt;
    item.about.permissions().mode() & 0o777
}

#[cfg(not(unix))]
fn mode_of(item: &Packed) -> u32 {
    if item.about.is_dir() {
        0o755
    } else {
        0o644
    }
}

impl<W: End> Packer for TarPacker<W> {
    fn folder(&mut self, item: &Packed) -> io::Result<()> {
        self.begin(item, EntryType::Directory, 0)
    }

    fn file(&mut self, item: &Packed, size: u64) -> io::Result<()> {
        self.begin(item, EntryType::Regular, size)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.builder.get_mut().write_all(bytes)
    }

    fn end_file(&mut self, missing: u64) -> io::Result<()> {
        /// Each file fills whole blocks.
        const BLOCK: u64 = 512;
        // The size stands before the content, and cannot be changed any more.
        if missing > 0 {
            return Err(io::Error::other("a file became shorter while it was packed. Try again"));
        }
        let rest = self.size.next_multiple_of(BLOCK) - self.size;
        self.builder.get_mut().write_all(&[0; BLOCK as usize][..rest as usize])
    }

    fn finish(self: Box<Self>) -> io::Result<()> {
        self.builder.into_inner()?.end()
    }
}
