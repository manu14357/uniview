//! What is kept between two starts of the app: the settings, and the key of this computer.

use std::fs;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::bytes::random;
use super::secure::{Key, Keys};

const SETTINGS: &str = "settings.json";
const KEY: &str = "key";

/// A computer that the user has confirmed.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Known {
    /// As hexadecimal digits. Only this counts: a name can be chosen by anyone.
    pub key: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    pub is_on: bool,
    /// Empty for the name of the computer.
    pub name: String,
    /// For received files. Nothing for the usual one.
    pub folder: Option<PathBuf>,
    /// Their files are taken without asking.
    pub trusted: Vec<Known>,
    /// Files were sent to them after the codes were compared: that is not asked again.
    pub known: Vec<Known>,
}

impl Settings {
    /// Whether the name is that of a computer with another key. The one with this key is then somebody else, or new.
    pub fn is_name_of_other(&self, name: &str, key: &str) -> bool {
        let folded = |name: &str| name.trim().to_lowercase();
        self.known.iter().chain(&self.trusted).any(|one| one.key != key && folded(&one.name) == folded(name))
    }
}

fn not_kept(error: &io::Error) -> String {
    format!("The settings of Nearby could not be kept: {error}")
}

/// Writes a file in one step: it is never half there.
fn write(path: &Path, content: &[u8]) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_extension("new");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    // On Windows the folder of the app belongs to the user alone already.
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&new)?;
    file.write_all(content)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&new, path)
}

/// The usual ones when there are none yet, or when they cannot be read.
pub fn load(folder: &Path) -> Settings {
    fs::read(folder.join(SETTINGS)).ok().and_then(|text| serde_json::from_slice(&text).ok()).unwrap_or_default()
}

pub fn save(folder: &Path, settings: &Settings) -> Result<(), String> {
    let text = serde_json::to_vec_pretty(settings).map_err(|error| error.to_string())?;
    write(&folder.join(SETTINGS), &text).map_err(|error| not_kept(&error))
}

/// The key of this computer. It is made when it is needed for the first time.
pub fn keys(folder: &Path) -> Result<Keys, String> {
    let path = folder.join(KEY);
    match fs::read(&path) {
        Ok(bytes) => {
            let secret: Result<Key, _> = bytes.try_into();
            if let Ok(secret) = secret {
                return Keys::of(secret);
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        // Not a new one: the others would not know this computer any more.
        Err(error) => return Err(format!("The key of this computer could not be read: {error}")),
    }
    let keys = Keys::of(random()?)?;
    write(&path, keys.secret()).map_err(|error| not_kept(&error))?;
    Ok(keys)
}

/// A key from its hexadecimal digits.
pub fn key_of(digits: &str) -> Option<Key> {
    let mut key = Key::default();
    let is_good = digits.len() == 2 * key.len() && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    for (at, byte) in key.iter_mut().enumerate().filter(|_| is_good) {
        *byte = u8::from_str_radix(&digits[2 * at..2 * at + 2], 16).ok()?;
    }
    is_good.then_some(key)
}

/// As the system calls this computer.
pub fn computer_name() -> String {
    let name = system_name().unwrap_or_default();
    let name = super::bytes::shown(name.trim_end_matches(".local"), super::find::LONGEST_NAME);
    if name.is_empty() {
        "My computer".into()
    } else {
        name
    }
}

#[cfg(windows)]
fn system_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

#[cfg(target_os = "macos")]
fn system_name() -> Option<String> {
    let mut name = [0u8; 256];
    if unsafe { libc::gethostname(name.as_mut_ptr().cast(), name.len() - 1) } != 0 {
        return None;
    }
    let end = name.iter().position(|byte| *byte == 0)?;
    Some(String::from_utf8_lossy(&name[..end]).into_owned())
}

#[cfg(not(any(windows, target_os = "macos")))]
fn system_name() -> Option<String> {
    fs::read_to_string("/etc/hostname").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_settings() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join("nearby");
        assert_eq!(load(&place), Settings::default());
        let settings = Settings { is_on: true, name: "Anna".into(), folder: Some("here".into()), ..Settings::default() };
        let settings = Settings { trusted: vec![Known { key: "00ff".into(), name: "Ben".into() }], known: vec![Known { key: "aa".into(), name: "Eve".into() }], ..settings };
        save(&place, &settings).unwrap();
        assert_eq!(load(&place), settings);
        fs::write(place.join(SETTINGS), "{ not good").unwrap();
        assert_eq!(load(&place), Settings::default());
        // One of an older version has less in it.
        fs::write(place.join(SETTINGS), r#"{"isOn":true}"#).unwrap();
        assert!(load(&place).is_on);
    }

    #[test]
    fn knows_when_a_name_has_another_key() {
        let settings = Settings { known: vec![Known { key: "00ff".into(), name: "Ben".into() }], ..Settings::default() };
        assert!(settings.is_name_of_other(" ben", "aa") && !settings.is_name_of_other("Ben", "00ff") && !settings.is_name_of_other("Eve", "aa"));
    }

    #[test]
    fn keeps_the_key() {
        let folder = tempfile::tempdir().unwrap();
        let first = keys(folder.path()).unwrap();
        assert_eq!(keys(folder.path()).unwrap().public, first.public);
        assert_eq!(fs::read(folder.path().join(KEY)).unwrap(), first.secret());
        fs::write(folder.path().join(KEY), "broken").unwrap();
        assert_ne!(keys(folder.path()).unwrap().public, first.public);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn reads_a_key() {
        let key = keys(tempfile::tempdir().unwrap().path()).unwrap().public;
        assert_eq!(key_of(&super::super::bytes::hex(&key)), Some(key));
        assert!(key_of("00ff").is_none() && key_of(&"ü".repeat(32)).is_none() && key_of(&"g".repeat(64)).is_none());
    }

    #[test]
    fn has_a_name() {
        assert!(!computer_name().is_empty());
    }
}
