//! UniView starts with the computer, without a window. On Windows that is a line in the registry of the user, as
//! the Task Manager lists it; on macOS a file that the system reads when the user logs in.

/// Only the word that the app is started with then.
pub const BACKGROUND: &str = "--background";

/// What the system really does, also when it was changed there.
pub fn state() -> bool {
    system::state()
}

pub fn set(is_on: bool) -> Result<(), String> {
    system::set(is_on).map_err(|error| format!("The start of the computer could not be changed: {error}"))
}

/// The app was installed into another folder: one that started with the computer does so from there.
pub fn follow() {
    #[cfg(windows)]
    system::follow();
}

#[cfg(windows)]
mod system {
    use std::io;

    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
    use winreg::RegKey;

    const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    /// Where the Task Manager notes what the user switched off there.
    const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    const NAME: &str = "UniView";

    fn user() -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER)
    }

    fn own_command() -> io::Result<String> {
        Ok(format!("\"{}\" {}", std::env::current_exe()?.to_string_lossy(), super::BACKGROUND))
    }

    pub fn state() -> bool {
        own_command().is_ok_and(|own| is_on(&user(), &own))
    }

    pub fn set(is_on: bool) -> io::Result<()> {
        if is_on {
            add(&user(), &own_command()?)
        } else {
            remove(&user())
        }
    }

    pub fn follow() {
        let known: io::Result<String> = user().open_subkey(RUN).and_then(|key| key.get_value(NAME));
        if let (Ok(known), Ok(own)) = (known, own_command()) {
            if known.to_lowercase().ends_with("\\uniview.exe\" --background") && known != own {
                // Whether it was switched off stays as it is.
                let _ = user().create_subkey(RUN).and_then(|(key, _)| key.set_value(NAME, &own));
            }
        }
    }

    fn is_on(root: &RegKey, own: &str) -> bool {
        let known: io::Result<String> = root.open_subkey(RUN).and_then(|key| key.get_value(NAME));
        let approved = root.open_subkey(APPROVED).and_then(|key| key.get_raw_value(NAME));
        // An odd number there says no.
        let is_refused = approved.is_ok_and(|value| value.bytes.first().is_some_and(|first| first % 2 == 1));
        known.is_ok_and(|known| known.eq_ignore_ascii_case(own)) && !is_refused
    }

    fn forget(root: &RegKey, path: &str) -> io::Result<()> {
        let result = root.open_subkey_with_flags(path, KEY_READ | KEY_WRITE).and_then(|key| key.delete_value(NAME));
        match result {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn add(root: &RegKey, own: &str) -> io::Result<()> {
        root.create_subkey(RUN)?.0.set_value(NAME, &own)?;
        forget(root, APPROVED)
    }

    fn remove(root: &RegKey) -> io::Result<()> {
        forget(root, RUN)?;
        forget(root, APPROVED)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use winreg::enums::RegType;
        use winreg::RegValue;

        #[test]
        fn starts_with_windows_until_it_is_told_otherwise() {
            let path = format!(r"Software\UniViewTest-{:016x}", getrandom::u64().unwrap());
            let (root, _) = user().create_subkey(&path).unwrap();
            let own = "\"C:\\a b\\uniview.exe\" --background";
            remove(&root).unwrap();
            assert!(!is_on(&root, own));
            add(&root, own).unwrap();
            root.create_subkey(RUN).unwrap().0.set_value("Other", &"other.exe").unwrap();
            assert!(is_on(&root, own) && !is_on(&root, "\"D:\\uniview.exe\" --background"));
            // Switched off in the Task Manager.
            let (approved, _) = root.create_subkey(APPROVED).unwrap();
            approved.set_raw_value(NAME, &RegValue { bytes: vec![3, 0, 0, 0], vtype: RegType::REG_BINARY }).unwrap();
            assert!(!is_on(&root, own));
            add(&root, own).unwrap();
            assert!(is_on(&root, own));
            remove(&root).unwrap();
            assert!(!is_on(&root, own));
            assert!(root.open_subkey(RUN).unwrap().get_value::<String, _>("Other").is_ok());
            user().delete_subkey_all(&path).unwrap();
        }
    }
}

#[cfg(not(windows))]
mod system {
    use std::path::{Path, PathBuf};
    use std::{fs, io};

    const NAME: &str = "io.github.manu14357.uniview.login";

    fn file() -> io::Result<PathBuf> {
        let home = std::env::home_dir().ok_or_else(|| io::Error::other("the folder of the user is not known"))?;
        Ok(home.join("Library/LaunchAgents").join(format!("{NAME}.plist")))
    }

    fn content(program: &Path) -> String {
        let program = program.to_string_lossy().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
        let word = super::BACKGROUND;
        format!(
            r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key>
  <string>{NAME}</string>
  <key>ProgramArguments</key>
  <array>
    <string>{program}</string>
    <string>{word}</string>
  </array>
  <key>RunAtLoad</key>
  <true/>
  <key>ProcessType</key>
  <string>Interactive</string>
</dict>
</plist>
"#
        )
    }

    pub fn state() -> bool {
        let Ok(own) = std::env::current_exe() else { return false };
        file().and_then(fs::read_to_string).is_ok_and(|known| known == content(&own))
    }

    pub fn set(is_on: bool) -> io::Result<()> {
        let file = file()?;
        if is_on {
            if let Some(folder) = file.parent() {
                fs::create_dir_all(folder)?;
            }
            return fs::write(&file, content(&std::env::current_exe()?));
        }
        match fs::remove_file(&file) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn names_the_program_as_it_is() {
            let text = content(Path::new("/Applications/A & B.app/Contents/MacOS/uniview"));
            assert!(text.contains("<string>/Applications/A &amp; B.app/Contents/MacOS/uniview</string>") && text.contains("<string>--background</string>"));
        }
    }
}
