//! The list of what is sent: made on one computer, checked on the other.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use super::bytes::Bytes;
use super::end::{End, Reason};
use super::names;
use super::secure::{Ears, Mouth, Secret, BYTES, GOES_ON};

/// Files and folders.
pub const MOST_ITEMS: usize = 200_000;
/// Of the whole list, packed.
const MOST_BYTES: usize = 64 << 20;
const LONGEST_NAME: usize = 200;
/// Smaller files are read and written several at a time.
pub const SMALL: u64 = 256 << 10;
const MOST_TOGETHER: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    File,
    Folder,
    /// A file that can be run. Only macOS has this mark.
    Program,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Item {
    /// With `/`, from what was chosen on.
    pub path: String,
    pub kind: Kind,
    pub size: u64,
    /// In milliseconds since 1970, or 0.
    pub modified: u64,
}

/// What another computer wants to send.
#[derive(Debug, Clone, PartialEq)]
pub struct Offer {
    pub items: Vec<Item>,
    pub bytes: u64,
}

/// Where the files are in a list.
pub fn files_in(items: &[Item]) -> Vec<usize> {
    (0..items.len()).filter(|at| items[*at].kind != Kind::Folder).collect()
}

/// How many of the files at the front are worked on at the same time: one large one, or several small ones.
pub fn together(items: &[Item], files: &[usize]) -> usize {
    let small = files.iter().take(MOST_TOGETHER).take_while(|at| items[**at].size <= SMALL).count();
    small.max(1).min(files.len())
}

/// The first names of what was chosen, without what is in the folders.
pub fn first_names(items: &[Item], most: usize) -> Vec<String> {
    let mut names: Vec<&str> = Vec::new();
    for item in items {
        let name = item.path.split('/').next().unwrap_or_default();
        if !names.contains(&name) {
            names.push(name);
        }
        if names.len() == most {
            break;
        }
    }
    names.into_iter().map(|name| super::bytes::shown(name, 120)).collect()
}

// ── Making it ──────────────────────────────────────────────────────────────

/// What is to be sent, and where each of it is here.
pub struct Found {
    pub items: Vec<Item>,
    pub places: Vec<PathBuf>,
    pub bytes: u64,
    /// Links, and what could not be read.
    pub left_out: u64,
}

impl Found {
    fn add(&mut self, path: String, place: PathBuf, about: &fs::Metadata) -> Result<(), End> {
        if self.items.len() == MOST_ITEMS {
            return Err(End::own("These are more than 200,000 files and folders. Send them in parts, or pack them into an archive first.", Reason::List));
        }
        let size = if about.is_dir() { 0 } else { about.len() };
        let modified = time_of(about);
        self.bytes = self.bytes.checked_add(size).ok_or(End::Nonsense)?;
        self.items.push(Item { path, kind: kind_of(about), size, modified });
        self.places.push(place);
        Ok(())
    }
}

/// When something was last changed, in milliseconds since 1970, or 0.
pub fn time_of(about: &fs::Metadata) -> u64 {
    about.modified().ok().and_then(|time| time.duration_since(UNIX_EPOCH).ok()).map_or(0, |time| time.as_millis() as u64)
}

#[cfg(unix)]
fn kind_of(about: &fs::Metadata) -> Kind {
    use std::os::unix::fs::PermissionsExt;
    match about.is_dir() {
        true => Kind::Folder,
        false if about.permissions().mode() & 0o100 != 0 => Kind::Program,
        false => Kind::File,
    }
}

#[cfg(not(unix))]
fn kind_of(about: &fs::Metadata) -> Kind {
    if about.is_dir() {
        Kind::Folder
    } else {
        Kind::File
    }
}

/// A name as it goes over. In it `\` is a letter on macOS, and on Windows it never is in one.
fn name_of(name: &std::ffi::OsStr) -> String {
    name.to_string_lossy().replace('\\', "_")
}

