//! Places that are not on a drive: FTP servers, and phones and cameras on a cable.
//!
//! - `address`: how their files are written as paths
//! - `place`: what each place can do
//! - `ftp`, `certificate`, `lists`: servers
//! - `phone`: phones and cameras, on Windows
//! - `store`: the servers that the user knows, and their passwords
//! - `job`: copying, moving and deleting
//!
//! Nothing of this is ever fetched by itself: a file only comes here when the user copies it or opens it.

mod address;
mod certificate;
mod ftp;
mod job;
mod lists;
mod phone;
mod place;
mod store;
#[cfg(test)]
mod tests;

use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::{AppHandle, Emitter};

pub use address::is_remote;
use address::{Address, Root};
use ftp::Ftp;
use place::{Place, Trouble};
use store::Server;

use crate::item::{Item, CUT, FOLDER, HIDDEN, LINK, ONLINE};
use crate::ops::names;
use crate::ops::plan::Request;
use crate::{archive, scan};

/// Larger files are not fetched only to be looked at.
const LARGEST_LOOK: u64 = 1 << 30;
/// So long it is not asked again whether a fetched file is still the same.
const SURE: Duration = Duration::from_secs(60);
/// What was fetched is removed after this time.
const LONGEST_KEPT: Duration = Duration::from_secs(24 * 60 * 60);
/// A search on a server goes through so many folders, and takes no longer than this.
const MOST_FOLDERS: usize = 3_000;
const LONGEST_SEARCH: Duration = Duration::from_secs(60);
const DEEPEST: usize = 64;
/// The page hears this often how far a search is.
const TELL: Duration = Duration::from_millis(150);

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

static APP: OnceLock<AppHandle> = OnceLock::new();

/// Called once, when the app starts.
pub fn begin(app: &AppHandle, folder: &Path) {
    store::begin(folder);
    let _ = APP.set(app.clone());
    std::thread::spawn(|| tidy_in(&job::temporary(), LONGEST_KEPT));
}

fn tidy_in(place: &Path, longest: Duration) {
    for item in fs::read_dir(place).into_iter().flatten().flatten() {
        let Ok(about) = item.metadata() else { continue };
        if about.modified().ok().and_then(|time| time.elapsed().ok()).is_some_and(|age| age >= longest) {
            let _ = if about.is_dir() { fs::remove_dir_all(item.path()) } else { fs::remove_file(item.path()) };
        }
    }
}

// ── What others ask ────────────────────────────────────────────────────────

/// For all that only works with files on a drive.
pub fn refuse(path: &Path) -> Result<(), String> {
    if !is_remote(path) {
        return Ok(());
    }
    let address = Address::of(path)?;
    let place = match address.root {
        Root::Ftp { .. } => "on a server",
        Root::Phone(_) => "on a phone or camera",
    };
    Err(format!("“{}” is {place}. That only works with files on this computer: copy it here first.", address.name()))
}

pub fn refuse_any<'a>(paths: impl IntoIterator<Item = &'a PathBuf>) -> Result<(), String> {
    paths.into_iter().try_for_each(|path| refuse(path))
}

/// Whether a job has to do with a place that is not on a drive.
pub fn concerns(request: &Request) -> bool {
    request.sources.iter().chain(&request.target).any(|path| is_remote(path))
}

pub fn prepare(request: &Request) -> Result<job::Plan, String> {
    job::prepare(request, &|address| place_of(address).map_err(|trouble| told(&address.root, trouble)))
}

// ── Servers that are open ──────────────────────────────────────────────────

/// By their addresses.
static OPEN: Mutex<Option<HashMap<String, Arc<Ftp>>>> = Mutex::new(None);

fn close(root: &Root) {
    let old = held(&OPEN).as_mut().and_then(|open| open.remove(&root.to_string()));
    if let Some(old) = old {
        old.close();
    }
}

fn place_of(address: &Address) -> Result<Arc<dyn Place>, Trouble> {
    let root = &address.root;
    if let Root::Phone(device) = root {
        return phone::place(device);
    }
    let key = root.to_string();
    if let Some(known) = held(&OPEN).as_ref().and_then(|open| open.get(&key)) {
        return Ok(known.clone());
    }
    let server = store::find(root).map_err(Trouble::Words)?;
    let server = server.ok_or_else(|| Trouble::Words(format!("“{key}” is not in your list of servers. Add it with the plus button beside “Servers”.")))?;
    let password = match store::password(&server) {
        Some(password) => password,
        None if server.user.is_empty() => String::new(),
        None => return Err(Trouble::Password(format!("“{}” needs the password of {}.", server.name, server.user))),
    };
    Ok(held(&OPEN).get_or_insert_default().entry(key).or_insert_with(|| Arc::new(Ftp::new(server, password))).clone())
}

