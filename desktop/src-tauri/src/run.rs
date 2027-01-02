//! The line for the address: it takes a place, or else a program that starts in the open folder.
//!
//! A program is only looked for where the system has its programs, never in the open folder: a file there could
//! pretend to be `git`. It gets its arguments as they are, without a shell in between.

use std::ffi::{OsStr, OsString};
use std::path::{Component, Path, PathBuf};

use serde::Serialize;

use crate::folders::{self, Entry};
use crate::{archive, beside, remote};

#[derive(Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Found {
    Place { entry: Entry },
    /// `name`: the word that was typed for it.
    Program { name: String },
}

/// What is meant by a typed text. Nothing is started.
#[tauri::command]
pub async fn look_up(folder: PathBuf, text: String, with_programs: bool) -> Result<Found, String> {
    beside(move || {
        match place(&folder, &text) {
            Ok(entry) => return Ok(Found::Place { entry }),
            Err(Some(problem)) => return Err(problem),
            Err(None) => {}
        }
        if !with_programs {
            return Err(format!("“{}” is not in this folder. Type the whole path of a folder or file.", text.trim()));
        }
        command(&text).map(|(name, _, _)| Found::Program { name })
    })
    .await?
}

/// Starts the program that is typed, in the open folder. Gives what the user should know about it.
#[tauri::command]
pub async fn run_in(folder: PathBuf, text: String) -> Result<Option<String>, String> {
    beside(move || {
        let (name, program, arguments) = command(&text)?;
        remote::refuse(&folder)?;
        if archive::split(&folder).is_some() {
            return Err("A program cannot start inside of an archive. Unpack it first.".into());
        }
        if !folder.is_absolute() || !folder.is_dir() {
            return Err(format!("“{}” is not there any more, or its drive is not connected.", folders::name_of(&folder)));
        }
        system::start(&folder, &name, &program, &arguments)
    })
    .await?
}

// ── Places ───────────────────────────────────────────────────────────────

/// Files that do something when they are opened. One that only has the name of a program is not offered in its place.
const RUNS: [&str; 19] =
    ["bat", "cmd", "com", "cpl", "exe", "hta", "js", "jse", "lnk", "msc", "msi", "pif", "ps1", "reg", "scr", "vbe", "vbs", "wsf", "wsh"];

/// The place that a text stands for. Without one: why not, or `None` if it does not look like a place at all.
fn place(folder: &Path, text: &str) -> Result<Entry, Option<String>> {
    let typed = text.trim();
    let inner = typed.trim_matches('"');
    let typed = if inner.contains('"') { typed } else { inner };
    if typed.is_empty() {
        return Err(None);
    }
    if remote::is_remote(Path::new(typed)) {
        return folders::entry(Path::new(typed)).map_err(Some);
    }
    if remote::is_remote(folder) && !Path::new(typed).is_absolute() {
        return folders::entry(Path::new(&format!("{}/{typed}", folder.display()))).map_err(Some);
    }
    let mut path = expanded(typed, &|name| std::env::var(name).ok(), std::env::home_dir().as_deref());
    // `C:` alone would be the folder that was used there last.
    if cfg!(windows) && path.len() == 2 && path.ends_with(':') {
        path.push('\\');
    }
    let path = Path::new(&path);
    if path.is_absolute() {
        return folders::entry(&tidied(path)).map_err(Some);
    }
    let below = tidied(&folder.join(path));
    match folders::entry(&below) {
        Ok(entry) if is_meant(&entry, &below, path) => Ok(entry),
        _ if is_word(OsStr::new(first_word(typed))) => Err(None),
        _ => Err(Some(format!("There is no “{typed}” here. Look at how it is written."))),
    }
}

/// Whether something in the open folder is meant, and not a program of the same name.
fn is_meant(entry: &Entry, below: &Path, typed: &Path) -> bool {
    // Windows leaves out a dot at the end: `code .` is not the folder `code`.
    let is_exact = below.file_name().is_none_or(|name| name.to_string_lossy().to_lowercase() == entry.name.to_lowercase());
    let ending = typed.extension().map(|ending| ending.to_string_lossy().to_lowercase());
    is_exact && (entry.is_folder || ending.is_some_and(|ending| !RUNS.contains(&ending.as_str())))
}

