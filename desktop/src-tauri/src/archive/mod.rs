//! Archives as folders: what is in them, taking files out, and packing new ones.
//! Each kind has a file of its own here. They only tell what there is and hand out contents: which names are good, how
//! much may be written and where, is decided here for all of them.

pub mod paths;
mod sevenz;
mod source;
mod tar;
#[cfg(test)]
mod tests;
mod zip;

use std::collections::hash_map::DefaultHasher;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs::{self, File, Metadata};
use std::hash::{Hash, Hasher};
use std::io::{self, BufWriter, ErrorKind, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use crate::item::{self, Item, Progress};
use paths::{clean, file_name, is_hidden, new_file, numbered, Kind};
use source::Source;

/// Bytes that are read from an archive at a time.
const STEP: usize = 1 << 18;
/// The lists of so many archives are kept, and of so many names in all.
const MOST_KEPT: usize = 8;
const MOST_NAMES: usize = 1_000_000;
/// With more files than these, several threads take them out.
const MANY: usize = 32;
const MOST_THREADS: usize = 8;
/// Files that a thread takes at a time. They lie side by side in the archive, so that it is read in one go.
const TOGETHER: usize = 16;
/// An assembly is unpacked with the files beside it, up to so many bytes.
const MOST_BESIDE: u64 = 2 << 30;
const ASSEMBLIES: [&str; 4] = ["sldasm", "asm", "iam", "catproduct"];
/// What was unpacked to be looked at is removed after this time.
const LONGEST_KEPT: Duration = Duration::from_secs(24 * 60 * 60);

// ── Words for the user ─────────────────────────────────────────────────────

fn last_piece(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// `what` is what could not be done with it, such as `read`.
fn in_words(error: &io::Error, path: &Path, what: &str) -> String {
    /// Another program has it open and lets nobody else in.
    const IN_USE: i32 = 32;
    let name = last_piece(path);
    match error.kind() {
        _ if cfg!(windows) && error.raw_os_error() == Some(IN_USE) => {
            format!("“{name}” is in use by another program. Close it there and try again.")
        }
        ErrorKind::NotFound => format!("“{name}” is not there any more, or its drive is not connected."),
        ErrorKind::PermissionDenied => format!("“{name}” could not be {what}: you have no access to it."),
        ErrorKind::StorageFull => "The drive is full. Make some room and try again.".into(),
        _ => format!("“{name}” could not be {what}: {error}"),
    }
}

/// The content of a file in an archive could not be read to its end.
fn read_in_words(error: &io::Error, inside: &str) -> String {
    let is_broken = error.kind() == ErrorKind::UnexpectedEof || error.get_ref().is_some_and(|cause| cause.is::<sevenz_rust2::Error>());
    if is_broken {
        damaged(inside)
    } else {
        format!("“{inside}” could not be read from the archive: {error}")
    }
}

fn locked(inside: &str) -> String {
    format!("“{inside}” is protected with a password. UniView cannot unpack such files.")
}

fn damaged(inside: &str) -> String {
    format!("“{inside}” is damaged in the archive.")
}

fn gone(inside: &str) -> String {
    format!("“{inside}” is not in the archive.")
}

// ── Paths that lead into an archive ────────────────────────────────────────

/// Whether a file with this name opens like a folder.
pub fn is_archive_name(name: &str) -> bool {
    paths::kind_of(name).is_some()
}

fn is_archive_piece(piece: Component) -> bool {
    matches!(piece, Component::Normal(name) if is_archive_name(&name.to_string_lossy()))
}

/// Whether a path could lead into an archive. Does not look at the disk.
pub fn may_be_inside(path: &Path) -> bool {
    if crate::remote::is_remote(path) {
        return false;
    }
    path.parent().is_some_and(|folder| folder.components().any(is_archive_piece))
}

/// The archive that a path leads to or into, and the path inside of it, with `/`. `None` if there is no archive on the way.
pub fn split(path: &Path) -> Option<(PathBuf, String)> {
    if crate::remote::is_remote(path) {
        return None;
    }
    let mut archive = PathBuf::new();
    let mut pieces = path.components();
    while let Some(piece) = pieces.next() {
        archive.push(piece);
        // A folder can have such a name too.
        if is_archive_piece(piece) && archive.is_file() {
            let inside: Vec<String> = pieces.by_ref().map(|piece| piece.as_os_str().to_string_lossy().into_owned()).collect();
            return Some((archive, inside.join("/")));
        }
    }
    None
}

// ── Reading an archive ─────────────────────────────────────────────────────

/// Tells one version of an archive from another.
#[derive(Debug, Clone, PartialEq, Hash)]
struct Key {
    path: PathBuf,
    size: u64,
    changed: Option<SystemTime>,
}

impl Key {
    fn of(path: &Path) -> Result<Self, String> {
        let about = fs::metadata(path).map_err(|error| in_words(&error, path, "read"))?;
        Ok(Self { path: path.to_path_buf(), size: about.len(), changed: about.modified().ok() })
    }
}

struct Entry {
    /// With `/` between its pieces. That of a folder also ends with it.
    path: String,
    /// Its place in the list of the archive.
    index: usize,
    /// Where it begins in the archive, or 0 if the kind of archive does not tell, or it is not in one piece there.
    start: u64,
    size: u64,
    modified: u64,
    is_locked: bool,
    is_link: bool,
    /// Unix has to know that it may be run.
    is_program: bool,
}

impl Entry {
    fn is_folder(&self) -> bool {
        self.path.ends_with('/')
    }

    /// Without the folders that it is in.
    fn name(&self) -> &str {
        self.path.rsplit_once('/').map_or(self.path.as_str(), |(_, name)| name)
    }
}

/// What is in an archive, in the order of the paths: what is below a folder stands together.
struct Directory {
    key: Key,
    kind: Kind,
    entries: Vec<Entry>,
    /// What only 7z needs to take files out.
    blocks: Option<sevenz_rust2::Archive>,
}

impl Directory {
    fn read(key: Key) -> Result<Self, String> {
        match paths::kind_of(&last_piece(&key.path)) {
            Some(Kind::SevenZ) => sevenz::read(key),
            Some(kind @ (Kind::Tar | Kind::TarGz)) => tar::read(key, kind),
            _ => zip::read(key),
        }
    }

    /// Of several entries with one path the first is taken.
    fn new(key: Key, kind: Kind, mut entries: Vec<Entry>) -> Self {
        entries.sort_by(|a, b| a.path.cmp(&b.path));
        entries.dedup_by(|a, b| a.path == b.path);
        let mut directory = Self { key, kind, entries, blocks: None };
        // A file cannot have the name of a folder beside it.
        let is_good = |entry: &Entry| entry.is_folder() || directory.below(&entry.path).is_empty();
        let good: Vec<bool> = directory.entries.iter().map(is_good).collect();
        let mut good = good.into_iter();
        directory.entries.retain(|_| good.next().unwrap_or(true));
        directory
    }

    /// Opens the archive again, if it is still the one whose list was read.
    fn source<'a>(&self, progress: &'a dyn Progress) -> Result<Source<'a>, String> {
        let path = &self.key.path;
        let source = Source::open(path, progress).map_err(|error| in_words(&error, path, "read"))?;
        if Key::of(path)? != self.key {
            return Err(format!("“{}” was changed just now. Try again.", last_piece(path)));
        }
        Ok(source)
    }

    /// What is in a folder and in those below it, with the folder itself if the archive names it.
    fn below(&self, folder: &str) -> &[Entry] {
        if folder.is_empty() {
            return &self.entries;
        }
        let start = format!("{folder}/");
        let first = self.entries.partition_point(|entry| entry.path < start);
        let rest = &self.entries[first..];
        &rest[..rest.partition_point(|entry| entry.path.starts_with(&start))]
    }

    fn file(&self, path: &str) -> Option<&Entry> {
        let at = self.entries.binary_search_by(|entry| entry.path.as_str().cmp(path)).ok()?;
        self.entries.get(at).filter(|entry| !entry.is_folder())
    }

    /// A path inside as the archive writes it: who types it need not know its large and small letters.
    fn named(&self, inside: &str) -> Option<String> {
        let inside = clean(inside)?;
        if self.file(&inside).is_some() || !self.below(&inside).is_empty() {
            return Some(inside);
        }
        self.entries.iter().find_map(|entry| {
            let start = entry.path.get(..inside.len())?;
            let is_whole = matches!(entry.path.as_bytes().get(inside.len()), None | Some(b'/'));
            (is_whole && start.eq_ignore_ascii_case(&inside)).then(|| start.to_owned())
        })
    }

    /// The wanted files and folders with all that is in them, and where each goes, seen from the folder they are unpacked to.
    fn chosen(&self, wanted: &[String]) -> Result<Vec<(&Entry, String)>, String> {
        let mut chosen = Vec::new();
        if wanted.is_empty() || wanted.iter().any(|path| is_top(path)) {
            chosen.extend(self.entries.iter().map(|entry| (entry, entry.path.clone())));
        } else {
            let mut names = BTreeSet::new();
            for path in wanted {
                names.insert(self.named(path).ok_or_else(|| gone(path))?);
            }
            // What is in a wanted folder comes along with it. No file is taken out twice: some archives are only read once.
            let comes_along = |path: &str| path.match_indices('/').any(|(at, _)| names.contains(&path[..at]));
            for path in names.iter().filter(|path| !comes_along(path)) {
                let name = path.rsplit_once('/').map_or(path.as_str(), |(_, name)| name);
                match self.file(path) {
                    Some(entry) => chosen.push((entry, name.to_owned())),
                    None => chosen.extend(self.below(path).iter().map(|entry| (entry, format!("{name}{}", &entry.path[path.len()..])))),
                }
            }
        }
        // A link could lead anywhere.
        chosen.retain(|(entry, _)| !entry.is_link);
        Ok(chosen)
    }
}

