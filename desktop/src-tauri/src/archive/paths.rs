//! Names of archives, and names of what is in them. Nobody knows who made an archive, so no name in it is trusted.

use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Zip,
    SevenZ,
    Tar,
    TarGz,
}

const ENDINGS: [(&str, Kind); 5] = [(".zip", Kind::Zip), (".7z", Kind::SevenZ), (".tar.gz", Kind::TarGz), (".tgz", Kind::TarGz), (".tar", Kind::Tar)];

impl Kind {
    /// As people call such a file.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Zip => "ZIP",
            Kind::SevenZ => "7z",
            Kind::Tar => "TAR",
            Kind::TarGz => "TAR.GZ",
        }
    }
}

/// The kind of an archive and the length of its ending, by its name. A name that is only an ending is none.
fn ending_of(name: &str) -> Option<(Kind, usize)> {
    ENDINGS.iter().find_map(|(ending, kind)| {
        let start = name.len().checked_sub(ending.len()).filter(|start| *start > 0)?;
        name.get(start..)?.eq_ignore_ascii_case(ending).then_some((*kind, ending.len()))
    })
}

pub fn kind_of(name: &str) -> Option<Kind> {
    ending_of(name).map(|(kind, _)| kind)
}

/// A name without its ending, of which `.tar.gz` is a single one.
pub fn stem(name: &str) -> &str {
    if let Some((_, length)) = ending_of(name) {
        return &name[..name.len() - length];
    }
    match name.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem,
        _ => name,
    }
}

/// A name from an archive with `/` between its pieces and none at its end. `None` if it leads out of the folder it is unpacked to.
pub fn clean(name: &str) -> Option<String> {
    if name.starts_with(['/', '\\']) || name.contains('\0') {
        return None;
    }
    let mut path = String::with_capacity(name.len() + 1);
    for piece in name.split(['/', '\\']) {
        match piece {
            "" | "." => continue,
            ".." => return None,
            _ => {}
        }
        if path.is_empty() {
            if matches!(piece.as_bytes(), [letter, b':', ..] if letter.is_ascii_alphabetic()) {
                return None;
            }
        } else {
            path.push('/');
        }
        path.push_str(piece);
    }
    (!path.is_empty()).then_some(path)
}

/// The name of a file or folder on the disk. Windows forbids some that other systems have, and reads `.. ` as `..`.
pub fn file_name(piece: &str, is_windows: bool) -> String {
    if !is_windows {
        return piece.to_owned();
    }
    let mut name: String = piece.chars().map(|letter| if letter < ' ' || "<>:\"|?*".contains(letter) { '_' } else { letter }).collect();
    if name.ends_with(['.', ' ']) {
        name.pop();
        name.push('_');
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let is_port = matches!(stem.as_bytes(), [b'C', b'O', b'M', b'1'..=b'9'] | [b'L', b'P', b'T', b'1'..=b'9']);
    if is_port || matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") {
        name.insert(0, '_');
    }
    name
}

/// `a.stp` becomes `a (2).stp`.
pub fn numbered(name: &str, number: u32) -> String {
    let stem = stem(name);
    format!("{stem} ({number}){}", &name[stem.len()..])
}

/// Makes a file and never takes the place of another one.
pub fn new_file(path: &Path) -> io::Result<(PathBuf, File)> {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let others = (2..1000).map(|number| path.with_file_name(numbered(&name, number)));
    for path in std::iter::once(path.to_path_buf()).chain(others) {
        match File::create_new(&path) {
            Ok(file) => return Ok((path, file)),
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(ErrorKind::AlreadyExists.into())
}

/// As the system leaves them out of folders.
pub fn is_hidden(name: &str) -> bool {
    name.starts_with('.') || name.starts_with("~$") || name == "__MACOSX"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_archives_by_their_names() {
        let names = [
            ("a.zip", Kind::Zip),
            ("A.ZIP", Kind::Zip),
            ("a.7z", Kind::SevenZ),
            ("a.tar", Kind::Tar),
            ("a.b.Tar.Gz", Kind::TarGz),
            ("ä.tgz", Kind::TarGz),
        ];
        for (name, kind) in names {
            assert_eq!(kind_of(name), Some(kind), "{name}");
        }
        for name in ["a.gz", "a.zip.part", "zip", ".zip", ".7z", "a.rar", "a.targz", "", "ä"] {
            assert_eq!(kind_of(name), None, "{name}");
        }
    }

    #[test]
    fn names_that_lead_out_are_not_taken() {
        assert_eq!(clean("a/b.txt").as_deref(), Some("a/b.txt"));
        assert_eq!(clean(".\\a\\\\b\\").as_deref(), Some("a/b"));
        for name in ["../a", "a/../../b", "a\\..\\b", "/etc/a", "\\\\server\\share\\a", "\\a", "C:\\a", "c:a", "a\0b", "", "./", "/"] {
            assert_eq!(clean(name), None, "{name:?}");
        }
    }

    #[test]
    fn names_are_made_good_for_windows() {
        for (name, good) in [
            ("a.txt", "a.txt"),
            (".. ", ".._"),
            ("...", ".._"),
            ("a:b?.txt", "a_b_.txt"),
            ("nul.txt", "_nul.txt"),
            ("COM1", "_COM1"),
            ("common", "common"),
            ("a.", "a_"),
        ] {
            assert_eq!(file_name(name, true), good);
            assert_eq!(file_name(name, false), name);
        }
    }

    #[test]
    fn a_number_stands_before_the_ending() {
        for (name, other) in
            [("a.stp", "a (2).stp"), ("sub", "sub (2)"), (".git", ".git (2)"), ("a.tar.gz", "a (2).tar.gz"), ("v1.2.tgz", "v1.2 (2).tgz")]
        {
            assert_eq!(numbered(name, 2), other);
        }
    }
}