/// With `~` and with names such as `%TEMP%` in full. One that the system does not know stays as it is.
fn expanded(text: &str, value_of: &dyn Fn(&str) -> Option<String>, home: Option<&Path>) -> String {
    let (mut result, mut rest) = (String::new(), text);
    if let (Some(below), Some(home)) = (text.strip_prefix('~'), home) {
        if below.is_empty() || below.starts_with(std::path::is_separator) {
            result.push_str(&home.to_string_lossy());
            rest = below;
        }
    }
    while let Some(start) = rest.find('%') {
        result.push_str(&rest[..start]);
        let behind = &rest[start + 1..];
        let known = behind.find('%').filter(|end| *end > 0).and_then(|end| Some((value_of(&behind[..end])?, end)));
        rest = match known {
            Some((value, end)) => {
                result.push_str(&value);
                &behind[end + 1..]
            }
            None => {
                result.push('%');
                behind
            }
        };
    }
    result + rest
}

/// Without `.` and `..`.
fn tidied(path: &Path) -> PathBuf {
    let mut result = PathBuf::new();
    for piece in path.components() {
        match piece {
            Component::CurDir => {}
            Component::ParentDir => {
                result.pop();
            }
            other => result.push(other),
        }
    }
    result
}

// ── Programs ─────────────────────────────────────────────────────────────

fn first_word(text: &str) -> &str {
    text.split_whitespace().next().unwrap_or_default()
}

/// Whether it can be the name of a program: no path, neither a whole one nor one from the open folder.
fn is_word(word: &OsStr) -> bool {
    let text = word.to_string_lossy();
    !text.starts_with(['~', '%', '-']) && !text.contains(['/', '\\', ':']) && Path::new(word).file_name() == Some(word)
}

/// The name of a program as it was typed, where it is, and its arguments.
fn command(text: &str) -> Result<(String, PathBuf, Vec<OsString>), String> {
    let text = text.trim();
    if let Some(sign) = shell_sign(text) {
        return Err(format!("“{sign}” only works in a terminal. Here one program is started at a time. Put the text in quotes if it belongs to a name."));
    }
    let mut words = system::words(text).into_iter();
    let Some(first) = words.next().filter(|_| !text.is_empty()) else { return Err("Type a place or the name of a program.".into()) };
    let name = first.to_string_lossy().into_owned();
    let program = if is_word(&first) { system::find(&first) } else { None };
    let program = program.ok_or_else(|| format!("“{name}” is neither a place nor a program that this computer knows. Look at how it is written."))?;
    Ok((name, program, words.collect()))
}

/// What a shell would understand and this does not, if it is outside of quotes.
fn shell_sign(text: &str) -> Option<&'static str> {
    let mut is_quoted = false;
    for (at, letter) in text.char_indices() {
        let rest = &text[at..];
        match letter {
            '"' => is_quoted = !is_quoted,
            _ if is_quoted => {}
            '&' | '|' | '<' | '>' => return ["&&", "||", ">>", "&", "|", "<", ">"].into_iter().find(|sign| rest.starts_with(sign)),
            _ => {}
        }
    }
    None
}

/// The first file with one of these endings in the folders where programs are. `""` is for none.
fn find_in(folders: impl Iterator<Item = PathBuf>, word: &OsStr, endings: &[String], is_program: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    // One such as `.` or nothing at all would mean the folder that is open.
    folders.filter(|folder| folder.is_absolute()).find_map(|folder| {
        endings.iter().find_map(|ending| {
            let mut name = word.to_os_string();
            name.push(ending);
            Some(folder.join(name)).filter(|path| is_program(path))
        })
    })
}

#[cfg(windows)]
mod system {
    use std::ffi::{OsStr, OsString};
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use windows_sys::Win32::Foundation::{LocalFree, ERROR_ELEVATION_REQUIRED};
    use windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE;
    use windows_sys::Win32::UI::Shell::CommandLineToArgvW;
    use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
    use winreg::RegKey;

    /// What can be started as it is. Other kinds of files would need a program of their own.
    const STARTS: [&str; 4] = [".com", ".exe", ".bat", ".cmd"];
    /// Where programs say where they are.
    const KNOWN: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths";

    /// A text in its words, by the rules of Windows.
    pub fn words(text: &str) -> Vec<OsString> {
        // For nothing it would give this app.
        if text.trim().is_empty() {
            return Vec::new();
        }
        let wide: Vec<u16> = text.encode_utf16().chain([0]).collect();
        let mut count = 0;
        unsafe {
            let list = CommandLineToArgvW(wide.as_ptr(), &mut count);
            if list.is_null() {
                return Vec::new();
            }
            let words = (0..count.max(0) as usize).map(|at| {
                let word = *list.add(at);
                let length = (0..).take_while(|place| *word.add(*place) != 0).count();
                OsString::from_wide(std::slice::from_raw_parts(word, length))
            });
            let words = words.collect();
            LocalFree(list.cast());
            words
        }
    }

