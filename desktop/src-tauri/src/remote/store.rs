//! The servers that the user knows. Their passwords are only kept where the system keeps passwords, or in memory until
//! the app is closed.

use std::collections::HashMap;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use serde::{Deserialize, Serialize};

use super::address::{Address, Root};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Server {
    /// As the user calls it.
    pub name: String,
    pub host: String,
    pub port: u16,
    /// Empty for everybody.
    pub user: String,
    pub is_encrypted: bool,
    /// Of a certificate that nobody vouches for, and that the user said yes to.
    pub fingerprint: Option<String>,
    /// The folder to begin with, such as `/home/max`.
    pub start: String,
    /// The password is not kept.
    pub asks: bool,
}

impl Default for Server {
    fn default() -> Server {
        Server { name: String::new(), host: String::new(), port: super::address::USUAL_PORT, user: String::new(), is_encrypted: true, fingerprint: None, start: String::new(), asks: false }
    }
}

impl Server {
    pub fn root(&self) -> Result<Root, String> {
        Root::new(&self.user, &self.host, self.port)
    }

    /// The same written in our way, if it can be a server at all.
    pub fn checked(mut self) -> Result<Server, String> {
        if let Root::Ftp { user, host, port } = self.root()? {
            (self.user, self.host, self.port) = (user, host, port);
        }
        if self.port == 0 {
            return Err("The port is a number from 1 to 65535. Most servers have 21.".into());
        }
        self.name = self.name.trim().to_string();
        if self.name.is_empty() {
            self.name = self.host.clone();
        }
        let start = Address::parse(&format!("ftp://h/{}", self.start.replace('%', "%25").replace('?', "%3F")))?;
        self.start = if start.pieces.is_empty() { String::new() } else { format!("/{}", start.pieces.join("/")) };
        Ok(self)
    }
}

// ── The list ───────────────────────────────────────────────────────────────

static FILE: OnceLock<PathBuf> = OnceLock::new();

/// Where the list is kept. Called once, when the app starts.
pub fn begin(folder: &Path) {
    let _ = FILE.set(folder.join("servers.json"));
}

