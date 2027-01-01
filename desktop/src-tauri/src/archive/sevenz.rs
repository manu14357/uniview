//! 7z files, which are only read. Many files are packed there as one block, to become smaller: to get at one of them, all
//! that stand before it have to be unpacked. So each block is only gone through once, for all that is wanted of it.

use std::collections::{BTreeMap, HashMap};
use std::io;
use std::path::Path;

use sevenz_rust2::{Archive, ArchiveEntry, BlockDecoder, Error, Password};

use super::paths::{clean, Kind};
use super::source::Source;
use super::{in_threads, in_words, last_piece, most_threads, Directory, Entry, Key, Out, Place, QUIET, STEP};
use crate::item::Progress;

/// In units of 1,024 bytes. An archive says itself how much is needed to unpack it, and could ask for all there is.
const MOST_FOR_LIST: usize = 1 << 20;
const MOST_FOR_BLOCK: usize = 2 << 20;
/// For all blocks that are unpacked at the same time, in bytes.
const MOST_AT_ONCE: u64 = 4 << 30;

fn archive_in_words(error: &Error, archive: &Path) -> String {
    let name = last_piece(archive);
    match error {
        Error::PasswordRequired | Error::MaybeBadPassword(_) => format!("“{name}” is protected with a password. UniView cannot open such archives."),
        Error::UnsupportedVersion { .. } | Error::ExternalUnsupported | Error::UnsupportedCompressionMethod(_) | Error::Unsupported(_) => {
            format!("“{name}” is packed in a way that UniView does not know.")
        }
        Error::MaxMemLimited { .. } => format!("“{name}” needs more memory to be unpacked than UniView takes for it."),
        Error::Io(error, _) | Error::FileOpen(error, _) if error.raw_os_error().is_some() => in_words(error, archive, "read"),
        _ => format!("“{name}” is damaged, or not a 7z file."),
    }
}

/// Milliseconds since 1970, or 0.
fn modified_of(file: &ArchiveEntry) -> u64 {
    /// From 1601, where Windows begins to count, to 1970.
    const TO_1970: u64 = 11_644_473_600_000;
    if !file.has_last_modified_date {
        return 0;
    }
    (u64::from(file.last_modified_date()) / 10_000).saturating_sub(TO_1970)
}

/// The mode of a file as Unix has it, if the archive was made there.
fn mode_of(file: &ArchiveEntry) -> u32 {
    const HAS_MODE: u32 = 0x8000;
    if file.has_windows_attributes && file.windows_attributes() & HAS_MODE != 0 {
        file.windows_attributes() >> 16
    } else {
        0
    }
}

fn is_link(file: &ArchiveEntry) -> bool {
    const LINK: u32 = 0x400;
    const KIND: u32 = 0o170_000;
    const UNIX_LINK: u32 = 0o120_000;
    let is_marked = file.has_windows_attributes && file.windows_attributes() & LINK != 0;
    is_marked || mode_of(file) & KIND == UNIX_LINK
}

pub fn read(key: Key) -> Result<Directory, String> {
    let mut source = Source::open(&key.path, &QUIET).map_err(|error| in_words(&error, &key.path, "read"))?;
    let archive =
        Archive::read_with_memory_limit(&mut source, &Password::empty(), MOST_FOR_LIST).map_err(|error| archive_in_words(&error, &key.path))?;
    let mut entries = Vec::with_capacity(archive.files.len());
    for (index, file) in archive.files.iter().enumerate() {
        // Some only say that a file is to be deleted.
        if file.is_anti_item() {
            continue;
        }
        let Some(mut path) = clean(file.name()) else { continue };
        if file.is_directory() {
            path.push('/');
        }
        entries.push(Entry {
            path,
            index,
            start: 0,
            size: file.size(),
            modified: modified_of(file),
            is_locked: file.has_stream() && archive.is_file_encrypted(index),
            is_link: is_link(file),
            is_program: mode_of(file) & 0o111 != 0,
        });
    }
    let mut directory = Directory::new(key, Kind::SevenZ, entries);
    directory.blocks = Some(archive);
    Ok(directory)
}

/// The block that a file is packed in. An empty file is in none.
fn block_of(archive: &Archive, index: usize) -> Option<usize> {
    let has_content = archive.files.get(index).is_some_and(ArchiveEntry::has_stream);
    archive.stream_map.file_block_index.get(index).copied().flatten().filter(|_| has_content)
}

pub fn take_out(directory: &Directory, files: &[Out<'_>], progress: &dyn Progress, place: &Place<'_>) -> Result<(), String> {
    let Some(archive) = &directory.blocks else { return Ok(()) };
    let source = directory.source(progress)?;
    // By their places in the list of the archive, and how many are wanted of each block.
    let mut numbers: HashMap<usize, usize> = HashMap::new();
    let mut blocks: BTreeMap<usize, usize> = BTreeMap::new();
    for (at, (entry, _)) in files.iter().enumerate() {
        match block_of(archive, entry.index) {
            Some(block) => {
                numbers.insert(entry.index, at);
                *blocks.entry(block).or_default() += 1;
            }
            None => {
                if !place(at, Ok(&mut io::empty()), &mut [])? {
                    return Ok(());
                }
            }
        }
    }
    let blocks: Vec<(usize, usize)> = blocks.into_iter().collect();
    // No block needs more memory than what is in it.
    let largest = blocks.iter().map(|(block, _)| archive.blocks[*block].get_unpack_size()).max().unwrap_or(0);
    let room = MOST_AT_ONCE / largest.clamp(1, MOST_FOR_BLOCK as u64 * 1024);
    let threads = most_threads().min(blocks.len()).min(usize::try_from(room).unwrap_or(usize::MAX));
    let (numbers, blocks) = (&numbers, &blocks);
    in_threads(blocks.len(), 1, threads, || {
        let mut source = source.clone();
        let mut buffer = vec![0u8; STEP];
        let password = Password::empty();
        move |at: usize| {
            let (block, mut left) = blocks[at];
            let mut index = archive.stream_map.block_first_file_index[block];
            let mut placed = Ok(true);
            let decoder = BlockDecoder::new_with_memory_limit(1, MOST_FOR_BLOCK, block, archive, &password, &mut source);
            let done = decoder.for_each_entries(&mut |_, content| {
                let number = numbers.get(&index);
                index += 1;
                if let Some(at) = number {
                    left -= 1;
                    placed = place(*at, Ok(content), &mut buffer);
                }
                // What is left unread is skipped. Behind the last wanted one nothing has to be unpacked.
                Ok(left > 0 && matches!(placed, Ok(true)))
            });
            match done {
                Err(error) if matches!(placed, Ok(true)) => Err(archive_in_words(&error, &directory.key.path)),
                _ => placed,
            }
        }
    })
}
