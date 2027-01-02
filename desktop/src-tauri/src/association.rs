//! "Open with UniView" in the Explorer. On macOS the system reads it from the app itself.
//!
//! The app only adds itself to the programs that Windows offers for a file.
//! It never becomes the usual program for a type of files: that is up to the
//! user, in the settings of Windows.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum State {
    #[cfg(windows)]
    On,
    #[cfg(windows)]
    Off,
    /// The system does it, and there is nothing to switch.
    #[cfg(not(windows))]
    BySystem,
}

/// For the installer and the uninstaller, which start the app for this: `Some` when that was all to do.
pub fn from_installer(word: Option<&str>) -> Option<bool> {
    match word {
        Some("--register") => {
            follow();
            Some(set(true).is_ok())
        }
        // After an update, which can know more kinds of files.
        #[cfg(windows)]
        Some("--register-again") => {
            follow();
            Some(matches!(state(), State::Off) || set(true).is_ok())
        }
        Some("--unregister") => {
            // All of them, also when one fails.
            let done = [set(false), crate::win_e::set(false), crate::login::set(false)];
            Some(done.iter().all(Result::is_ok))
        }
        _ => None,
    }
}

/// What the user turned on goes on with the app where it is installed now.
fn follow() {
    crate::win_e::follow();
    crate::login::follow();
}

#[cfg(windows)]
pub use windows::{set, state, SETTINGS};

#[cfg(not(windows))]
pub const SETTINGS: Option<&str> = None;

#[cfg(not(windows))]
pub fn state() -> State {
    State::BySystem
}

#[cfg(not(windows))]
pub fn set(_is_on: bool) -> Result<(), String> {
    Ok(())
}

#[cfg(windows)]
mod windows {
    use super::State;
    use std::io;
    use std::path::Path;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
    use winreg::RegKey;

    /// All that UniView opens, one a line. A test of the page keeps it the same as the viewer's own list.
    const EXTENSIONS: &str = include_str!("../extensions.txt");
    /// The name of our kind of file.
    const KIND: &str = "UniView.File";
    const CLASSES: &str = r"Software\Classes";
    const ABOUT: &str = r"Software\UniView";
    const REGISTERED: &str = r"Software\RegisteredApplications";
    pub const SETTINGS: Option<&str> = Some("ms-settings:defaultapps?registeredAppUser=UniView");

    fn own_path() -> io::Result<String> {
        Ok(std::env::current_exe()?.to_string_lossy().into_owned())
    }

    fn command(program: &str) -> String {
        format!("\"{program}\" \"%1\"")
    }

    pub fn state() -> State {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let known: io::Result<String> = user.open_subkey(format!(r"{CLASSES}\{KIND}\shell\open\command")).and_then(|key| key.get_value(""));
        match (known, own_path()) {
            (Ok(known), Ok(own)) if known == command(&own) => State::On,
            _ => State::Off,
        }
    }

    pub fn set(is_on: bool) -> Result<(), String> {
        let user = RegKey::predef(HKEY_CURRENT_USER);
        let done = if is_on { own_path().and_then(|own| add(&user, &own)) } else { remove(&user) };
        // The Explorer looks again at what it knows of files.
        unsafe {
            use windows_sys::Win32::UI::Shell::{SHChangeNotify, SHCNE_ASSOCCHANGED, SHCNF_IDLIST};
            SHChangeNotify(SHCNE_ASSOCCHANGED as i32, SHCNF_IDLIST, std::ptr::null(), std::ptr::null());
        }
        done.map_err(|error| format!("Windows did not take the change: {error}"))
    }