    /// The endings to try for a word, in the order in which the user wants them.
    pub(super) fn endings(word: &OsStr, wanted: Option<&str>) -> Vec<String> {
        let wanted = wanted.unwrap_or_default().split(';').map(|ending| ending.trim().to_lowercase());
        let mut all: Vec<String> = wanted.filter(|ending| STARTS.contains(&ending.as_str())).collect();
        if all.is_empty() {
            all = STARTS.map(String::from).to_vec();
        }
        let typed = word.to_string_lossy().to_lowercase();
        if STARTS.iter().any(|ending| typed.ends_with(ending)) {
            all.insert(0, String::new());
        }
        all
    }

    /// Also programs of the store, which are there as links that cannot be followed.
    fn is_program(path: &Path) -> bool {
        std::fs::symlink_metadata(path).is_ok_and(|about| !about.is_dir())
    }

    pub fn find(word: &OsStr) -> Option<PathBuf> {
        let folders = std::env::var_os("PATH").unwrap_or_default();
        let endings = endings(word, std::env::var("PATHEXT").ok().as_deref());
        super::find_in(std::env::split_paths(&folders), word, &endings, &is_program).or_else(|| known(word))
    }

    fn known(word: &OsStr) -> Option<PathBuf> {
        let name = word.to_string_lossy();
        let name = if name.to_lowercase().ends_with(".exe") { name.into_owned() } else { format!("{name}.exe") };
        [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE].into_iter().find_map(|root| {
            let path: String = RegKey::predef(root).open_subkey(format!(r"{KNOWN}\{name}")).ok()?.get_value("").ok()?;
            let path = PathBuf::from(super::expanded(path.trim().trim_matches('"'), &|name| std::env::var(name).ok(), None));
            let starts = path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("exe"));
            (starts && path.is_absolute() && is_program(&path)).then_some(path)
        })
    }

    /// How a program is started: in which folder, with which arguments, and what the user should know.
    #[derive(Debug, PartialEq)]
    pub(super) struct Way {
        pub folder: PathBuf,
        pub arguments: Vec<OsString>,
        pub note: Option<String>,
    }

    fn is_batch(program: &Path) -> bool {
        program.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("cmd") || ending.eq_ignore_ascii_case("bat"))
    }

    /// The command prompt, and the files that it runs, cannot be in `\\server\share`: they would be in the folder of Windows.
    pub(super) fn way(folder: &Path, name: &str, program: &Path, arguments: &[OsString], home: &Path) -> Way {
        let is_prompt = program.file_name().is_some_and(|name| name.eq_ignore_ascii_case("cmd.exe"));
        let is_network = folder.as_os_str().encode_wide().take(2).eq([u16::from(b'\\'); 2]);
        if !is_network || !(is_prompt || is_batch(program)) {
            return Way { folder: folder.to_path_buf(), arguments: arguments.to_vec(), note: None };
        }
        // `code .` means the folder that is open.
        let has_dot = arguments.iter().any(|argument| argument == ".");
        let arguments = arguments.iter().map(|argument| if argument == "." { folder.as_os_str().to_os_string() } else { argument.clone() });
        let note = format!("“{name}” cannot be in a network folder, so it started in your own folder.");
        Way { folder: home.to_path_buf(), arguments: arguments.collect(), note: (!has_dot).then_some(note) }
    }

    pub fn start(folder: &Path, name: &str, program: &Path, arguments: &[OsString]) -> Result<Option<String>, String> {
        let home = std::env::home_dir().filter(|home| home.is_dir()).unwrap_or_else(std::env::temp_dir);
        let way = way(folder, name, program, arguments, &home);
        let mut command = Command::new(program);
        command.args(&way.arguments).current_dir(&way.folder).creation_flags(CREATE_NEW_CONSOLE);
        if is_batch(program) {
            // What such a file starts is not looked for in the open folder either.
            command.env("NoDefaultCurrentDirectoryInExePath", "1");
        }
        match command.spawn() {
            Ok(_) => Ok(way.note),
            Err(error) if error.raw_os_error() == Some(ERROR_ELEVATION_REQUIRED as i32) => {
                Err(format!("“{name}” needs the rights of an administrator, which UniView does not give. Start it from the Start menu."))
            }
            Err(error) if error.kind() == std::io::ErrorKind::InvalidInput => Err(format!("“{name}” cannot be given this text safely. Open a terminal and type it there.")),
            Err(error) => Err(format!("“{name}” could not be started: {error}")),
        }
    }
}