/// What the page is to ask the user.
#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct Asks {
    address: String,
    kind: &'static str,
    text: String,
    fingerprint: Option<String>,
}

fn asked(root: &Root, trouble: &Trouble) -> Option<Asks> {
    let asks = |kind, text: String, fingerprint| Some(Asks { address: root.to_string(), kind, text, fingerprint });
    match trouble {
        Trouble::Password(text) => asks("password", text.clone(), None),
        Trouble::Certificate { fingerprint, reason } => asks("certificate", reason.clone(), Some(fingerprint.clone())),
        Trouble::NoEncryption => asks("plain", trouble.to_string(), None),
        _ => None,
    }
}

/// The trouble in words. If the user can do something about it, the page asks.
fn told(root: &Root, trouble: Trouble) -> String {
    if matches!(root, Root::Ftp { .. }) {
        if let Some(asks) = asked(root, &trouble) {
            // The next try begins anew, with what the user said.
            close(root);
            if let Some(app) = APP.get() {
                let _ = app.emit("remote-asks", asks);
            }
        }
    }
    trouble.to_string()
}

fn within<T>(address: &Address, work: impl FnOnce(&dyn Place) -> Result<T, Trouble>) -> Result<T, String> {
    place_of(address).and_then(|place| work(&*place)).map_err(|trouble| told(&address.root, trouble))
}

// ── Folders and files ──────────────────────────────────────────────────────

/// To read one would fetch it, which is only done when the user wants to see it.
fn marked(mut item: Item) -> Item {
    if !item.is_folder() {
        item.flags |= ONLINE;
    }
    item
}

/// What is in a folder, in the order of the names, and its path in our way to write it.
pub fn listed(path: &Path, shows_hidden: bool) -> Result<(PathBuf, Vec<Item>), String> {
    let address = Address::of(path)?;
    let items = within(&address, |place| place.list(&address.pieces)).map_err(|reason| {
        if address.pieces.last().is_some_and(|name| archive::is_archive_name(name)) {
            format!("“{}” is an archive. Copy it to this computer to look into it.", address.name())
        } else {
            reason
        }
    })?;
    let mut items: Vec<Item> = items.into_iter().filter(|item| shows_hidden || item.flags & HIDDEN == 0).map(marked).collect();
    scan::sort(&mut items);
    Ok((address.path(), items))
}

/// What a file or folder is, and its path in our way to write it.
pub fn entry(path: &Path) -> Result<(Item, PathBuf), String> {
    let address = Address::of(path)?;
    if address.pieces.is_empty() {
        return Ok((Item { name: address.name(), flags: FOLDER, ..Item::default() }, address.path()));
    }
    let item = within(&address, |place| place.about(&address.pieces))?;
    let item = item.ok_or_else(|| format!("“{}” is not there any more.", address.name()))?;
    Ok((marked(item), address.path()))
}

/// Goes through the folders of a server one after the other. Gives what fits, with the path from `path` on, and whether
/// that is not all.
pub fn search(
    path: &Path,
    query: &scan::Query,
    shows_hidden: bool,
    most: usize,
    is_stopped: &dyn Fn() -> bool,
    tell: &dyn Fn(usize, usize),
) -> Result<(PathBuf, Vec<Item>, u32), String> {
    let address = Address::of(path)?;
    if matches!(address.root, Root::Phone(_)) {
        return Err("UniView cannot search on phones and cameras. Copy the folder to this computer, and search there.".into());
    }
    let (items, is_cut) = within(&address, |place| search_in(place, &address, query, shows_hidden, most, is_stopped, tell))?;
    Ok((address.path(), items, if is_cut { CUT } else { 0 }))
}