/// The path inside means the archive itself.
fn is_top(inside: &str) -> bool {
    inside.trim_matches(['/', '\\']).is_empty()
}

/// Reads the list of an archive. Those of the last ones are kept, so that going through their folders takes no time.
fn directory(archive: &Path) -> Result<Arc<Directory>, String> {
    static KEPT: Mutex<Vec<Arc<Directory>>> = Mutex::new(Vec::new());
    let key = Key::of(archive)?;
    let known = |kept: &mut Vec<Arc<Directory>>| {
        let at = kept.iter().position(|directory| directory.key == key)?;
        // The one that was used last stands last.
        let found = kept.remove(at);
        kept.push(found.clone());
        Some(found)
    };
    if let Some(found) = known(&mut KEPT.lock().unwrap()) {
        return Ok(found);
    }
    // The list of a large TAR.GZ takes a while, and the page asks for several things at once.
    let _turn = Turn::wait(archive);
    if let Some(found) = known(&mut KEPT.lock().unwrap()) {
        return Ok(found);
    }
    let found = Arc::new(Directory::read(key.clone())?);
    let mut kept = KEPT.lock().unwrap();
    kept.retain(|directory| directory.key.path != found.key.path);
    kept.push(found.clone());
    while kept.len() > MOST_KEPT || (kept.len() > 1 && kept.iter().map(|directory| directory.entries.len()).sum::<usize>() > MOST_NAMES) {
        kept.remove(0);
    }
    Ok(found)
}

