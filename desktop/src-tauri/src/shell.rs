//! Windows of the system that the app can open: a terminal, the properties of a file, and the choice of a program.
//! A path is always handed over as it is, and never becomes a part of a command.

use std::path::{Path, PathBuf};

async fn beside(work: impl FnOnce() -> Result<(), String> + Send + 'static) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| "The window could not be opened. Try again.".to_string())?
}

fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

fn check(path: &Path) -> Result<(), String> {
    crate::remote::refuse(path)?;
    match std::fs::symlink_metadata(path) {
        Ok(_) if path.is_absolute() => Ok(()),
        _ => Err(format!("“{}” is not there any more, or its drive is not connected.", name_of(path))),
    }
}

#[tauri::command]
pub async fn open_terminal(folder: PathBuf) -> Result<(), String> {
    beside(move || {
        check(&folder)?;
        if !folder.is_dir() {
            return Err(format!("“{}” is not a folder.", name_of(&folder)));
        }
        system::terminal(&folder)
    })
    .await
}

#[tauri::command]
pub async fn system_properties(path: PathBuf) -> Result<(), String> {
    beside(move || {
        check(&path)?;
        system::properties(&path)
    })
    .await
}

#[tauri::command]
pub async fn open_with(window: tauri::WebviewWindow, path: PathBuf) -> Result<(), String> {
    #[cfg(windows)]
    let owner = window.hwnd().map_or(0, |window| window.0 as isize);
    #[cfg(not(windows))]
    let owner = {
        drop(window);
        0
    };
    beside(move || {
        check(&path)?;
        system::open_with(owner, &path)
    })
    .await
}