/// Looks through what was chosen. Links that are in folders are left out: where they lead, nobody has chosen.
pub fn gather(chosen: &[PathBuf], goes_on: &dyn Fn() -> bool) -> Result<Found, End> {
    let mut found = Found { items: Vec::new(), places: Vec::new(), bytes: 0, left_out: 0 };
    let mut taken = HashSet::new();
    for place in chosen {
        let Some(name) = place.file_name() else {
            return Err(End::own("A whole drive cannot be sent. Choose folders or files on it.", Reason::Source));
        };
        let name = name_of(name);
        let about = fs::metadata(place).ok().filter(|about| about.is_dir() || about.is_file());
        let about = about.ok_or_else(|| End::own(format!("“{name}” is not there any more, or may not be read."), Reason::Source))?;
        // Two of them can be from two folders.
        let free = (1..).map(|number| names::numbered(&name, number, about.is_dir())).find(|name| taken.insert(name.to_lowercase()));
        let mut waiting = vec![(free.unwrap_or(name), place.clone(), about)];
        while let Some((path, place, about)) = waiting.pop() {
            if !goes_on() {
                return Err(End::Cancelled);
            }
            let is_folder = about.is_dir();
            found.add(path.clone(), place.clone(), &about)?;
            if !is_folder {
                continue;
            }
            let Ok(entries) = fs::read_dir(&place) else {
                found.left_out += 1;
                continue;
            };
            for entry in entries {
                let about = entry.as_ref().ok().and_then(|entry| entry.metadata().ok());
                let (Ok(entry), Some(about)) = (entry, about) else {
                    found.left_out += 1;
                    continue;
                };
                let path = format!("{path}/{}", name_of(&entry.file_name()));
                let is_good = (about.is_dir() || about.is_file()) && path.len() <= names::LONGEST_PATH;
                if !is_good {
                    found.left_out += 1;
                } else if about.is_dir() {
                    waiting.push((path, entry.path(), about));
                } else {
                    found.add(path, entry.path(), &about)?;
                }
            }
        }
    }
    Ok(found)
}

// ── Over the network ───────────────────────────────────────────────────────

/// The first word of the one who sends: its name, and whether its user has confirmed this computer before. If not, the list
/// comes only after that, and the other screen shows the code until then.
pub fn introduce(mouth: &mut Mouth, name: &str, is_known: bool) -> Result<(), End> {
    let name: String = name.chars().take(LONGEST_NAME / 4).collect();
    mouth.say(BYTES, &[&[u8::from(is_known), name.len() as u8], name.as_bytes()].concat())
}

/// The first word of one that wants to go on after a break. Said only to the computer with the right key.
pub fn come_back(mouth: &mut Mouth, secret: &Secret) -> Result<(), End> {
    mouth.say(BYTES, &[&[2, secret.len() as u8], secret.as_slice()].concat())
}

/// What somebody says first.
#[derive(Debug, PartialEq)]
pub enum First {
    New { name: String, is_known: bool },
    GoesOn(Secret),
}

pub fn meet(ears: &mut Ears, version: u8) -> Result<First, End> {
    let mut head = [0; 2];
    ears.take(&mut head)?;
    let [kind, length] = head;
    if usize::from(length) > LONGEST_NAME {
        return Err(End::Nonsense);
    }
    let mut what = vec![0; usize::from(length)];
    ears.take(&mut what)?;
    if !ears.is_empty() {
        return Err(End::Nonsense);
    }
    match kind {
        0 | 1 => Ok(First::New { name: String::from_utf8(what).map_err(|_| End::Nonsense)?, is_known: kind == 1 }),
        2 if version >= GOES_ON => what.try_into().map(First::GoesOn).map_err(|_| End::Nonsense),
        _ => Err(End::Nonsense),
    }
}