/// What is in one folder of an archive, in no order. Folders that only show in the paths of files are there too.
pub fn list(archive: &Path, inside: &str) -> Result<Vec<Item>, String> {
    let directory = directory(archive)?;
    let folder = if is_top(inside) { String::new() } else { directory.named(inside).ok_or_else(|| gone(inside))? };
    if directory.file(&folder).is_some() {
        return Err(format!("“{inside}” is not a folder. Extract it to open it."));
    }
    let skip = if folder.is_empty() { 0 } else { folder.len() + 1 };
    let mut items: Vec<Item> = Vec::new();
    // The archive does not name the last folder, so it is as new as the newest file in it.
    let mut is_implied = false;
    for entry in directory.below(&folder) {
        let path = &entry.path[skip..];
        let hidden = |name: &str| if is_hidden(name) { item::HIDDEN } else { 0 };
        match path.split_once('/') {
            None if path.is_empty() => {}
            None => {
                let flags = hidden(path) | if entry.is_link { item::LINK } else { 0 };
                items.push(Item { name: path.to_owned(), size: entry.size, modified: entry.modified, created: 0, flags });
            }
            Some((name, rest)) => match items.last_mut().filter(|last| last.is_folder() && last.name == name) {
                Some(last) if is_implied => last.modified = last.modified.max(entry.modified),
                Some(_) => {}
                None => {
                    is_implied = !rest.is_empty();
                    items.push(Item { name: name.to_owned(), size: 0, modified: entry.modified, created: 0, flags: item::FOLDER | hidden(name) });
                }
            },
        }
    }
    Ok(items)
}