#[cfg(windows)]
mod system {
    use std::collections::HashSet;
    use std::os::windows::ffi::OsStrExt;
    use std::os::windows::process::CommandExt;
    use std::path::{Path, PathBuf};
    use std::process::Command;
    use std::ptr::{null, null_mut};
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use windows_sys::core::BOOL;
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::System::Com::{CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE};
    use windows_sys::Win32::System::Threading::CREATE_NEW_CONSOLE;
    use windows_sys::Win32::UI::Shell::{SHObjectProperties, SHOpenWithDialog, OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OPENASINFO, SHOP_FILEPATH};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, EnumWindows, GetClassNameW, GetWindowThreadProcessId, MsgWaitForMultipleObjects, PeekMessageW, TranslateMessage, MSG, PM_REMOVE,
        QS_ALLINPUT,
    };

    use super::name_of;

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    }

    /// The folder as the terminal of Windows takes it. To it a semicolon begins another command, so such a folder
    /// is only handed over as the one that it is started in.
    pub(super) fn start_folder(folder: &Path) -> &Path {
        if folder.as_os_str().encode_wide().any(|letter| letter == u16::from(b';')) {
            Path::new(".")
        } else {
            folder
        }
    }

    pub fn terminal(folder: &Path) -> Result<(), String> {
        if Command::new("wt.exe").arg("-d").arg(start_folder(folder)).current_dir(folder).spawn().is_ok() {
            return Ok(());
        }
        let windows = std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from("C:\\Windows"), PathBuf::from);
        let shell = windows.join("System32").join("WindowsPowerShell").join("v1.0").join("powershell.exe");
        let started = Command::new(shell).current_dir(folder).creation_flags(CREATE_NEW_CONSOLE).spawn();
        started.map(drop).map_err(|error| format!("The terminal could not be opened: {error}"))
    }

    /// Runs something on a thread that is set up for the windows of the shell.
    struct Shell(bool);

    impl Shell {
        fn new() -> Shell {
            Shell(unsafe { CoInitializeEx(null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32) } >= 0)
        }
    }

    impl Drop for Shell {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    /// The dialogs of this program, by their numbers.
    fn dialogs() -> HashSet<isize> {
        unsafe extern "system" fn see(window: HWND, found: LPARAM) -> BOOL {
            let found = unsafe { &mut *(found as *mut HashSet<isize>) };
            let mut process = 0;
            let mut class = [0u16; 16];
            let length = unsafe {
                GetWindowThreadProcessId(window, &mut process);
                GetClassNameW(window, class.as_mut_ptr(), class.len() as i32)
            };
            let is_dialog = String::from_utf16_lossy(&class[..length.max(0) as usize]) == "#32770";
            if process == std::process::id() && is_dialog {
                found.insert(window as isize);
            }
            1
        }
        let mut found = HashSet::new();
        unsafe { EnumWindows(Some(see), &mut found as *mut HashSet<isize> as LPARAM) };
        found
    }

    /// Lets the windows of this thread work, for a moment.
    fn pump() {
        unsafe {
            MsgWaitForMultipleObjects(0, null(), 0, 200, QS_ALLINPUT);
            let mut message: MSG = std::mem::zeroed();
            while PeekMessageW(&mut message, null_mut(), 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    pub fn properties(path: &Path) -> Result<(), String> {
        /// How long the window may take to come.
        const LONG: Duration = Duration::from_secs(20);
        let (tell, told) = mpsc::channel();
        let name = wide(path);
        let run = move || {
            let _shell = Shell::new();
            let before = dialogs();
            let is_open = unsafe { SHObjectProperties(null_mut(), SHOP_FILEPATH as u32, name.as_ptr(), null()) } != 0;
            let _ = tell.send(is_open);
            // The window needs this thread for as long as it is open.
            let started = Instant::now();
            let mut own = None;
            while is_open {
                pump();
                let now = dialogs();
                own = own.or_else(|| now.difference(&before).next().copied());
                match own {
                    Some(window) if !now.contains(&window) => break,
                    None if started.elapsed() > LONG => break,
                    _ => {}
                }
            }
        };
        let is_started = std::thread::Builder::new().name("properties".into()).spawn(run).is_ok();
        if is_started && told.recv().unwrap_or(false) {
            return Ok(());
        }
        Err(format!("Windows has no properties to show for “{}”.", name_of(path)))
    }

    /// The user closed the window without a choice.
    const CANCELLED: i32 = 0x8007_04C7_u32 as i32;

    pub fn open_with(owner: isize, path: &Path) -> Result<(), String> {
        let name = wide(path);
        let run = move || {
            let _shell = Shell::new();
            let about = OPENASINFO { pcszFile: name.as_ptr(), pcszClass: null(), oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_EXEC };
            unsafe { SHOpenWithDialog(owner as HWND, &about) }
        };
        let thread = std::thread::Builder::new().name("open with".into()).spawn(run);
        match thread.ok().and_then(|thread| thread.join().ok()) {
            Some(result) if result >= 0 || result == CANCELLED => Ok(()),
            _ => Err(format!("Windows could not offer a program for “{}”.", name_of(path))),
        }
    }
}

#[cfg(not(windows))]
mod system {
    use std::path::Path;
    use std::process::Command;

    use super::name_of;

    fn run(command: &mut Command, problem: &str) -> Result<(), String> {
        match command.output() {
            Ok(output) if output.status.success() => Ok(()),
            _ => Err(problem.to_string()),
        }
    }

    pub fn terminal(folder: &Path) -> Result<(), String> {
        run(Command::new("/usr/bin/open").args(["-a", "Terminal"]).arg(folder), "The terminal could not be opened.")
    }

    pub fn properties(path: &Path) -> Result<(), String> {
        // The path comes as an argument, so nothing in it is read as a command.
        let script = [
            "on run argv",
            "set chosen to (POSIX file (item 1 of argv)) as alias",
            "tell application \"Finder\"",
            "activate",
            "open information window of chosen",
            "end tell",
            "end run",
        ];
        let mut command = Command::new("/usr/bin/osascript");
        for line in script {
            command.arg("-e").arg(line);
        }
        let problem = format!(
            "The Finder could not show “{}”. Allow UniView to use the Finder in System Settings, Privacy & Security, Automation.",
            name_of(path)
        );
        run(command.arg(path), &problem)
    }

    /// There is no such window on macOS. The menu of the Finder has the choice.
    pub fn open_with(_: isize, path: &Path) -> Result<(), String> {
        run(Command::new("/usr/bin/open").arg("-R").arg(path), &format!("The Finder could not show “{}”.", name_of(path)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn looks_whether_it_is_there() {
        let folder = tempfile::tempdir().unwrap();
        assert!(check(folder.path()).is_ok());
        assert!(check(&folder.path().join("gone")).unwrap_err().contains("“gone”"));
        assert!(check(Path::new("a")).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn a_folder_cannot_be_a_command() {
        assert_eq!(system::start_folder(Path::new("C:\\a b")), Path::new("C:\\a b"));
        assert_eq!(system::start_folder(Path::new("C:\\a; calc")), Path::new("."));
    }
}
