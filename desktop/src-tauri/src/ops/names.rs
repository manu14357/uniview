//! Names of files: which ones are good, and which ones are free.

use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use super::files;

/// In units of UTF-16, as Windows and macOS count them.
const LONGEST: usize = 255;
/// So many names are tried until a free one is found.
const MOST_TRIES: u32 = 100_000;

/// Says what is wrong with a name for a file or folder.
pub fn check(name: &str) -> Result<(), String> {
    if name.trim().is_empty() {
        return Err("Type a name.".into());
    }
    if name == "." || name == ".." {
        return Err(format!("“{name}” cannot be a name."));
    }
    if name.encode_utf16().count() > LONGEST {
        return Err(format!("The name is too long. It can have {LONGEST} letters."));
    }
    check_for_system(name)
}

#[cfg(windows)]
fn check_for_system(name: &str) -> Result<(), String> {
    if let Some(bad) = name.chars().find(|letter| r#"<>:"/\|?*"#.contains(*letter)) {
        return Err(format!("A name cannot have the letter {bad} in it."));
    }
    if name.chars().any(|letter| (letter as u32) < 32) {
        return Err("The name has a letter in it that cannot be seen. Type it again.".into());
    }
    if name.ends_with(['.', ' ']) {
        return Err("A name cannot end with a dot or a space.".into());
    }
    // Windows keeps these for devices, also with an ending.
    let first = name.split('.').next().unwrap_or(name).trim_end().to_uppercase();
    let is_port = |start: &str| {
        let rest = first.strip_prefix(start).unwrap_or_default();
        rest.chars().count() == 1 && rest.chars().all(|letter| letter.is_ascii_digit() || "¹²³".contains(letter))
    };
    if matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || is_port("COM") || is_port("LPT") {
        return Err(format!("Windows keeps the name “{first}” for itself. Choose another one."));
    }
    Ok(())
}

#[cfg(not(windows))]
fn check_for_system(name: &str) -> Result<(), String> {
    match name.chars().find(|letter| matches!(letter, '/' | ':' | '\0')) {
        Some('\0') => Err("The name has a letter in it that cannot be seen. Type it again.".into()),
        Some(bad) => Err(format!("A name cannot have the letter {bad} in it.")),
        None => Ok(()),
    }
}

/// The name without its ending, and the ending with its dot. A folder has none, and neither has `.git`.
fn pieces(name: &str, is_folder: bool) -> (&str, &str) {
    match name.rfind('.') {
        Some(at) if at > 0 && !is_folder => name.split_at(at),
        _ => (name, ""),
    }
}

/// A path in `folder` where nothing is yet: `a.stp`, or else `a (2).stp`.
pub fn free(folder: &Path, name: &str, is_folder: bool) -> Result<PathBuf, String> {
    let (stem, ending) = pieces(name, is_folder);
    for number in 1..MOST_TRIES {
        let path = folder.join(if number == 1 { name.to_string() } else { format!("{} ({number}){ending}", short(stem, ending)) });
        match std::fs::symlink_metadata(&path) {
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(path),
            // Something is there that may not be looked at.
            Err(error) if error.kind() == ErrorKind::PermissionDenied => {}
            Err(error) => return Err(files::in_words(&error, &path)),
        }
    }
    Err(format!("There are too many files named “{name}” already."))
}

/// Leaves room for the number behind a very long name.
fn short<'a>(stem: &'a str, ending: &str) -> &'a str {
    let room = LONGEST.saturating_sub(ending.encode_utf16().count() + 10);
    let mut used = 0;
    for (at, letter) in stem.char_indices() {
        used += letter.len_utf16();
        if used > room {
            return &stem[..at];
        }
    }
    stem
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_good_names() {
        for good in ["a.stp", "Gärten", ".git", "a (2).stp", "com", "COMMON.txt", "console"] {
            assert_eq!(check(good), Ok(()), "{good}");
        }
        for bad in ["", "  ", ".", "..", "a/b"] {
            assert!(check(bad).is_err(), "{bad}");
        }
        assert!(check(&"x".repeat(256)).is_err());
        assert!(check(&"x".repeat(255)).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn knows_what_windows_forbids() {
        for bad in ["a?.stp", "a:b", "a\\b", "CON", "con.txt", "Com1", "LPT9.stp", "nul .txt", "a.", "a ", "a\tb"] {
            assert!(check(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn finds_free_names() {
        let folder = tempfile::tempdir().unwrap();
        let name_of = |name: &str, is_folder| free(folder.path(), name, is_folder).unwrap().file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(name_of("a.stp", false), "a.stp");
        std::fs::write(folder.path().join("a.stp"), "").unwrap();
        assert_eq!(name_of("a.stp", false), "a (2).stp");
        std::fs::write(folder.path().join("a (2).stp"), "").unwrap();
        assert_eq!(name_of("a.stp", false), "a (3).stp");
        std::fs::create_dir(folder.path().join("v1.2")).unwrap();
        assert_eq!(name_of("v1.2", true), "v1.2 (2)");
        std::fs::write(folder.path().join(".git"), "").unwrap();
        assert_eq!(name_of(".git", false), ".git (2)");
    }

    #[test]
    fn leaves_room_for_the_number() {
        assert_eq!(short(&"ä".repeat(251), ".stp").chars().count(), 241);
        assert_eq!(short("a", ".stp"), "a");
    }
}