fn search_in(
    place: &dyn Place,
    address: &Address,
    query: &scan::Query,
    shows_hidden: bool,
    most: usize,
    is_stopped: &dyn Fn() -> bool,
    tell: &dyn Fn(usize, usize),
) -> Result<(Vec<Item>, bool), Trouble> {
    let wanted = scan::Wanted::new(query);
    let end = Instant::now() + LONGEST_SEARCH;
    let mut waiting = VecDeque::from([Vec::<String>::new()]);
    let mut found: Vec<(Vec<String>, Item)> = Vec::new();
    let (mut folders, mut is_cut, mut told) = (0, false, Instant::now());
    while let Some(below) = waiting.pop_front() {
        if is_stopped() {
            break;
        }
        if folders >= MOST_FOLDERS || found.len() >= most || Instant::now() > end {
            is_cut = true;
            break;
        }
        folders += 1;
        let items = match place.list(&[address.pieces.as_slice(), below.as_slice()].concat()) {
            Ok(items) => items,
            // One of many may not be looked into.
            Err(Trouble::Words(_)) if !below.is_empty() => continue,
            Err(trouble) => return Err(trouble),
        };
        for item in items.into_iter().filter(|item| shows_hidden || item.flags & HIDDEN == 0) {
            if item.is_folder() && item.flags & LINK == 0 && below.len() < DEEPEST {
                waiting.push_back([below.as_slice(), std::slice::from_ref(&item.name)].concat());
            }
            if wanted.has_name(&item.name) && wanted.has_rest(&item) {
                found.push((below.clone(), item));
            }
        }
        if told.elapsed() > TELL {
            told = Instant::now();
            tell(folders, found.len());
        }
    }
    is_cut |= found.len() > most;
    found.truncate(most);
    // In the order of the names alone: with the number of each in the place of its size.
    let mut order: Vec<Item> = found.iter().enumerate().map(|(at, (_, item))| Item { name: item.name.clone(), size: at as u64, ..Item::default() }).collect();
    scan::sort(&mut order);
    let full = |at: usize| {
        let (below, item) = &found[at];
        let name = below.iter().chain([&item.name]).map(String::as_str).collect::<Vec<_>>().join("/");
        marked(Item { name, ..item.clone() })
    };
    Ok((order.iter().map(|item| full(item.size as usize)).collect(), is_cut))
}

/// Makes a folder or an empty file, and gives its path.
pub fn make(folder: &Path, name: &str, is_folder: bool) -> Result<String, String> {
    names::check(name)?;
    let address = Address::of(folder)?.join(name);
    within(&address, |place| {
        if place.list(&address.folder().pieces)?.iter().any(|item| item.name.to_lowercase() == name.to_lowercase()) {
            return Err(Trouble::Words(format!("There is already something named “{name}”.")));
        }
        if is_folder {
            place.make_folder(&address.pieces)
        } else {
            place.write(&address.pieces, &mut std::io::empty(), 0, 0)
        }
    })?;
    Ok(address.to_string())
}

/// Gives new names, all or none of them as far as the server lets itself be turned back.
pub fn rename(names: &[(&Path, &str)]) -> Result<Vec<String>, String> {
    let mut pairs: Vec<(Address, Address)> = Vec::with_capacity(names.len());
    for (path, name) in names {
        if !is_remote(path) {
            return Err("These files are in different places. Rename them one place after the other.".into());
        }
        let from = Address::of(path)?;
        if from.pieces.is_empty() {
            return Err(format!("“{}” cannot get another name here.", from.name()));
        }
        if from.name() != *name {
            names::check(name)?;
        }
        let to = from.folder().join(name);
        pairs.push((from, to));
    }
    let Some((first, _)) = pairs.first() else { return Ok(Vec::new()) };
    if pairs.iter().any(|(from, _)| from.root != first.root) {
        return Err("These files are in different places. Rename them one place after the other.".into());
    }
    within(first, |place| rename_in(place, &pairs))?;
    Ok(pairs.iter().map(|(_, to)| to.to_string()).collect())
}

fn rename_in(place: &dyn Place, pairs: &[(Address, Address)]) -> Result<(), Trouble> {
    // What is there in each folder, without those that get another name: servers replace files without a word.
    let mut taken: HashMap<Vec<String>, HashSet<String>> = HashMap::new();
    let changed: Vec<&(Address, Address)> = pairs.iter().filter(|(from, to)| from != to).collect();
    for (_, to) in &changed {
        let folder = to.folder().pieces;
        if !taken.contains_key(&folder) {
            let there = place.list(&folder)?.into_iter().map(|item| item.name.to_lowercase()).collect();
            taken.insert(folder, there);
        }
    }
    let mut done: Vec<&(Address, Address)> = Vec::new();
    for pair in changed {
        let (from, to) = pair;
        let own = from.name().to_lowercase();
        let new = to.name().to_lowercase();
        // The same name with other large letters is its own.
        let mut there = taken.get_mut(&to.folder().pieces).filter(|_| own != new);
        let result = if there.as_mut().is_some_and(|there| !there.insert(new)) {
            Err(Trouble::Words(format!("There is already something named “{}”.", to.name())))
        } else {
            place.rename(&from.pieces, &to.pieces)
        };
        if let (Ok(()), Some(there)) = (&result, there) {
            there.remove(&own);
        }
        if let Err(trouble) = result {
            for (from, to) in done.into_iter().rev() {
                let _ = place.rename(&to.pieces, &from.pieces);
            }
            return Err(trouble);
        }
        done.push(pair);
    }
    Ok(())
}