/// How many files and bytes `extract` takes out.
pub fn count(archive: &Path, wanted: &[String]) -> Result<(u64, u64), String> {
    let directory = directory(archive)?;
    let chosen = directory.chosen(wanted)?;
    let sizes = chosen.iter().filter(|(entry, _)| !entry.is_folder()).map(|(entry, _)| entry.size);
    Ok(sizes.fold((0u64, 0u64), |(files, bytes), size| (files + 1, bytes.saturating_add(size))))
}

// ── Taking files out ───────────────────────────────────────────────────────

/// A file in the archive, and the path it goes to.
type Out<'a> = (&'a Entry, PathBuf);

/// What is done with the content of a file, or with the reason why there is none: the number of the file, its content, and
/// room to work in. Tells whether to go on with the others.
type Place<'a> = dyn Fn(usize, Result<&mut dyn Read, String>, &mut [u8]) -> Result<bool, String> + Sync + 'a;

/// Gives the content of each file to `place`, in the order that is the quickest for the kind of archive.
fn take_out(directory: &Directory, files: &[Out<'_>], progress: &dyn Progress, place: &Place<'_>) -> Result<(), String> {
    match directory.kind {
        _ if files.is_empty() => Ok(()),
        Kind::Zip => zip::take_out(directory, files, progress, place),
        Kind::SevenZ => sevenz::take_out(directory, files, progress, place),
        Kind::Tar | Kind::TarGz => tar::take_out(directory, files, progress, place),
    }
}

fn most_threads() -> usize {
    std::thread::available_parallelism().map_or(1, |threads| threads.get()).min(MOST_THREADS)
}

fn threads_for(files: usize) -> usize {
    if files > MANY {
        most_threads()
    } else {
        1
    }
}

/// Does the work for the numbers from 0 to `count`, by several threads that each take some of them at a time. `start` gives
/// each thread what does one of them, which says whether to go on. The first problem ends all.
fn in_threads<Work>(count: usize, together: usize, threads: usize, start: impl Fn() -> Work + Sync) -> Result<(), String>
where
    Work: FnMut(usize) -> Result<bool, String>,
{
    let next = AtomicUsize::new(0);
    let is_over = AtomicBool::new(false);
    let problem: Mutex<Option<String>> = Mutex::new(None);
    let run = || {
        let mut work = start();
        loop {
            let first = next.fetch_add(together, Ordering::Relaxed);
            if first >= count {
                return;
            }
            for at in first..count.min(first + together) {
                if is_over.load(Ordering::Relaxed) {
                    return;
                }
                let done = work(at);
                if let Ok(true) = done {
                    continue;
                }
                is_over.store(true, Ordering::Relaxed);
                if let Err(error) = done {
                    *problem.lock().unwrap() = Some(error);
                }
                return;
            }
        }
    };
    if threads > 1 {
        // Threads of their own: they wait while the work is paused, and would hold up others in a shared pool.
        std::thread::scope(|scope| (0..threads).for_each(|_| drop(scope.spawn(&run))));
    } else {
        run();
    }
    let problem = problem.lock().unwrap().take();
    problem.map_or(Ok(()), Err)
}

/// A file that is being written. It is removed if that ends early.
struct Unfinished {
    path: PathBuf,
    is_done: bool,
}

impl Unfinished {
    fn new(path: PathBuf) -> Self {
        Self { path, is_done: false }
    }
}

impl Drop for Unfinished {
    fn drop(&mut self) {
        if !self.is_done {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Reads until the buffer is full or nothing is left.
fn fill(source: &mut dyn Read, buffer: &mut [u8]) -> io::Result<usize> {
    let mut filled = 0;
    while filled < buffer.len() {
        match source.read(&mut buffer[filled..]) {
            Ok(0) => break,
            Ok(count) => filled += count,
            Err(error) if error.kind() == ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
    Ok(filled)
}

#[cfg(unix)]
fn let_run(file: &File) {
    use std::os::unix::fs::PermissionsExt;
    let _ = file.set_permissions(fs::Permissions::from_mode(0o755));
}

/// Windows tells programs by their names.
#[cfg(not(unix))]
fn let_run(_: &File) {}

/// Writes one file to `path`, or to a name beside it if that is taken. Gives the path, or `None` if it was to end.
fn unpack(packed: &mut dyn Read, entry: &Entry, path: &Path, progress: &dyn Progress, buffer: &mut [u8]) -> Result<Option<PathBuf>, String> {
    if !progress.goes_on() {
        return Ok(None);
    }
    progress.starts(path);
    let (path, file) = new_file(path).map_err(|error| in_words(&error, path, "written"))?;
    let mut unfinished = Unfinished::new(path);
    // Closed before an unfinished one is removed.
    let mut file = file;
    let mut left = entry.size;
    loop {
        if !progress.goes_on() {
            return Ok(None);
        }
        let count = fill(packed, buffer).map_err(|error| read_in_words(&error, &entry.path))?;
        if count == 0 {
            break;
        }
        // Some archives are made to fill the drive.
        left = left.checked_sub(count as u64).ok_or_else(|| format!("“{}” is larger than its archive says. It was not unpacked.", entry.path))?;
        file.write_all(&buffer[..count]).map_err(|error| in_words(&error, &unfinished.path, "written"))?;
        progress.bytes(count as u64);
    }
    if left > 0 {
        return Err(damaged(&entry.path));
    }
    if entry.is_program {
        let_run(&file);
    }
    // An archive can have times that no system knows.
    if let Some(modified) = UNIX_EPOCH.checked_add(Duration::from_millis(entry.modified)).filter(|_| entry.modified > 0) {
        let _ = file.set_modified(modified);
    }
    unfinished.is_done = true;
    progress.file_done();
    Ok(Some(unfinished.path.clone()))
}

/// Unpacks files and folders, or all, into the empty folder `target`. When it ends early or with a problem, the
/// files that are whole stay there.
pub fn extract(archive: &Path, wanted: &[String], target: &Path, progress: &dyn Progress) -> Result<(), String> {
    match extract_all(archive, wanted, target, progress) {
        // Reading stopped since it was to end, and that is no problem.
        Err(_) if !progress.goes_on() => Ok(()),
        done => done,
    }
}

fn extract_all(archive: &Path, wanted: &[String], target: &Path, progress: &dyn Progress) -> Result<(), String> {
    let directory = directory(archive)?;
    let chosen = directory.chosen(wanted)?;
    if let Some((entry, _)) = chosen.iter().find(|(entry, _)| entry.is_locked) {
        return Err(locked(&entry.path));
    }
    let mut folders = BTreeSet::new();
    let mut files: Vec<Out> = Vec::new();
    for (entry, path) in chosen {
        // That of a folder has no name after its last `/`.
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path.as_str()));
        let mut place = target.to_path_buf();
        place.extend(folder.split('/').filter(|piece| !piece.is_empty()).map(|piece| file_name(piece, cfg!(windows))));
        if !name.is_empty() {
            files.push((entry, place.join(file_name(name, cfg!(windows)))));
        }
        folders.insert(place);
    }
    for folder in &folders {
        if !progress.goes_on() {
            return Ok(());
        }
        fs::create_dir_all(folder).map_err(|error| in_words(&error, folder, "made"))?;
    }
    files.sort_by_key(|(entry, _)| (entry.start, entry.index));
    let place: &Place<'_> = &|at, packed, buffer| {
        let (entry, path) = &files[at];
        Ok(unpack(packed?, entry, path, progress, buffer)?.is_some())
    };
    take_out(&directory, &files, progress, place)
}

// ── Packing ────────────────────────────────────────────────────────────────

/// A file or folder on its way into an archive.
struct Packed {
    path: PathBuf,
    /// In the archive, with `/`.
    name: String,
    about: Metadata,
}

/// Writes an archive of one kind.
trait Packer {
    fn folder(&mut self, item: &Packed) -> io::Result<()>;
    /// Begins a file of this size. Its content comes by `write`.
    fn file(&mut self, item: &Packed, size: u64) -> io::Result<()>;
    fn write(&mut self, bytes: &[u8]) -> io::Result<()>;
    /// So many bytes of the size did not come, as the file became shorter meanwhile.
    fn end_file(&mut self, missing: u64) -> io::Result<()>;
    fn finish(self: Box<Self>) -> io::Result<()>;
}

/// All that is in the sources. `None` if it was to end.
fn gather(sources: &[PathBuf], target: &Path, progress: &dyn Progress) -> Result<Option<Vec<Packed>>, String> {
    let unreadable = |path: &Path| {
        let path = path.to_path_buf();
        move |error: io::Error| in_words(&error, &path, "read")
    };
    let mut names = HashSet::new();
    let mut waiting = Vec::new();
    for path in sources {
        let Some(name) = path.file_name() else { return Err("A whole drive cannot be packed. Choose folders on it.".into()) };
        let name = name.to_string_lossy().replace('\\', "_");
        let mut own = name.clone();
        let mut number = 2;
        // Windows does not tell large letters from small ones.
        while !names.insert(own.to_lowercase()) {
            own = numbered(&name, number);
            number += 1;
        }
        let about = fs::symlink_metadata(path).map_err(unreadable(path))?;
        waiting.push(Packed { path: path.clone(), name: own, about });
    }
    waiting.reverse();
    let mut found = Vec::new();
    while let Some(next) = waiting.pop() {
        if !progress.goes_on() {
            return Ok(None);
        }
        // A link can lead back to a folder above it.
        if next.about.is_symlink() || next.path == target {
            continue;
        }
        if next.about.is_dir() {
            let mut inside = Vec::new();
            for item in fs::read_dir(&next.path).map_err(unreadable(&next.path))? {
                let item = item.map_err(unreadable(&next.path))?;
                let name = format!("{}/{}", next.name, item.file_name().to_string_lossy().replace('\\', "_"));
                let about = item.metadata().map_err(unreadable(&item.path()))?;
                inside.push(Packed { path: item.path(), name, about });
            }
            inside.sort_by(|a, b| b.name.cmp(&a.name));
            waiting.extend(inside);
        } else if !next.about.is_file() {
            continue;
        }
        // The length of a name has two bytes in a ZIP file.
        if next.name.len() >= usize::from(u16::MAX) {
            return Err(format!("“{}” is in too many folders to be packed.", last_piece(&next.path)));
        }
        found.push(next);
    }
    Ok(Some(found))
}

/// Packs files and folders into the new file `target`, as the kind of archive that its name says, or as ZIP.
#[cfg(test)]
pub fn pack(sources: &[PathBuf], target: &Path, progress: &dyn Progress) -> Result<(), String> {
    pack_as(&last_piece(target), sources, target, progress)
}

/// Packs as the kind of archive that `name` says: `target` can have a name that is only for now. Until it is whole it has
/// yet another one; when it ends early nothing is left.
pub fn pack_as(name: &str, sources: &[PathBuf], target: &Path, progress: &dyn Progress) -> Result<(), String> {
    let kind = paths::kind_of(name).unwrap_or(Kind::Zip);
    if kind == Kind::SevenZ {
        return Err("UniView opens 7z files but cannot make them. Choose a name that ends with .zip or .tar.gz.".into());
    }
    // All is gathered before the archive is begun, so that it is not packed into itself.
    let Some(found) = gather(sources, target, progress)? else { return Ok(()) };
    if found.is_empty() {
        return Err("There is nothing to pack. Links are left out of archives.".into());
    }
    let unwritable = |error: io::Error| in_words(&error, target, "written");
    let (path, file) = new_file(&target.with_file_name(format!("{}.part", last_piece(target)))).map_err(unwritable)?;
    // Dropped after the archive below, which closes the file.
    let mut unfinished = Unfinished::new(path);
    let file = BufWriter::with_capacity(1 << 20, file);
    let mut archive: Box<dyn Packer> = match kind {
        Kind::Tar => Box::new(tar::TarPacker::plain(file)),
        Kind::TarGz => Box::new(tar::TarPacker::packed(file)),
        Kind::Zip | Kind::SevenZ => Box::new(zip::ZipPacker::new(file)),
    };
    let mut buffer = vec![0u8; 1 << 20];
    for item in &found {
        if !progress.goes_on() {
            return Ok(());
        }
        if item.about.is_dir() {
            archive.folder(item).map_err(unwritable)?;
            continue;
        }
        progress.starts(&item.path);
        let unreadable = |error: io::Error| in_words(&error, &item.path, "read");
        let source = File::open(&item.path).map_err(unreadable)?;
        let size = source.metadata().map_err(unreadable)?.len();
        archive.file(item, size).map_err(unwritable)?;
        // Not more than it had at first: a log can grow as fast as it is read.
        let mut source = source.take(size);
        loop {
            if !progress.goes_on() {
                return Ok(());
            }
            let count = fill(&mut source, &mut buffer).map_err(unreadable)?;
            if count == 0 {
                break;
            }
            archive.write(&buffer[..count]).map_err(unwritable)?;
            progress.bytes(count as u64);
        }
        archive.end_file(source.limit()).map_err(unwritable)?;
        progress.file_done();
    }
    archive.finish().map_err(unwritable)?;
    if fs::symlink_metadata(target).is_ok() {
        return Err(format!("“{}” is there already. Choose another name.", last_piece(target)));
    }
    fs::rename(&unfinished.path, target).map_err(unwritable)?;
    unfinished.is_done = true;
    Ok(())
}

// ── A file inside as one on the disk ───────────────────────────────────────

/// Where files are that were unpacked to be looked at.
fn place() -> PathBuf {
    std::env::temp_dir().join("uniview-archives")
}

/// Nobody waits for it, and nobody hears of it.
struct Quiet;

static QUIET: Quiet = Quiet;

impl Progress for Quiet {
    fn goes_on(&self) -> bool {
        true
    }
    fn bytes(&self, _: u64) {}
    fn starts(&self, _: &Path) {}
    fn file_done(&self) {}
}

static BUSY: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static IS_FREE: Condvar = Condvar::new();

/// The page asks for several parts of a file at once: the first one unpacks it, and the others wait for that.
struct Turn(PathBuf);

impl Turn {
    fn wait(path: &Path) -> Self {
        let mut busy = BUSY.lock().unwrap();
        while busy.iter().any(|other| other == path) {
            busy = IS_FREE.wait(busy).unwrap();
        }
        busy.push(path.to_path_buf());
        Self(path.to_path_buf())
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        BUSY.lock().unwrap().retain(|other| *other != self.0);
        IS_FREE.notify_all();
    }
}

/// The path of a file as other programs can open it: one inside of an archive is unpacked, one on a server or phone is
/// fetched, other paths come back as they are.
pub fn real(path: &Path) -> Result<PathBuf, String> {
    if crate::remote::is_remote(path) {
        return crate::remote::fetched(path);
    }
    real_in(&place(), path)
}

fn real_in(place: &Path, path: &Path) -> Result<PathBuf, String> {
    if !may_be_inside(path) {
        return Ok(path.to_path_buf());
    }
    let Some((archive, inside)) = split(path) else { return Ok(path.to_path_buf()) };
    if inside.is_empty() {
        return Ok(path.to_path_buf());
    }
    let inside = clean(&inside).ok_or_else(|| gone(&inside))?;
    // Another version of the archive has another folder.
    let mut hasher = DefaultHasher::new();
    Key::of(&archive)?.hash(&mut hasher);
    let mut target = place.join(format!("{:016x}", hasher.finish()));
    target.extend(inside.split('/').map(|piece| file_name(piece, cfg!(windows))));
    let _turn = Turn::wait(&target);
    // It only gets this name when it is whole.
    if target.is_file() {
        return Ok(target);
    }
    let directory = directory(&archive)?;
    let own = directory.named(&inside).ok_or_else(|| gone(&inside))?;
    let Some(entry) = directory.file(&own) else { return Err(format!("“{inside}” is a folder in an archive. Extract it first.")) };
    if entry.is_link {
        return Err(format!("“{inside}” is a link. UniView does not follow links in archives."));
    }
    if entry.is_locked {
        return Err(locked(&entry.path));
    }
    let Some(folder) = target.parent() else { return Err(gone(&inside)) };
    fs::create_dir_all(folder).map_err(|error| in_words(&error, folder, "made"))?;
    let mut files: Vec<Out> = Vec::new();
    for other in beside(&directory, entry) {
        let path = folder.join(file_name(other.name(), cfg!(windows)));
        if !path.exists() {
            files.push((other, path));
        }
    }
    files.push((entry, target.clone()));
    put(&directory, &files)?;
    Ok(target)
}

fn is_assembly(entry: &Entry) -> bool {
    Path::new(entry.name()).extension().is_some_and(|extension| ASSEMBLIES.iter().any(|known| extension.eq_ignore_ascii_case(known)))
}

/// The files in the folder of an assembly: its parts are mostly there. The assembly comes after them, so that it is
/// only there with all of them; so do other assemblies.
fn beside<'a>(directory: &'a Directory, assembly: &Entry) -> Vec<&'a Entry> {
    if !is_assembly(assembly) {
        return Vec::new();
    }
    let folder = assembly.path.rsplit_once('/').map_or("", |(folder, _)| folder);
    let skip = if folder.is_empty() { 0 } else { folder.len() + 1 };
    let is_wanted = |entry: &&Entry| {
        let is_plain = !entry.is_folder() && !entry.is_link && !entry.is_locked;
        is_plain && !entry.path[skip..].contains('/') && entry.index != assembly.index
    };
    let mut room = MOST_BESIDE.saturating_sub(assembly.size);
    let mut found: Vec<&Entry> = directory.below(folder).iter().filter(is_wanted).collect();
    found.retain(|entry| {
        let fits = entry.size <= room;
        if fits {
            room -= entry.size;
        }
        fits
    });
    found.sort_by_key(|entry| is_assembly(entry));
    found
}

/// Unpacks files under other names, all of them in one go, and gives each its own when they are whole. The last one is the
/// one that matters: an assembly also shows without one of its parts.
fn put(directory: &Directory, files: &[Out<'_>]) -> Result<(), String> {
    static COUNT: AtomicU64 = AtomicU64::new(0);
    let Some(last) = files.len().checked_sub(1) else { return Ok(()) };
    let parts: Mutex<BTreeMap<usize, Unfinished>> = Mutex::default();
    let place: &Place<'_> = &|at, packed, buffer| {
        let (entry, path) = &files[at];
        let part = path.with_file_name(format!("{}-{}.part", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        match packed.and_then(|packed| unpack(packed, entry, &part, &QUIET, buffer)) {
            Ok(Some(part)) => drop(parts.lock().unwrap().insert(at, Unfinished::new(part))),
            Err(error) if at == last => return Err(error),
            _ => {}
        }
        Ok(true)
    };
    let done = take_out(directory, files, &QUIET, place);
    let parts = std::mem::take(&mut *parts.lock().unwrap());
    let has_last = parts.contains_key(&last);
    for (at, part) in parts {
        let named = settle(part, &files[at].1);
        if at == last {
            named?;
        }
    }
    if has_last {
        return Ok(());
    }
    if last > 0 {
        // What is beside it can stand in a damaged part of the archive.
        return put(directory, &files[last..]);
    }
    done.and_then(|()| Err(damaged(&files[last].0.path)))
}

fn settle(mut part: Unfinished, path: &Path) -> Result<(), String> {
    match fs::rename(&part.path, path) {
        Ok(()) => part.is_done = true,
        // Another request was quicker, and its file is in use.
        Err(_) if path.is_file() => {}
        Err(error) => return Err(in_words(&error, path, "written")),
    }
    Ok(())
}

/// Removes what was unpacked to be looked at, and is older than a day.
pub fn tidy() {
    tidy_in(&place(), LONGEST_KEPT);
}

fn tidy_in(place: &Path, longest: Duration) {
    for folder in fs::read_dir(place).into_iter().flatten().flatten() {
        let age = folder.metadata().and_then(|about| about.modified()).ok().and_then(|time| time.elapsed().ok());
        if age.is_some_and(|age| age >= longest) {
            let _ = fs::remove_dir_all(folder.path());
        }
    }
}