/// One change at a time.
fn turn() -> MutexGuard<'static, ()> {
    static TURN: Mutex<()> = Mutex::new(());
    TURN.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read_in(file: &Path) -> Result<Vec<Server>, String> {
    match fs::read(file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(|_| format!("The list of servers in “{}” is damaged.", file.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(Vec::new()),
        Err(error) => Err(format!("The list of servers could not be read: {error}")),
    }
}

/// The old list stays until the new one is complete.
fn write_in(file: &Path, servers: &[Server]) -> Result<(), String> {
    let write = || -> std::io::Result<()> {
        if let Some(folder) = file.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = file.with_extension("new");
        let mut out = fs::File::create(&new)?;
        out.write_all(&serde_json::to_vec_pretty(servers)?)?;
        out.sync_all()?;
        drop(out);
        fs::rename(&new, file)
    };
    write().map_err(|error| format!("The list of servers could not be saved: {error}"))
}

fn change_in(file: &Path, change: impl FnOnce(&mut Vec<Server>)) -> Result<(), String> {
    let _turn = turn();
    let mut servers = read_in(file)?;
    change(&mut servers);
    servers.sort_by_key(|server| server.name.to_lowercase());
    write_in(file, &servers)
}

fn file() -> Result<&'static PathBuf, String> {
    FILE.get().ok_or_else(|| "The list of servers is not ready yet. Try again.".to_string())
}

pub fn all() -> Result<Vec<Server>, String> {
    file().and_then(|file| read_in(file))
}

pub fn find(root: &Root) -> Result<Option<Server>, String> {
    Ok(all()?.into_iter().find(|server| server.root().as_ref() == Ok(root)))
}

/// `old` is the one that it takes the place of.
pub fn save(server: &Server, old: Option<&Root>) -> Result<(), String> {
    change_in(file()?, |servers| put(servers, server, old))
}

fn put(servers: &mut Vec<Server>, server: &Server, old: Option<&Root>) {
    let own = server.root().ok();
    servers.retain(|known| {
        let root = known.root().ok();
        root.is_some() && root != own && root.as_ref() != old
    });
    servers.push(server.clone());
}

pub fn remove(root: &Root) -> Result<(), String> {
    change_in(file()?, |servers| servers.retain(|server| server.root().as_ref() != Ok(root)))
}

// ── Passwords ──────────────────────────────────────────────────────────────

/// Those of this start of the app, by the address of their server.
static KNOWN: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn known() -> MutexGuard<'static, Option<HashMap<String, String>>> {
    KNOWN.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What the system keeps for this server. Tests never touch it.
fn safe(root: &Root) -> Option<keyring::Entry> {
    if cfg!(test) {
        return None;
    }
    keyring::Entry::new("UniView FTP", &root.to_string()).ok()
}

pub fn password(server: &Server) -> Option<String> {
    let root = server.root().ok()?;
    let key = root.to_string();
    if let Some(password) = known().as_ref().and_then(|known| known.get(&key)) {
        return Some(password.clone());
    }
    if server.asks {
        return None;
    }
    let password = safe(&root)?.get_password().ok()?;
    known().get_or_insert_default().insert(key, password.clone());
    Some(password)
}

/// Says what is wrong when the system could not keep it: then it is asked for after the next start.
pub fn set_password(root: &Root, password: &str, is_kept: bool) -> Option<String> {
    known().get_or_insert_default().insert(root.to_string(), password.to_string());
    if !is_kept {
        forget_kept(root);
        return None;
    }
    let result = safe(root)?.set_password(password);
    // The cause could have a part of it in it.
    result.err().map(|_| "The system did not store the password, so UniView asks for it after the next start.".to_string())
}

/// It was wrong, or its server is gone.
pub fn forget_password(root: &Root) {
    forget_session(root);
    forget_kept(root);
}

/// Only in memory: what the system keeps may still be right.
pub fn forget_session(root: &Root) {
    if let Some(known) = known().as_mut() {
        known.remove(&root.to_string());
    }
}

fn forget_kept(root: &Root) {
    if let Some(entry) = safe(root) {
        let _ = entry.delete_credential();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(name: &str, host: &str) -> Server {
        Server { name: name.into(), host: host.into(), user: "max".into(), ..Server::default() }
    }

    #[test]
    fn keeps_the_list() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("new/servers.json");
        assert_eq!(read_in(&file), Ok(Vec::new()));
        for one in [server("Work", "b.de"), server("archive", "a.de")] {
            change_in(&file, |servers| put(servers, &one, None)).unwrap();
        }
        let names = |file: &Path| read_in(file).unwrap().into_iter().map(|server| server.name).collect::<Vec<_>>();
        assert_eq!(names(&file), ["archive", "Work"]);
        // The same server with another name, and one with another address in the place of an old one.
        change_in(&file, |servers| put(servers, &server("Office", "B.de"), None)).unwrap();
        change_in(&file, |servers| put(servers, &server("archive", "c.de"), server("", "a.de").root().ok().as_ref())).unwrap();
        assert_eq!(names(&file), ["archive", "Office"]);
        assert!(!folder.path().join("new/servers.new").exists());
        fs::write(&file, "{").unwrap();
        assert!(change_in(&file, |servers| servers.clear()).is_err());
        assert_eq!(fs::read_to_string(&file).unwrap(), "{", "a damaged list was thrown away");
    }

    #[test]
    fn checks_what_was_typed() {
        let good = Server { host: " FTP.Example.com ".into(), user: "anonymous".into(), start: "pub/a b//100%/".into(), ..Server::default() }.checked().unwrap();
        assert_eq!((good.name.as_str(), good.host.as_str(), good.user.as_str(), good.start.as_str()), ("ftp.example.com", "ftp.example.com", "", "/pub/a b/100%"));
        for host in ["", "a b", "ftp://x", "a/b"] {
            assert!(server("x", host).checked().is_err(), "{host}");
        }
        assert!(Server { port: 0, ..server("x", "h") }.checked().is_err());
    }

    #[test]
    fn passwords_stay_out_of_the_list() {
        let one = Server { asks: true, ..server("x", "only-for-this-test.de") };
        let root = one.root().unwrap();
        assert_eq!(password(&one), None);
        set_password(&root, "secret", false);
        assert_eq!(password(&one).as_deref(), Some("secret"));
        assert!(!serde_json::to_string(&one).unwrap().contains("secret") && !format!("{one:?}").contains("secret"));
        forget_password(&root);
        assert_eq!(password(&one), None);
    }

    #[test]
    fn goes_to_the_page_as_it_expects() {
        let text = serde_json::to_string(&server("x", "h")).unwrap();
        assert_eq!(text, r#"{"name":"x","host":"h","port":21,"user":"max","isEncrypted":true,"fingerprint":null,"start":"","asks":false}"#);
        assert_eq!(serde_json::from_str::<Server>(r#"{"host":"h","address":"ftp://h"}"#).unwrap().host, "h");
    }
}
