//! ZIP files. The list of what is in them stands at their end, and each file in them is packed by itself.

use std::cell::Cell;
use std::io::{self, ErrorKind, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::UNIX_EPOCH;

use zip::read::ZipFile;
use zip::result::{ZipError, ZipResult};
use zip::write::FullFileOptions;
use zip::{CompressionMethod, DateTime, ExtraField, ZipArchive, ZipWriter};

use super::paths::{clean, Kind};
use super::source::Source;
use super::{
    damaged, in_threads, in_words, last_piece, locked, read_in_words, threads_for, Directory, Entry, Key, Out, Packed, Packer, Place, QUIET, STEP,
    TOGETHER,
};
use crate::item::Progress;

/// These are packed already: packing them again takes time and saves nothing.
const PACKED: &[&str] = &[
    "jpg", "jpeg", "jfif", "png", "gif", "webp", "heic", "avif", "zip", "7z", "rar", "gz", "tgz", "bz2", "xz", "zst", "cab", "docx", "docm", "dotx",
    "xlsx", "xlsm", "xltx", "pptx", "pptm", "potx", "odt", "ods", "odp", "epub", "jar", "apk", "msix", "3mf", "f3d", "usdz", "pdf", "mp3", "m4a",
    "aac", "ogg", "opus", "flac", "mp4", "m4v", "mov", "mkv", "avi", "webm", "wmv",
];

// ── Words for the user ─────────────────────────────────────────────────────

/// The archive as a whole cannot be read.
fn archive_in_words(error: ZipError, archive: &Path) -> String {
    match error {
        ZipError::Io(error) if error.kind() != ErrorKind::UnexpectedEof => in_words(&error, archive, "read"),
        ZipError::UnsupportedArchive(_) => format!("“{}” is a kind of ZIP file that UniView cannot open.", last_piece(archive)),
        _ => format!("“{}” is damaged, or not a ZIP file.", last_piece(archive)),
    }
}

/// One file in it cannot be read.
fn entry_in_words(error: ZipError, inside: &str) -> String {
    match error {
        ZipError::UnsupportedArchive(ZipError::PASSWORD_REQUIRED) | ZipError::InvalidPassword => locked(inside),
        ZipError::UnsupportedArchive(_) => format!("“{inside}” is packed in a way that UniView does not know."),
        ZipError::Io(error) => read_in_words(&error, inside),
        _ => damaged(inside),
    }
}

// ── Times ──────────────────────────────────────────────────────────────────

/// Year, month, day, hour, minute and second as a clock on the wall shows them: so ZIP files have them.
type Wall = [u16; 6];

/// Seconds since 1970 of a day and time in UTC.
#[cfg(not(target_os = "macos"))]
fn seconds_in_utc([year, month, day, hour, minute, second]: Wall) -> i64 {
    let [year, month, day, hour, minute, second] = [year, month, day, hour, minute, second].map(i64::from);
    // Years start in March here, so that the day that some have comes last.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 - 719_468;
    ((days * 24 + hour) * 60 + minute) * 60 + second
}

/// The other way round.
#[cfg(not(target_os = "macos"))]
fn wall_in_utc(seconds: i64) -> Option<Wall> {
    let (days, rest) = (seconds.div_euclid(86_400) + 719_468, seconds.rem_euclid(86_400));
    // The days of 400 years are always as many.
    let (era, day) = (days.div_euclid(146_097), days.rem_euclid(146_097));
    let year = (day - day / 1_460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let day = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    let year = u16::try_from(year).ok()?;
    Some([year, month as u16, day as u16, (rest / 3_600) as u16, (rest / 60 % 60) as u16, (rest % 60) as u16])
}

#[cfg(windows)]
mod clock {
    use windows_sys::Win32::Foundation::SYSTEMTIME;
    use windows_sys::Win32::System::Time::{SystemTimeToTzSpecificLocalTime, TzSpecificLocalTimeToSystemTime};

    use super::{seconds_in_utc, wall_in_utc, Wall};

    fn from([year, month, day, hour, minute, second]: Wall) -> SYSTEMTIME {
        SYSTEMTIME { wYear: year, wMonth: month, wDayOfWeek: 0, wDay: day, wHour: hour, wMinute: minute, wSecond: second, wMilliseconds: 0 }
    }

    fn to(time: &SYSTEMTIME) -> Wall {
        [time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute, time.wSecond]
    }

    /// Seconds since 1970. Knows whether it was summer time on that day.
    pub fn seconds_of(wall: Wall) -> Option<i64> {
        let local = from(wall);
        let mut utc = from([0; 6]);
        let is_done = unsafe { TzSpecificLocalTimeToSystemTime(std::ptr::null(), &local, &mut utc) } != 0;
        is_done.then(|| seconds_in_utc(to(&utc)))
    }

    pub fn wall_of(seconds: i64) -> Option<Wall> {
        let utc = from(wall_in_utc(seconds)?);
        let mut local = from([0; 6]);
        let is_done = unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) } != 0;
        is_done.then(|| to(&local))
    }
}