    fn extensions() -> impl Iterator<Item = &'static str> {
        EXTENSIONS.lines().map(str::trim).filter(|line| line.starts_with('.'))
    }

    fn gone(result: io::Result<()>) -> io::Result<()> {
        match result {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    fn add(user: &RegKey, own: &str) -> io::Result<()> {
        let create = |path: &str| user.create_subkey(path).map(|(key, _)| key);
        // Without a name: the Explorer shows it as the type of a file that no other program is there for, and
        // makes one of the ending instead, such as "STP File". Up to version 2.4.8 there was one.
        gone(create(&format!(r"{CLASSES}\{KIND}"))?.delete_value(""))?;
        create(&format!(r"{CLASSES}\{KIND}\DefaultIcon"))?.set_value("", &format!("\"{own}\",0"))?;
        create(&format!(r"{CLASSES}\{KIND}\shell\open\command"))?.set_value("", &command(own))?;
        let name = Path::new(own).file_name().unwrap_or_default().to_string_lossy().into_owned();
        let program = format!(r"{CLASSES}\Applications\{name}");
        create(&program)?.set_value("FriendlyAppName", &"UniView")?;
        create(&format!(r"{program}\shell\open\command"))?.set_value("", &command(own))?;
        let supported = create(&format!(r"{program}\SupportedTypes"))?;
        let abilities = create(&format!(r"{ABOUT}\Capabilities"))?;
        abilities.set_value("ApplicationName", &"UniView")?;
        abilities.set_value("ApplicationDescription", &"See CAD models, drawings and documents")?;
        let types = create(&format!(r"{ABOUT}\Capabilities\FileAssociations"))?;
        for extension in extensions() {
            supported.set_value(extension, &"")?;
            types.set_value(extension, &KIND)?;
            create(&format!(r"{CLASSES}\{extension}\OpenWithProgids"))?.set_value(KIND, &"")?;
        }
        create(REGISTERED)?.set_value("UniView", &format!(r"{ABOUT}\Capabilities"))
    }

    fn remove(user: &RegKey) -> io::Result<()> {
        for extension in extensions() {
            // The key can also hold what other programs have put there.
            let own = format!(r"{CLASSES}\{extension}");
            let list = format!(r"{own}\OpenWithProgids");
            if let Ok(key) = user.open_subkey_with_flags(&list, KEY_READ | KEY_WRITE) {
                gone(key.delete_value(KIND))?;
            }
            // What was only made for this goes too.
            for path in [&list, &own] {
                if user.open_subkey(path).is_ok_and(|key| key.enum_values().next().is_none() && key.enum_keys().next().is_none()) {
                    gone(user.delete_subkey(path))?;
                }
            }
        }
        if let Ok(key) = user.open_subkey_with_flags(REGISTERED, KEY_WRITE) {
            gone(key.delete_value("UniView"))?;
        }
        gone(user.delete_subkey_all(ABOUT))?;
        gone(user.delete_subkey_all(format!(r"{CLASSES}\{KIND}")))?;
        let name = Path::new(&own_path()?).file_name().unwrap_or_default().to_string_lossy().into_owned();
        gone(user.delete_subkey_all(format!(r"{CLASSES}\Applications\{name}")))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn adds_and_removes_only_its_own() {
            let user = RegKey::predef(HKEY_CURRENT_USER);
            let place = r"Software\UniView-test";
            let (root, _) = user.create_subkey(place).unwrap();
            let own = own_path().unwrap();
            let (other, _) = root.create_subkey(format!(r"{CLASSES}\.stp\OpenWithProgids")).unwrap();
            other.set_value("Other.Program", &"").unwrap();
            root.create_subkey(format!(r"{CLASSES}\{KIND}")).unwrap().0.set_value("", &"UniView file").unwrap();
            add(&root, &own).unwrap();
            let read = |path: &str, name: &str| -> io::Result<String> { root.open_subkey(path)?.get_value(name) };
            assert_eq!(read(&format!(r"{CLASSES}\{KIND}\shell\open\command"), "").unwrap(), format!("\"{own}\" \"%1\""));
            assert!(read(&format!(r"{CLASSES}\.idw\OpenWithProgids"), KIND).is_ok());
            // The type of a file is not the program: Windows names it by its ending.
            assert!(read(&format!(r"{CLASSES}\{KIND}"), "").is_err());
            // The usual program of a type is not touched.
            assert!(read(&format!(r"{CLASSES}\.pdf"), "").is_err());
            remove(&root).unwrap();
            assert!(read(&format!(r"{CLASSES}\.stp\OpenWithProgids"), KIND).is_err());
            assert!(read(&format!(r"{CLASSES}\.stp\OpenWithProgids"), "Other.Program").is_ok());
            assert!(root.open_subkey(ABOUT).is_err());
            assert!(root.open_subkey(format!(r"{CLASSES}\.pdf")).is_err());
            remove(&root).unwrap();
            user.delete_subkey_all(place).unwrap();
        }
    }
}