// ── Looking at a file ──────────────────────────────────────────────────────

/// What was fetched, and when it was compared with the one on the server.
static FETCHED: Mutex<Option<HashMap<String, (PathBuf, Instant)>>> = Mutex::new(None);

/// A piece of work with a name that only one does at a time.
struct Turn(String);

static BUSY: (Mutex<Vec<String>>, Condvar) = (Mutex::new(Vec::new()), Condvar::new());

impl Turn {
    fn wait(name: &str) -> Turn {
        let mut busy = held(&BUSY.0);
        while busy.iter().any(|other| other == name) {
            busy = BUSY.1.wait(busy).unwrap_or_else(PoisonError::into_inner);
        }
        busy.push(name.to_string());
        Turn(name.to_string())
    }
}

impl Drop for Turn {
    fn drop(&mut self) {
        held(&BUSY.0).retain(|other| *other != self.0);
        BUSY.1.notify_all();
    }
}

/// Fetches a file to a temporary folder, if it is not there yet, and gives its path. Only for what the user opens.
pub fn fetched(path: &Path) -> Result<PathBuf, String> {
    let address = Address::of(path)?;
    within(&address, |place| fetched_in(&job::temporary(), place, &address))
}

fn fetched_in(folder: &Path, place: &dyn Place, address: &Address) -> Result<PathBuf, Trouble> {
    let key = address.to_string();
    // The page asks for several pieces of it at once.
    let _turn = Turn::wait(&key);
    let known = held(&FETCHED).as_ref().and_then(|fetched| fetched.get(&key).cloned());
    if let Some((path, _)) = known.filter(|(path, since)| since.elapsed() < SURE && path.is_file()) {
        return Ok(path);
    }
    let item = place.about(&address.pieces)?.ok_or_else(|| Trouble::Words(format!("“{}” is not there any more.", address.name())))?;
    if item.is_folder() {
        return Err(Trouble::Words(format!("“{}” is a folder.", item.name)));
    }
    if item.size > LARGEST_LOOK {
        return Err(Trouble::Words(format!("“{}” is larger than 1 GB, which is too much to fetch only to look at it. Copy it to this computer first.", item.name)));
    }
    // Another version of it has another folder.
    let mut hasher = DefaultHasher::new();
    (&key, item.size, item.modified).hash(&mut hasher);
    let own = folder.join(format!("{:016x}", hasher.finish()));
    let target = own.join(job::name_here(&item.name));
    if !target.is_file() {
        fs::create_dir_all(&own).map_err(|error| Trouble::Words(format!("There is no place for a temporary file: {error}")))?;
        job::fetch_to(place, &address.pieces, &item, &target).map_err(Trouble::Words)?;
        // Programs are careful with what is not from this computer, if they are told.
        #[cfg(windows)]
        let _ = fs::write(format!("{}:Zone.Identifier", target.display()), "[ZoneTransfer]\r\nZoneId=3\r\n");
        // What is changed in this copy would not go back to the server.
        if let Ok(mut permissions) = fs::metadata(&target).map(|about| about.permissions()) {
            permissions.set_readonly(true);
            let _ = fs::set_permissions(&target, permissions);
        }
    }
    held(&FETCHED).get_or_insert_default().insert(key, (target.clone(), Instant::now()));
    Ok(target)
}

// ── Commands ───────────────────────────────────────────────────────────────

/// A server as the page shows it.
#[derive(Serialize)]
pub struct Shown {
    /// The path of all that is there.
    address: String,
    /// The path that it begins with.
    path: String,
    #[serde(flatten)]
    server: Server,
}

fn shown(server: Server) -> Result<Shown, String> {
    let root = server.root()?;
    let path = Address::parse(&format!("{root}/"))?;
    let path = server.start.split('/').filter(|piece| !piece.is_empty()).fold(path, |path, piece| path.join(piece));
    Ok(Shown { address: root.to_string(), path: path.to_string(), server })
}