pub fn pack(items: &[Item]) -> Vec<u8> {
    let mut body = Vec::with_capacity(items.len() * 48);
    for Item { path, kind, size, modified } in items {
        body.push(match kind {
            Kind::File => 0,
            Kind::Folder => 1,
            Kind::Program => 2,
        });
        body.extend_from_slice(&(path.len() as u16).to_le_bytes());
        body.extend_from_slice(path.as_bytes());
        body.extend_from_slice(&size.to_le_bytes());
        body.extend_from_slice(&modified.to_le_bytes());
    }
    let mut out = Vec::with_capacity(body.len() + 8);
    out.extend_from_slice(&(items.len() as u32).to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.append(&mut body);
    out
}

fn unpack(body: &[u8], count: usize) -> Option<(Vec<Item>, u64)> {
    let mut rest = Bytes(body);
    let mut bytes = 0u64;
    // None of them is shorter than this: a list cannot say that it has more than it has.
    let mut items = Vec::with_capacity(count.min(body.len() / 19));
    for _ in 0..count {
        let kind = match rest.byte()? {
            0 => Kind::File,
            1 => Kind::Folder,
            2 => Kind::Program,
            _ => return None,
        };
        let length = usize::from(rest.u16()?);
        let path = rest.text(length)?.to_string();
        let item = Item { path, kind, size: rest.u64()?, modified: rest.u64()? };
        if kind == Kind::Folder && item.size != 0 {
            return None;
        }
        bytes = bytes.checked_add(item.size)?;
        items.push(item);
    }
    (rest.0.is_empty() && !items.is_empty()).then_some((items, bytes))
}

/// How many items a list says it has, and how many bytes come after that. `None` when it is too much.
fn head_of(head: [u8; 8]) -> Option<(usize, usize)> {
    let mut numbers = Bytes(&head);
    let (count, length) = (u32::from_le_bytes(numbers.array()?) as usize, u32::from_le_bytes(numbers.array()?) as usize);
    (count <= MOST_ITEMS && length <= MOST_BYTES).then_some((count, length))
}

/// A list that was kept on this computer, from the front of something.
pub fn kept(rest: &mut Bytes) -> Option<Offer> {
    let (count, length) = head_of(rest.array()?)?;
    let (items, bytes) = unpack(rest.take(length)?, count)?;
    Some(Offer { items, bytes })
}

/// With the secret of this transfer, if the other end can go on after a break.
pub fn send(mouth: &mut Mouth, items: &[Item], secret: Option<&Secret>) -> Result<(), End> {
    let mut list = pack(items);
    if list.len() > MOST_BYTES {
        return Err(End::own("The names of these files are too long to send all at once. Send them in parts.", Reason::List));
    }
    if let Some(secret) = secret {
        list.extend_from_slice(secret);
    }
    mouth.say(BYTES, &list)
}

pub fn receive(ears: &mut Ears, version: u8) -> Result<(Offer, Option<Secret>), End> {
    let mut head = [0; 8];
    ears.take(&mut head)?;
    let (count, length) = head_of(head).ok_or(End::Nonsense)?;
    let body = ears.take_long(length, &|| true)?;
    let (items, bytes) = unpack(&body, count).ok_or(End::Nonsense)?;
    let mut secret = None;
    if version >= GOES_ON {
        ears.take(secret.insert([0; 32]))?;
    }
    // Nothing more is said before the answer.
    if !ears.is_empty() {
        return Err(End::Nonsense);
    }
    Ok((Offer { items, bytes }, secret))
}

/// The paths of the items below the folder for received files. `None` if one of them would lead out of it.
pub fn local(items: &[Item]) -> Option<Vec<PathBuf>> {
    items.iter().map(|item| names::local(&item.path, cfg!(windows))).collect()
}

/// The last piece of a path, for words about it.
pub fn last_piece(path: &Path) -> String {
    super::bytes::shown(&path.file_name().unwrap_or_default().to_string_lossy(), 120)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str, kind: Kind, size: u64) -> Item {
        Item { path: path.into(), kind, size, modified: 1_700_000_000_123 }
    }

    fn unpacked(list: &[u8]) -> Option<(Vec<Item>, u64)> {
        unpack(&list[8..], list[0] as usize)
    }

    #[test]
    fn a_list_comes_out_as_it_went_in() {
        let items = [item("Gärten", Kind::Folder, 0), item("Gärten/a.stp", Kind::File, 5_000_000_000), item("run", Kind::Program, 7)];
        assert_eq!(unpacked(&pack(&items)), Some((items.to_vec(), 5_000_000_007)));
        let longer = [pack(&items), vec![1, 2, 3]].concat();
        let mut rest = Bytes(&longer);
        assert_eq!(kept(&mut rest).unwrap().items, items);
        assert_eq!(rest.0, [1, 2, 3]);
        assert!((0..longer.len() - 3).all(|end| kept(&mut Bytes(&longer[..end])).is_none()));
    }

    #[test]
    fn a_bad_list_is_no_list() {
        let items = [item("a", Kind::File, 1), item("b", Kind::File, 2)];
        let good = pack(&items);
        let body = &good[8..];
        assert!(unpack(body, 2).is_some());
        // One more or less than there are, cut anywhere, or nothing at all.
        assert!(unpack(body, 1).is_none() && unpack(body, 3).is_none() && unpack(&[], 0).is_none());
        assert!((0..body.len()).all(|end| unpack(&body[..end], 2).is_none()));
        assert!(unpacked(&pack(&[item("a", Kind::Folder, 1)])).is_none());
        assert!(unpacked(&pack(&[item("a", Kind::File, u64::MAX), item("b", Kind::File, 1)])).is_none());
        let mut other = body.to_vec();
        other[0] = 9;
        assert!(unpack(&other, 2).is_none());
        other[0] = 0;
        other[3] = 0xff;
        assert!(unpack(&other, 2).is_none());
    }

    #[test]
    fn works_on_small_files_together() {
        let mut items = vec![item("large", Kind::File, SMALL + 1), item("folder", Kind::Folder, 0)];
        items.extend((0..100).map(|number| item(&number.to_string(), Kind::File, SMALL)));
        items.push(item("large too", Kind::File, SMALL * 9));
        let files = files_in(&items);
        assert_eq!(files.len(), 102);
        let (mut at, mut groups) = (0, Vec::new());
        while at < files.len() {
            groups.push(together(&items, &files[at..]));
            at += groups[groups.len() - 1];
        }
        assert_eq!(groups, [1, 64, 36, 1]);
    }

    #[test]
    fn names_what_was_chosen() {
        let items = [item("a", Kind::Folder, 0), item("a/b", Kind::File, 1), item("c", Kind::File, 1), item("d", Kind::File, 1)];
        assert_eq!(first_names(&items, 5), ["a", "c", "d"]);
        assert_eq!(first_names(&items, 2), ["a", "c"]);
    }

    #[test]
    fn finds_all_that_is_in_folders() {
        let folder = tempfile::tempdir().unwrap();
        let at = |path: &str| folder.path().join(path);
        fs::create_dir_all(at("one/deep/deeper")).unwrap();
        fs::create_dir_all(at("two/One")).unwrap();
        fs::write(at("one/deep/a.txt"), "abc").unwrap();
        fs::write(at("two/b.txt"), "").unwrap();
        let found = gather(&[at("one"), at("two/One"), at("two/b.txt")], &|| true).unwrap();
        let mut paths: Vec<&str> = found.items.iter().map(|item| item.path.as_str()).collect();
        paths.sort_unstable();
        // The two that have the same name to Windows are told apart.
        assert_eq!(paths, ["One (2)", "b.txt", "one", "one/deep", "one/deep/a.txt", "one/deep/deeper"]);
        assert_eq!((found.bytes, found.left_out, found.places.len()), (3, 0, 6));
        assert!(found.items.iter().zip(&found.places).all(|(item, place)| place.is_dir() == (item.kind == Kind::Folder)));
        assert!(matches!(gather(&[at("gone")], &|| true), Err(End::Own { .. })));
        assert_eq!(gather(&[at("one")], &|| false).err(), Some(End::Cancelled));
        let root = folder.path().ancestors().last().unwrap().to_path_buf();
        assert!(gather(&[root], &|| true).is_err());
    }
}
