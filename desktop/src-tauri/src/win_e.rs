//! Win+E opens UniView. Windows looks up what these keys start below a class of its own, and there the user's part
//! of the registry comes before that of the computer. Only the command for these keys is written: the usual program
//! for folders stays what it is. What another program had there before is kept, and comes back when this is turned off.

/// Whether Win+E opens this program. `None` where there are no such keys.
pub fn state() -> Option<bool> {
    #[cfg(windows)]
    return Some(windows::is_on(&windows::user(), &windows::own_command().unwrap_or_default()));
    #[cfg(not(windows))]
    None
}

pub fn set(is_on: bool) -> Result<(), String> {
    #[cfg(windows)]
    return windows::set(&windows::user(), is_on).map_err(|error| format!("Windows did not take the change for Win+E: {error}"));
    #[cfg(not(windows))]
    if is_on {
        Err("These keys are only there on Windows.".into())
    } else {
        Ok(())
    }
}

/// The app was installed into another folder: keys that opened it there open it here.
pub fn follow() {
    #[cfg(windows)]
    windows::follow(&windows::user());
}

#[cfg(windows)]
mod windows {
    use std::io;

    use winreg::enums::HKEY_CURRENT_USER;
    use winreg::{RegKey, RegValue};

    /// From the class of the window for files down to the command, as they are made and removed again.
    const KEYS: [&str; 4] = [
        r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}",
        r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell",
        r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow",
        r"Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}\shell\opennewwindow\command",
    ];
    const COMMAND: &str = KEYS[3];
    /// An empty one makes Windows start the command instead of a part of the Explorer.
    const DELEGATE: &str = "DelegateExecute";
    /// What was there before. Not below the key of the app, which goes with “Open with UniView”.
    const BEFORE: &str = r"Software\UniViewBeforeWinE";
    const BEFORE_PROGRAM: &str = "Program";

    pub fn user() -> RegKey {
        RegKey::predef(HKEY_CURRENT_USER)
    }

    fn command(program: &str) -> String {
        format!("\"{program}\" --new-window")
    }

    pub fn own_command() -> io::Result<String> {
        Ok(command(&std::env::current_exe()?.to_string_lossy()))
    }

    /// Nothing there is no problem.
    fn known<T>(result: io::Result<T>) -> io::Result<Option<T>> {
        match result {
            Ok(value) => Ok(Some(value)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn text(root: &RegKey, name: &str) -> Option<String> {
        root.open_subkey(COMMAND).and_then(|key| key.get_value(name)).ok()
    }

    /// Of this app, wherever it is or was installed.
    fn is_ours(command: &str) -> bool {
        command.to_lowercase().ends_with("\\uniview.exe\" --new-window")
    }

    pub fn is_on(root: &RegKey, own: &str) -> bool {
        text(root, "").is_some_and(|known| known.eq_ignore_ascii_case(own)) && text(root, DELEGATE).is_some_and(|known| known.is_empty())
    }

    pub fn set(root: &RegKey, is_on: bool) -> io::Result<()> {
        if is_on {
            add(root, &own_command()?)
        } else {
            remove(root)
        }
    }

    pub fn follow(root: &RegKey) {
        let Ok(own) = own_command() else { return };
        if is_ours(&own) && text(root, "").is_some_and(|known| is_ours(&known)) {
            let _ = add(root, &own);
        }
    }

    pub(super) fn add(root: &RegKey, own: &str) -> io::Result<()> {
        if !text(root, "").is_some_and(|known| is_ours(&known)) {
            keep(root)?;
        }
        let (key, _) = root.create_subkey(COMMAND)?;
        // In this order the keys still work as before when only the first one is done.
        key.set_value("", &own)?;
        key.set_value(DELEGATE, &"")
    }

    /// Notes what another program has there.
    fn keep(root: &RegKey) -> io::Result<()> {
        known(root.delete_subkey_all(BEFORE))?;
        let Some(key) = known(root.open_subkey(COMMAND))? else { return Ok(()) };
        for (name, kept) in [("", BEFORE_PROGRAM), (DELEGATE, DELEGATE)] {
            if let Some(value) = known(key.get_raw_value(name))? {
                root.create_subkey(BEFORE)?.0.set_raw_value(kept, &value)?;
            }
        }
        Ok(())
    }

    pub(super) fn remove(root: &RegKey) -> io::Result<()> {
        // Another program took the keys since then: they are its own now.
        if text(root, "").is_some_and(|known| is_ours(&known)) {
            let before = known(root.open_subkey(BEFORE))?;
            let (key, _) = root.create_subkey(COMMAND)?;
            for (name, kept) in [(DELEGATE, DELEGATE), ("", BEFORE_PROGRAM)] {
                let value: Option<RegValue> = match &before {
                    Some(before) => known(before.get_raw_value(kept))?,
                    None => None,
                };
                match value {
                    Some(value) => key.set_raw_value(name, &value)?,
                    None => known(key.delete_value(name)).map(drop)?,
                }
            }
            drop(key);
            for path in KEYS.iter().rev() {
                let is_empty = root.open_subkey(path).is_ok_and(|key| key.enum_values().next().is_none() && key.enum_keys().next().is_none());
                if !is_empty {
                    break;
                }
                known(root.delete_subkey(path))?;
            }
        }
        known(root.delete_subkey_all(BEFORE)).map(drop)
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use winreg::enums::RegType;

        /// A place of its own in the registry, which goes with the test.
        struct Place(RegKey, String);

        impl Place {
            fn new() -> Place {
                let path = format!(r"Software\UniViewTest-{:016x}", getrandom::u64().unwrap());
                Place(user().create_subkey(&path).unwrap().0, path)
            }
        }

        impl Drop for Place {
            fn drop(&mut self) {
                let _ = user().delete_subkey_all(&self.1);
            }
        }

        const OWN: &str = "\"C:\\Users\\a b\\UniView\\uniview.exe\" --new-window";

        #[test]
        fn leaves_nothing_behind() {
            let place = Place::new();
            let root = &place.0;
            root.create_subkey(r"Software\Classes\CLSID").unwrap();
            assert!(!is_on(root, OWN));
            add(root, OWN).unwrap();
            assert!(is_on(root, OWN));
            assert_eq!(text(root, ""), Some(OWN.into()));
            assert_eq!(text(root, DELEGATE), Some(String::new()));
            add(root, OWN).unwrap();
            remove(root).unwrap();
            assert!(!is_on(root, OWN));
            assert!(root.open_subkey(KEYS[0]).is_err() && root.open_subkey(BEFORE).is_err());
            assert!(root.open_subkey(r"Software\Classes\CLSID").is_ok());
            remove(root).unwrap();
        }

        #[test]
        fn gives_back_what_was_there() {
            let place = Place::new();
            let root = &place.0;
            let (key, _) = root.create_subkey(COMMAND).unwrap();
            let bytes: Vec<u8> = "%ProgramFiles%\\other.exe\0".encode_utf16().flat_map(u16::to_le_bytes).collect();
            key.set_raw_value("", &RegValue { bytes: bytes.clone(), vtype: RegType::REG_EXPAND_SZ }).unwrap();
            key.set_value("Else", &"stays").unwrap();
            add(root, OWN).unwrap();
            // Once more, and from another folder: what is kept is not our own.
            add(root, &OWN.replace("a b", "c")).unwrap();
            assert!(!is_on(root, OWN));
            remove(root).unwrap();
            let now = key.get_raw_value("").unwrap();
            assert!(now.bytes == bytes && now.vtype == RegType::REG_EXPAND_SZ);
            assert!(key.get_raw_value(DELEGATE).is_err());
            assert_eq!(text(root, "Else"), Some("stays".into()));
            assert!(root.open_subkey(BEFORE).is_err());
        }

        #[test]
        fn leaves_the_keys_to_who_took_them() {
            let place = Place::new();
            let root = &place.0;
            add(root, OWN).unwrap();
            let (key, _) = root.create_subkey(COMMAND).unwrap();
            key.set_value("", &"\"C:\\other.exe\"").unwrap();
            assert!(!is_on(root, OWN));
            remove(root).unwrap();
            assert_eq!(text(root, ""), Some("\"C:\\other.exe\"".into()));
        }

        #[test]
        fn only_follows_its_own() {
            let place = Place::new();
            let root = &place.0;
            follow(root);
            assert!(root.open_subkey(COMMAND).is_err());
            assert!(is_ours(OWN) && !is_ours("\"C:\\other.exe\" --new-window"));
        }
    }
}