async fn beside<T: Send + 'static>(work: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    crate::beside(work).await?
}

fn root_of(address: &str) -> Result<Root, String> {
    Address::parse(address).map(|address| address.root)
}

#[tauri::command]
pub async fn remote_servers() -> Result<Vec<Shown>, String> {
    beside(|| store::all()?.into_iter().map(shown).collect()).await
}

#[derive(Serialize)]
pub struct Saved {
    server: Shown,
    /// It is saved, but something about it is not as it should be.
    note: Option<String>,
}

/// Keeps a server. `old` is the address of the one that it takes the place of. Without a password the one from before stays.
#[tauri::command]
pub async fn remote_save(app: AppHandle, server: Server, password: Option<String>, old: Option<String>) -> Result<Saved, String> {
    beside(move || {
        let server = server.checked()?;
        let root = server.root()?;
        let old = old.as_deref().map(root_of).transpose()?;
        let before = old.as_ref().and_then(|old| store::find(old).ok().flatten()).and_then(|old| store::password(&old));
        store::save(&server, old.as_ref())?;
        close(&root);
        if let Some(old) = old.as_ref().filter(|old| **old != root) {
            close(old);
            store::forget_password(old);
        }
        let note = password.or(before).filter(|_| !server.user.is_empty()).and_then(|password| store::set_password(&root, &password, !server.asks));
        let _ = app.emit("remote-servers", ());
        Ok(Saved { server: shown(server)?, note })
    })
    .await
}

#[tauri::command]
pub async fn remote_remove(app: AppHandle, address: String) -> Result<(), String> {
    beside(move || {
        let root = root_of(&address)?;
        store::remove(&root)?;
        store::forget_password(&root);
        close(&root);
        let _ = app.emit("remote-servers", ());
        Ok(())
    })
    .await
}

/// What came of a first connection.
#[derive(Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Tested {
    /// `start` is the folder that the server begins with.
    Good { start: String },
    Password { text: String },
    Certificate { text: String, fingerprint: String },
    /// It works, but not encrypted.
    Plain { text: String },
    Failed { text: String },
}

fn tested(server: Server, password: String) -> Tested {
    let ftp = Ftp::new(server, password);
    // Not every server tells its first folder, but all of them have one that can be listed.
    let result = ftp.first_folder().or_else(|trouble| match trouble {
        Trouble::Words(_) => ftp.list(&[]).map(|_| String::new()),
        trouble => Err(trouble),
    });
    match result {
        Ok(start) => Tested::Good { start: if start == "/" { String::new() } else { start } },
        Err(Trouble::Password(text)) => Tested::Password { text },
        Err(Trouble::Certificate { fingerprint, reason }) => Tested::Certificate { text: reason, fingerprint },
        Err(trouble @ Trouble::NoEncryption) => Tested::Plain { text: trouble.to_string() },
        Err(trouble) => Tested::Failed { text: trouble.to_string() },
    }
}

/// Logs in once. Without a password the one of `old` is taken, which the page never gets to see.
#[tauri::command]
pub async fn remote_test(server: Server, password: Option<String>, old: Option<String>) -> Result<Tested, String> {
    beside(move || {
        let server = server.checked()?;
        let kept = || {
            let old = store::find(&root_of(old.as_deref()?).ok()?).ok()??;
            // Never to another server than the one it was given for.
            (old.host == server.host && old.port == server.port && old.user == server.user).then(|| store::password(&old))?
        };
        let password = password.or_else(kept).unwrap_or_default();
        Ok(tested(server, password))
    })
    .await
}

/// What the user said when a server asked: the password, or that its certificate is good.
#[tauri::command]
pub async fn remote_answer(address: String, password: Option<String>, is_kept: bool, fingerprint: Option<String>) -> Result<Option<String>, String> {
    beside(move || {
        let root = root_of(&address)?;
        let mut server = store::find(&root)?.ok_or("This server is not in your list any more.")?;
        let mut note = None;
        if password.is_some() && server.asks == is_kept {
            server.asks = !is_kept;
            store::save(&server, None)?;
        }
        if fingerprint.is_some() {
            server.fingerprint = fingerprint;
            store::save(&server, None)?;
        }
        if let Some(password) = password {
            note = store::set_password(&root, &password, is_kept);
        }
        close(&root);
        Ok(note)
    })
    .await
}

/// The phones and cameras that are connected now.
#[tauri::command]
pub async fn remote_phones() -> Result<Vec<phone::Phone>, String> {
    beside(phone::all).await
}
