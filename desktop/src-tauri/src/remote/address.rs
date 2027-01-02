//! Paths of files that are not on a drive: `ftp://user@host:port/folder/file` and `phone://device/storage/folder`.
//! They go through the app as text, in the place where others have a path. desktop/src/remote/address.ts reads the same.

use std::path::{Path, PathBuf};

pub const USUAL_PORT: u16 = 21;
/// Who is not known to a server logs in with this name.
pub const NOBODY: &str = "anonymous";

/// The server or the device that files are on.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Root {
    Ftp { user: String, host: String, port: u16 },
    Phone(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Address {
    pub root: Root,
    /// The folders, and the name at last. Empty for all that is there.
    pub pieces: Vec<String>,
}

/// Whether this is the path of a file that is not on a drive. Nothing that the system does with files may get one.
pub fn is_remote(path: &Path) -> bool {
    let text = path.as_os_str().to_string_lossy();
    let Some((scheme, rest)) = text.split_once(':') else { return false };
    rest.starts_with(['/', '\\']) && ["ftp", "ftps", "sftp", "phone"].iter().any(|own| scheme.eq_ignore_ascii_case(own))
}

/// Letters that would end a piece of an address, or that cannot be seen. All others stay as they are, to be read by people.
fn is_plain(letter: char) -> bool {
    !letter.is_control() && !"%/\\?#\"".contains(letter)
}

fn encode(text: &str, is_plain: impl Fn(char) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut bytes = [0; 4];
    for letter in text.chars() {
        if is_plain(letter) {
            out.push(letter);
        } else {
            letter.encode_utf8(&mut bytes).bytes().for_each(|byte| out.push_str(&format!("%{byte:02X}")));
        }
    }
    out
}

pub fn encode_piece(name: &str) -> String {
    encode(name, is_plain)
}

/// A name of a user or a device stands before signs that have a meaning of their own.
fn encode_name(name: &str) -> String {
    encode(name, |letter| letter.is_ascii_alphanumeric() || "-._~".contains(letter))
}

/// A `%` that is not followed by a number stands for itself.
fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let digit = |at: usize| bytes.get(at).and_then(|byte| char::from(*byte).to_digit(16)).map(|digit| digit as u8);
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        match (bytes[at], digit(at + 1), digit(at + 2)) {
            (b'%', Some(high), Some(low)) => {
                out.push(high * 16 + low);
                at += 3;
            }
            (byte, ..) => {
                out.push(byte);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn bad(text: &str) -> String {
    format!("“{text}” is not an address that UniView understands. It looks like ftp://name@server/folder.")
}

impl Address {
    /// A password in it is not taken over: it has no business in a path.
    pub fn parse(text: &str) -> Result<Address, String> {
        let (scheme, rest) = text.split_once(':').ok_or_else(|| bad(text))?;
        // Never said back with a password in it.
        let rest = rest.replace('\\', "/");
        let rest = rest.strip_prefix("//").ok_or_else(|| bad(scheme))?;
        let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
        let root = match scheme.to_ascii_lowercase().as_str() {
            "ftp" | "ftps" => Root::ftp(authority)?,
            "phone" if !authority.is_empty() => Root::Phone(decode(authority)),
            "sftp" => return Err("SFTP servers cannot be opened yet. Many of them also speak FTP with encryption: try ftp://.".into()),
            _ => return Err(bad(scheme)),
        };
        let mut pieces: Vec<String> = Vec::new();
        for piece in path.split('/').map(decode) {
            match piece.as_str() {
                "" | "." => {}
                ".." => drop(pieces.pop()),
                _ if piece.contains(['/', '\0', '\r', '\n']) => return Err("There is a letter in this address that no file can have in its name.".into()),
                _ => pieces.push(piece),
            }
        }
        Ok(Address { root, pieces })
    }

    pub fn of(path: &Path) -> Result<Address, String> {
        Address::parse(&path.to_string_lossy())
    }

    #[cfg(any(windows, test))]
    pub fn of_root(root: Root) -> Address {
        Address { root, pieces: Vec::new() }
    }

    pub fn join(&self, name: &str) -> Address {
        let mut pieces = self.pieces.clone();
        pieces.push(name.to_string());
        Address { root: self.root.clone(), pieces }
    }

    /// The folder that it is in. What is at the top is in itself.
    pub fn folder(&self) -> Address {
        Address { root: self.root.clone(), pieces: self.pieces[..self.pieces.len().saturating_sub(1)].to_vec() }
    }

    pub fn name(&self) -> String {
        self.pieces.last().cloned().unwrap_or_else(|| self.root.name())
    }

    /// Whether it is this folder or below it. Servers with Windows do not tell large letters from small ones.
    pub fn is_within(&self, folder: &Address) -> bool {
        let small = |pieces: &[String]| pieces.iter().map(|piece| piece.to_lowercase()).collect::<Vec<_>>();
        self.root == folder.root && small(&self.pieces).starts_with(&small(&folder.pieces))
    }

    pub fn path(&self) -> PathBuf {
        PathBuf::from(self.to_string())
    }
}

impl std::fmt::Display for Address {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(out, "{}", self.root)?;
        self.pieces.iter().try_for_each(|piece| write!(out, "/{}", encode_piece(piece)))
    }
}

impl Root {
    /// What stands between `ftp://` and the first folder.
    fn ftp(authority: &str) -> Result<Root, String> {
        let (user, place) = match authority.rsplit_once('@') {
            Some((user, place)) => (decode(user.split(':').next().unwrap_or_default()), place),
            None => (String::new(), authority),
        };
        let (host, port) = match place.strip_prefix('[').and_then(|rest| rest.split_once(']')) {
            Some((host, rest)) => (host, rest.strip_prefix(':')),
            // An address of version 6 has colons itself.
            None if place.matches(':').count() > 1 => (place, None),
            None => place.split_once(':').map_or((place, None), |(host, port)| (host, Some(port))),
        };
        let port = match port {
            None | Some("") => USUAL_PORT,
            Some(port) => port.parse().ok().filter(|port| *port > 0).ok_or_else(|| format!("“{port}” is not the number of a port."))?,
        };
        Root::new(&user, host, port)
    }

    pub fn new(user: &str, host: &str, port: u16) -> Result<Root, String> {
        let host = decode(host.trim()).to_lowercase();
        if host.is_empty() || host.chars().any(|letter| letter.is_whitespace() || letter.is_control() || "/\\@?#%\"<>".contains(letter)) {
            return Err("Type the address of the server, such as ftp.example.com.".into());
        }
        if user.chars().any(char::is_control) {
            return Err("There is a letter in the name of the user that cannot be seen. Type it again.".into());
        }
        let user = if user.eq_ignore_ascii_case(NOBODY) { "" } else { user };
        Ok(Root::Ftp { user: user.to_string(), host, port })
    }

    /// For people, as long as it has no better name.
    pub fn name(&self) -> String {
        match self {
            Root::Ftp { host, .. } => host.clone(),
            Root::Phone(_) => "Phone".into(),
        }
    }
}

impl std::fmt::Display for Root {
    fn fmt(&self, out: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Root::Phone(device) => write!(out, "phone://{}", encode_name(device)),
            Root::Ftp { user, host, port } => {
                write!(out, "ftp://")?;
                if !user.is_empty() {
                    write!(out, "{}@", encode_name(user))?;
                }
                if host.contains(':') {
                    write!(out, "[{host}]")?;
                } else {
                    write!(out, "{host}")?;
                }
                if *port != USUAL_PORT {
                    write!(out, ":{port}")?;
                }
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turned(text: &str) -> String {
        Address::parse(text).unwrap().to_string()
    }

    #[test]
    fn tells_them_from_paths() {
        for yes in ["ftp://a", "FTP://a/b", "ftps://a", "sftp://a", "phone://x/y", "ftp:\\\\a\\b"] {
            assert!(is_remote(Path::new(yes)), "{yes}");
        }
        for no in ["C:\\a", "/ftp://a", "\\\\server\\ftp:", "ftp", "ftp:a", "a/ftp://b", "", "http://a"] {
            assert!(!is_remote(Path::new(no)), "{no}");
        }
    }

    #[test]
    fn reads_and_writes_addresses() {
        assert_eq!(turned("ftp://Example.com"), "ftp://example.com");
        assert_eq!(turned("FTP://max@Example.com:21/a/b/"), "ftp://max@example.com/a/b");
        assert_eq!(turned("ftp://anonymous@h:2121//a/./x/../b"), "ftp://h:2121/a/b");
        assert_eq!(turned("ftp://a%40b.de@h/c%20d%25"), "ftp://a%40b.de@h/c d%25");
        assert_eq!(turned("ftp://a@b@h/"), "ftp://a%40b@h");
        assert_eq!(turned("ftp://[::1]:2121/x"), "ftp://[::1]:2121/x");
        assert_eq!(turned("ftp://h\\Gärten\\100%"), "ftp://h/Gärten/100%25");
        assert_eq!(turned("ftp://h/../../x"), "ftp://h/x");
    }

    #[test]
    fn forgets_passwords() {
        let address = Address::parse("ftp://max:secret@h/a").unwrap();
        assert_eq!(address.to_string(), "ftp://max@h/a");
        for bad in ["ftp://max:secret@h:99999/", "ftp://max:secret@/", "ftp:/max:secret@h", "nothing://max:secret@h"] {
            assert!(!Address::parse(bad).unwrap_err().contains("secret"), "{bad}");
        }
    }

    #[test]
    fn keeps_the_number_of_a_device() {
        let device = r"\\?\usb#vid_04e8&pid_6860#r58#{6ac27878}";
        let address = Address { root: Root::Phone(device.into()), pieces: vec!["Internal storage".into(), "a/b?".into()] };
        let text = address.to_string();
        assert!(!text.contains('\\') && !text[8..].contains('#'), "{text}");
        assert_eq!(Address::parse(&text.replace("a%2Fb", "ab")).unwrap().root, address.root);
    }

    #[test]
    fn refuses_what_no_file_can_be_named() {
        for bad in ["ftp://h/a%0Ab", "ftp://h/a%2Fb", "ftp://h/a%00", "ftp://", "ftp://a b/", "phone://", "sftp://h/x"] {
            assert!(Address::parse(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn knows_what_is_in_what() {
        let at = |text: &str| Address::parse(text).unwrap();
        assert!(at("ftp://h/a/b").is_within(&at("ftp://h/A")) && at("ftp://h/a").is_within(&at("ftp://h")));
        assert!(!at("ftp://h/ab").is_within(&at("ftp://h/a")) && !at("ftp://i/a").is_within(&at("ftp://h")));
        assert_eq!((at("ftp://h/a/b").folder(), at("ftp://h").folder()), (at("ftp://h/a"), at("ftp://h")));
        assert_eq!((at("ftp://h/a").join("b %").to_string(), at("ftp://h").name()), ("ftp://h/a/b %25".into(), "h".into()));
    }
}