#[cfg(target_os = "macos")]
mod clock {
    use super::Wall;

    /// Seconds since 1970. Knows whether it was summer time on that day.
    pub fn seconds_of([year, month, day, hour, minute, second]: Wall) -> Option<i64> {
        let mut time: libc::tm = unsafe { std::mem::zeroed() };
        time.tm_year = i32::from(year) - 1900;
        time.tm_mon = i32::from(month) - 1;
        time.tm_mday = i32::from(day);
        time.tm_hour = i32::from(hour);
        time.tm_min = i32::from(minute);
        time.tm_sec = i32::from(second);
        time.tm_isdst = -1;
        let seconds = unsafe { libc::mktime(&mut time) };
        (seconds != -1).then_some(seconds)
    }

    pub fn wall_of(seconds: i64) -> Option<Wall> {
        let mut time: libc::tm = unsafe { std::mem::zeroed() };
        if unsafe { libc::localtime_r(&seconds, &mut time) }.is_null() {
            return None;
        }
        let year = u16::try_from(time.tm_year + 1900).ok()?;
        Some([year, time.tm_mon as u16 + 1, time.tm_mday as u16, time.tm_hour as u16, time.tm_min as u16, time.tm_sec as u16])
    }
}

/// Elsewhere the app is only built to be tested.
#[cfg(not(any(windows, target_os = "macos")))]
mod clock {
    use super::Wall;

    pub fn wall_of(seconds: i64) -> Option<Wall> {
        super::wall_in_utc(seconds)
    }

    pub fn seconds_of(wall: Wall) -> Option<i64> {
        Some(super::seconds_in_utc(wall))
    }
}

/// When a file was changed, in milliseconds since 1970, or 0. Many archives have the exact time beside the one of the wall clock.
fn modified_of<R: Read>(entry: &ZipFile<'_, R>) -> u64 {
    /// From 1601, where Windows begins to count, to 1970.
    const TO_1970: u64 = 11_644_473_600_000;
    let exact = entry.extra_data_fields().find_map(|field| match field {
        ExtraField::ExtendedTimestamp(times) => times.mod_time().map(|seconds| u64::from(seconds) * 1000),
        ExtraField::Ntfs(times) => (times.mtime() / 10_000).checked_sub(TO_1970),
    });
    let from_wall = || {
        let time = entry.last_modified()?;
        // The first day there is stands for no time.
        if (time.year(), time.month(), time.day()) == (1980, 1, 1) {
            return None;
        }
        let [month, day, hour, minute, second] = [time.month(), time.day(), time.hour(), time.minute(), time.second()].map(u16::from);
        u64::try_from(clock::seconds_of([time.year(), month, day, hour, minute, second])?).ok().map(|seconds| seconds * 1000)
    };
    exact.filter(|time| *time > 0).or_else(from_wall).unwrap_or(0)
}

// ── Reading ────────────────────────────────────────────────────────────────

/// To tell of a file, the library also reads what stands before it in the archive, and that is slow for a hundred
/// thousand of them on a network drive. The list at the end of the archive has all of it, so once that is read
/// each file seems to have an empty head.
struct ListOnly<'a> {
    source: Source<'a>,
    is_read: &'a Cell<bool>,
    at: usize,
}

static EMPTY_HEAD: [u8; 30] = {
    let mut head = [0; 30];
    head[0] = b'P';
    head[1] = b'K';
    head[2] = 3;
    head[3] = 4;
    head
};

impl Read for ListOnly<'_> {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if !self.is_read.get() {
            return self.source.read(out);
        }
        let rest = &EMPTY_HEAD[self.at.min(EMPTY_HEAD.len())..];
        let count = out.len().min(rest.len());
        out[..count].copy_from_slice(&rest[..count]);
        self.at += count;
        Ok(count)
    }
}

impl Seek for ListOnly<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        if !self.is_read.get() {
            return self.source.seek(to);
        }
        self.at = 0;
        Ok(0)
    }
}

pub fn read(key: Key) -> Result<Directory, String> {
    let is_read = Cell::new(false);
    let source = Source::open(&key.path, &QUIET).map_err(|error| in_words(&error, &key.path, "read"))?;
    let mut archive = ZipArchive::new(ListOnly { source, is_read: &is_read, at: 0 }).map_err(|error| archive_in_words(error, &key.path))?;
    is_read.set(true);
    let mut entries = Vec::with_capacity(archive.len());
    for index in 0..archive.len() {
        let Ok(entry) = archive.by_index_raw(index) else { continue };
        let Some(mut path) = clean(entry.name()) else { continue };
        let is_folder = entry.is_dir();
        if is_folder {
            path.push('/');
        }
        entries.push(Entry {
            path,
            index,
            start: entry.header_start(),
            size: if is_folder { 0 } else { entry.size() },
            modified: modified_of(&entry),
            is_locked: entry.encrypted(),
            is_link: entry.is_symlink(),
            is_program: entry.unix_mode().is_some_and(|mode| mode & 0o111 != 0),
        });
    }
    Ok(Directory::new(key, Kind::Zip, entries))
}