#[cfg(not(windows))]
mod system {
    use std::ffi::{OsStr, OsString};
    use std::os::unix::fs::PermissionsExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    /// An app that is started from the Finder is only told of the first few of these.
    const ALSO: [&str; 6] = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin", "/usr/sbin", "/sbin"];
    const APPS: [&str; 3] = ["/Applications", "/System/Applications", "/System/Applications/Utilities"];

    pub fn words(text: &str) -> Vec<OsString> {
        super::quoted_words(text).into_iter().map(OsString::from).collect()
    }

    fn is_program(path: &Path) -> bool {
        std::fs::metadata(path).is_ok_and(|about| about.is_file() && about.permissions().mode() & 0o111 != 0)
    }

    pub fn find(word: &OsStr) -> Option<PathBuf> {
        let folders = std::env::var_os("PATH").unwrap_or_default();
        let all = std::env::split_paths(&folders).chain(ALSO.iter().map(PathBuf::from));
        super::find_in(all, word, &[String::new()], &is_program).or_else(|| app(word))
    }

    fn app(word: &OsStr) -> Option<PathBuf> {
        let mut name = word.to_os_string();
        name.push(".app");
        let own = std::env::home_dir().map(|home| home.join("Applications"));
        own.into_iter().chain(APPS.iter().map(PathBuf::from)).map(|folder| folder.join(&name)).find(|path| path.is_dir())
    }

    /// The words come as arguments and are quoted there, so nothing in them is read as a command.
    const IN_TERMINAL: [&str; 10] = [
        "on run argv",
        "set wanted to \"cd \" & quoted form of (item 1 of argv) & \" &&\"",
        "repeat with place from 2 to count of argv",
        "set wanted to wanted & \" \" & quoted form of (item place of argv)",
        "end repeat",
        "tell application \"Terminal\"",
        "activate",
        "do script wanted",
        "end tell",
        "end run",
    ];

    pub fn start(folder: &Path, name: &str, program: &Path, arguments: &[OsString]) -> Result<Option<String>, String> {
        let is_app = program.is_dir();
        let mut command;
        if is_app {
            command = Command::new("/usr/bin/open");
            command.arg("-a").arg(program).args(arguments);
        } else if program == Path::new("/usr/bin/open") {
            command = Command::new(program);
            command.args(arguments);
        } else {
            command = Command::new("/usr/bin/osascript");
            for line in IN_TERMINAL {
                command.arg("-e").arg(line);
            }
            // What begins with a dash belongs to the program and not to the script.
            command.arg("--").arg(folder).arg(program).args(arguments);
        }
        match command.current_dir(folder).output() {
            Ok(output) if output.status.success() => Ok(None),
            _ if is_app || program == Path::new("/usr/bin/open") => Err(format!("“{name}” could not be started.")),
            _ => Err(format!("“{name}” could not be started. Allow UniView to use the Terminal in System Settings, Privacy & Security, Automation.")),
        }
    }
}