pub fn take_out(directory: &Directory, files: &[Out<'_>], progress: &dyn Progress, place: &Place<'_>) -> Result<(), String> {
    let source = directory.source(progress)?;
    let archive = ZipArchive::new(source).map_err(|error| archive_in_words(error, &directory.key.path))?;
    in_threads(files.len(), TOGETHER, threads_for(files.len()), || {
        let mut archive = archive.clone();
        let mut buffer = vec![0u8; STEP];
        move |at: usize| {
            let entry = files[at].0;
            match archive.by_index(entry.index) {
                Ok(mut packed) => place(at, Ok(&mut packed), &mut buffer),
                Err(error) => place(at, Err(entry_in_words(error, &entry.path)), &mut buffer),
            }
        }
    })
}

// ── Packing ────────────────────────────────────────────────────────────────

pub struct ZipPacker<W: Write + Seek>(ZipWriter<W>);

impl<W: Write + Seek> ZipPacker<W> {
    pub fn new(file: W) -> Self {
        Self(ZipWriter::new(file))
    }
}

impl<W: Write + Seek> Packer for ZipPacker<W> {
    fn folder(&mut self, item: &Packed) -> io::Result<()> {
        Ok(self.0.add_directory(item.name.as_str(), options_for(item, 0)?)?)
    }

    fn file(&mut self, item: &Packed, size: u64) -> io::Result<()> {
        Ok(self.0.start_file(item.name.as_str(), options_for(item, size)?)?)
    }

    fn write(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.write_all(bytes)
    }

    /// The length is only written now.
    fn end_file(&mut self, _: u64) -> io::Result<()> {
        Ok(())
    }

    fn finish(self: Box<Self>) -> io::Result<()> {
        self.0.finish()?.flush()
    }
}

fn options_for(item: &Packed, size: u64) -> ZipResult<FullFileOptions<'static>> {
    /// The library wants to know before whether a file, packed, can need more than 4 GB. One that cannot be made smaller grows a bit.
    const LARGE: u64 = 4_000_000_000;
    let is_packed = item.path.extension().is_some_and(|extension| PACKED.iter().any(|known| extension.eq_ignore_ascii_case(known)));
    // Quick rather than small: STEP files still become a fifth of their size.
    let (method, level) = if is_packed || item.about.is_dir() { (CompressionMethod::Stored, None) } else { (CompressionMethod::Deflated, Some(1)) };
    let mut options = FullFileOptions::default().compression_method(method).compression_level(level).large_file(size >= LARGE);
    let changed = item.about.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_secs());
    if let Some([year, month, day, hour, minute, second]) = i64::try_from(changed).ok().and_then(clock::wall_of) {
        // Files from before 1980 have no time in a ZIP file.
        if let Ok(time) = DateTime::from_date_and_time(year, month as u8, day as u8, hour as u8, minute as u8, second as u8) {
            options = options.last_modified_time(time);
        }
    }
    // The time of the wall clock is another one elsewhere, and only exact to two seconds.
    if let Some(seconds) = i32::try_from(changed).ok().filter(|seconds| *seconds > 0) {
        const EXACT_TIME: u16 = 0x5455;
        const HAS_MODIFIED: u8 = 1;
        let mut data = vec![HAS_MODIFIED];
        data.extend_from_slice(&seconds.to_le_bytes());
        options.add_extra_data(EXACT_TIME, data.into_boxed_slice(), false)?;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        options = options.unix_permissions(item.about.permissions().mode());
    }
    Ok(options)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_the_clock_on_the_wall() {
        // In winter and in summer.
        for seconds in [1_705_320_000, 1_720_000_000] {
            assert_eq!(clock::wall_of(seconds).and_then(clock::seconds_of), Some(seconds));
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn counts_days() {
        for (seconds, wall) in [
            (0, [1970, 1, 1, 0, 0, 0]),
            (1_705_878_686, [2024, 1, 21, 23, 11, 26]),
            (951_782_400, [2000, 2, 29, 0, 0, 0]),
            (1_735_689_599, [2024, 12, 31, 23, 59, 59]),
        ] {
            assert_eq!(wall_in_utc(seconds), Some(wall));
            assert_eq!(seconds_in_utc(wall), seconds);
        }
    }
}