/// A text in its words, as the shells of a Mac take quotes and backslashes.
#[cfg(any(not(windows), test))]
fn quoted_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut letters = text.chars();
    while let Some(letter) = letters.next() {
        match (quote, letter) {
            (Some(open), _) if letter == open => quote = None,
            (None, '"' | '\'') => {
                quote = Some(letter);
                word.get_or_insert_default();
            }
            (None | Some('"'), '\\') => word.get_or_insert_default().extend(letters.next()),
            (None, _) if letter.is_whitespace() => words.extend(word.take()),
            _ => word.get_or_insert_default().push(letter),
        }
    }
    words.extend(word);
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn place_of(folder: &Path, text: &str) -> Result<String, Option<String>> {
        place(folder, text).map(|entry| entry.name)
    }

    #[test]
    fn takes_places_first() {
        let root = tempfile::tempdir().unwrap();
        let open = root.path().join("open");
        for folder in ["open/code", "open/notepad a", "other"] {
            std::fs::create_dir_all(root.path().join(folder)).unwrap();
        }
        for file in ["a.txt", "git.exe", "git", "b.cmd", "two words.stp"] {
            std::fs::write(open.join(file), "").unwrap();
        }
        let whole = root.path().join("other").to_string_lossy().into_owned();
        for (text, expected) in [
            (whole.as_str(), "other"),
            (&format!("  \"{whole}\" "), "other"),
            ("code", "code"),
            ("./code", "code"),
            ("..", root.path().file_name().unwrap().to_str().unwrap()),
            ("../other", "other"),
            (".", "open"),
            ("a.txt", "a.txt"),
            ("two words.stp", "two words.stp"),
            ("notepad a", "notepad a"),
        ] {
            assert_eq!(place_of(&open, text), Ok(expected.to_string()), "{text}");
        }
        // These can be programs: a file with the same name is not offered in their place.
        for text in ["git", "git.exe", "b.cmd", "code .", "git gui", "cmd", "", " ", "\"\"", "notepad \"a b.txt\""] {
            assert_eq!(place_of(&open, text), Err(None), "{text}");
        }
        // And these only places.
        for text in ["./gone", "code/gone", "~gone", "../gone x"] {
            assert!(matches!(place_of(&open, text), Err(Some(_))), "{text}");
        }
        assert!(place_of(&open, &root.path().join("gone").to_string_lossy()).unwrap_err().unwrap().contains("“gone”"));
    }

    #[test]
    fn knows_names_for_places() {
        let value_of = |name: &str| (name == "TEMP").then(|| "T:\\temp".to_string());
        let home = Path::new("/home/a");
        for (text, expected) in [
            ("%TEMP%\\a", "T:\\temp\\a"),
            ("a%TEMP%%TEMP%", "aT:\\tempT:\\temp"),
            ("%NONE%\\%TEMP%", "%NONE%\\T:\\temp"),
            ("100% of %TEMP%", "100% of T:\\temp"),
            ("%%", "%%"),
            ("~", "/home/a"),
            ("~/b", "/home/a/b"),
            ("~b", "~b"),
            ("a~", "a~"),
        ] {
            assert_eq!(expanded(text, &value_of, Some(home)), expected, "{text}");
        }
        assert_eq!(expanded("~", &value_of, None), "~");
    }

    #[test]
    fn refuses_what_only_a_shell_does() {
        for (text, sign) in [("a && b", "&&"), ("a | b", "|"), ("a > b", ">"), ("a >> b", ">>"), ("a & b", "&"), ("a < b", "<"), ("a \"b\" || c", "||")] {
            assert_eq!(shell_sign(text), Some(sign), "{text}");
            assert!(command(text).unwrap_err().contains(&format!("“{sign}”")));
        }
        for text in ["git log", "chrome \"https://a.b/?c=1&d=2\"", "code ."] {
            assert_eq!(shell_sign(text), None, "{text}");
        }
    }

    #[test]
    fn looks_for_programs_only_where_they_are() {
        let root = tempfile::tempdir().unwrap();
        let [first, second] = ["first", "second"].map(|name| root.path().join(name));
        for folder in [&first, &second] {
            std::fs::create_dir(folder).unwrap();
        }
        std::fs::write(first.join("git.cmd"), "").unwrap();
        std::fs::write(second.join("git.exe"), "").unwrap();
        std::fs::create_dir(first.join("code.exe")).unwrap();
        let find = |folders: &[PathBuf], word: &str| find_in(folders.iter().cloned(), OsStr::new(word), &[".exe".into(), ".cmd".into()], &|path| path.is_file());
        let both = [first.clone(), second.clone()];
        assert_eq!(find(&both, "git"), Some(first.join("git.cmd")));
        assert_eq!(find(&both[1..], "git"), Some(second.join("git.exe")));
        assert_eq!(find(&both, "code"), None);
        // The tests run in the folder of the app, where this file is.
        assert!(Path::new("Cargo.toml").is_file());
        let here = ["", ".", "src/.."].map(PathBuf::from);
        assert_eq!(find_in(here.into_iter(), OsStr::new("Cargo"), &[".toml".into()], &|path| path.is_file()), None);
    }

    #[test]
    fn knows_a_word_from_a_path() {
        for word in ["cmd", "git", "notepad++", "7z", "cmd.exe"] {
            assert!(is_word(OsStr::new(word)), "{word}");
        }
        for path in ["", ".", "..", "./git", "a/b", "C:\\a.exe", "C:a", "\\\\server\\a", "~", "%TEMP%", "-a"] {
            assert!(!is_word(OsStr::new(path)), "{path}");
        }
        assert!(command("").is_err() && command("  ").is_err() && command("./git").is_err());
        assert!(command("no-such-program-anywhere x").unwrap_err().contains("“no-such-program-anywhere”"));
    }

    #[test]
    fn splits_as_a_mac_does() {
        for (text, expected) in [
            ("code .", &["code", "."][..]),
            ("open  'a b' \"c \\\" d\" e\\ f", &["open", "a b", "c \" d", "e f"]),
            ("a '' b", &["a", "", "b"]),
            ("a'b'\"c\"", &["abc"]),
            ("'open", &["open"]),
            ("  ", &[]),
        ] {
            assert_eq!(quoted_words(text), expected, "{text}");
        }
    }

    #[test]
    fn goes_to_the_page_as_it_expects() {
        let text = serde_json::to_string(&Found::Program { name: "code".into() }).unwrap();
        assert_eq!(text, r#"{"kind":"program","name":"code"}"#);
        let root = tempfile::tempdir().unwrap();
        let text = serde_json::to_string(&Found::Place { entry: folders::entry(root.path()).unwrap() }).unwrap();
        assert!(text.starts_with(r#"{"kind":"place","entry":{"name":"#) && text.contains(r#""isFolder":true"#));
    }

    #[cfg(windows)]
    mod on_windows {
        use super::super::system::{endings, way, words};
        use super::*;

        #[test]
        fn splits_as_windows_does() {
            for (text, expected) in [
                ("notepad a.txt", &["notepad", "a.txt"][..]),
                ("notepad \"a b.txt\" c", &["notepad", "a b.txt", "c"]),
                ("x \"a\\\"b\" \\\\server\\share", &["x", "a\"b", "\\\\server\\share"]),
                ("git", &["git"]),
                ("", &[]),
            ] {
                assert_eq!(words(text), expected.iter().map(OsString::from).collect::<Vec<_>>(), "{text}");
            }
        }

        #[test]
        fn tries_the_endings_of_programs() {
            assert_eq!(endings(OsStr::new("git"), Some(".COM;.EXE;.BAT;.CMD;.VBS;.JS")), [".com", ".exe", ".bat", ".cmd"]);
            assert_eq!(endings(OsStr::new("git"), Some(".CMD;.EXE")), [".cmd", ".exe"]);
            assert_eq!(endings(OsStr::new("git.EXE"), Some(".EXE")), ["", ".exe"]);
            assert_eq!(endings(OsStr::new("a.txt"), None), [".com", ".exe", ".bat", ".cmd"]);
        }

        #[test]
        fn finds_what_every_windows_has() {
            let (name, program, arguments) = command("cmd /k \"echo a & echo b\"").unwrap();
            assert_eq!(name, "cmd");
            assert!(program.is_absolute() && program.to_string_lossy().to_lowercase().ends_with("\\cmd.exe"));
            assert_eq!(arguments, ["/k", "echo a & echo b"]);
        }

        #[test]
        fn keeps_the_prompt_out_of_network_folders() {
            let (share, home) = (Path::new("\\\\server\\share\\a"), Path::new("C:\\Users\\me"));
            let way_of = |folder: &Path, program: &str, argument: &str| way(folder, "it", Path::new(program), &[argument.into()], home);
            let as_it_is = |folder: &Path, argument: &str| Way { folder: folder.into(), arguments: vec![argument.into()], note: None };
            assert_eq!(way_of(Path::new("C:\\a"), "C:\\w\\cmd.exe", "/k"), as_it_is(Path::new("C:\\a"), "/k"));
            assert_eq!(way_of(share, "C:\\w\\powershell.exe", "."), as_it_is(share, "."));
            assert_eq!(way_of(share, "C:\\w\\code.cmd", "."), as_it_is(home, "\\\\server\\share\\a"));
            let prompt = way_of(share, "C:\\w\\CMD.EXE", "/k");
            assert_eq!((prompt.folder.as_path(), prompt.note.is_some()), (home, true));
        }

        #[test]
        fn takes_a_drive_and_a_root() {
            let folder = std::env::temp_dir();
            let drive = folder.to_string_lossy()[..2].to_string();
            for text in [drive.clone(), format!("{drive}\\"), "\\".into()] {
                assert!(place(&folder, &text).is_ok_and(|entry| entry.path == Path::new(&format!("{drive}\\"))), "{text}");
            }
            assert!(matches!(place(&folder, "C:no"), Err(Some(_))));
        }

        use super::super::system::Way;
    }
}
