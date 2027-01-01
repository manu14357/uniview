//! Files on the clipboard, as the Explorer and the Finder put them there and understand them.

use std::path::PathBuf;

use serde::Serialize;

#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Copied {
    paths: Vec<String>,
    /// They are moved and not copied when they are pasted.
    is_cut: bool,
}

const BUSY: &str = "Another program uses the clipboard right now. Try again.";

/// Puts files on the clipboard. An empty list takes cut files off it again, after they were pasted.
#[tauri::command]
pub async fn copy_files(window: tauri::WebviewWindow, paths: Vec<PathBuf>, is_cut: bool) -> Result<(), String> {
    #[cfg(windows)]
    let owner = window.hwnd().map_or(0, |window| window.0 as isize);
    #[cfg(not(windows))]
    let owner = {
        drop(window);
        0
    };
    let work = move || if paths.is_empty() { system::take_off(owner) } else { system::put(owner, &paths, is_cut) };
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| BUSY.to_string())?
}

/// The files on the clipboard, from any program. `None` if something else is on it.
#[tauri::command]
pub async fn copied_files() -> Result<Option<Copied>, String> {
    let found = tauri::async_runtime::spawn_blocking(system::get).await.map_err(|_| BUSY.to_string())??;
    Ok(found.filter(|(paths, _)| !paths.is_empty()).map(|(paths, is_cut)| Copied {
        paths: paths.iter().map(|path| path.to_string_lossy().into_owned()).collect(),
        is_cut,
    }))
}

/// How Windows writes files and what to do with them.
#[cfg(any(windows, test))]
mod layout {
    use std::path::PathBuf;

    /// `DROPFILES`: where the names begin, a point, whether that is outside of the window, and whether letters have two bytes.
    const HEADER: usize = 20;
    const COPY: u32 = 1;
    const MOVE: u32 = 2;

    /// Each name ends with a zero, and the list with another one.
    pub fn of_names(names: &[Vec<u16>]) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(HEADER + 2 + names.iter().map(|name| name.len() * 2 + 2).sum::<usize>());
        for number in [HEADER as u32, 0, 0, 0, 1] {
            bytes.extend_from_slice(&number.to_le_bytes());
        }
        for name in names {
            name.iter().chain(&[0]).for_each(|letter| bytes.extend_from_slice(&letter.to_le_bytes()));
        }
        bytes.extend_from_slice(&[0, 0]);
        bytes
    }

    /// Reads what any program wrote: nothing in it is taken for granted.
    pub fn to_paths(bytes: &[u8]) -> Vec<PathBuf> {
        let number = |at: usize| bytes.get(at..at + 4).and_then(|piece| piece.try_into().ok()).map(u32::from_le_bytes);
        let (Some(start), Some(is_wide)) = (number(0), number(16)) else { return Vec::new() };
        let Some(names) = bytes.get(start as usize..) else { return Vec::new() };
        if is_wide == 0 {
            let names = names.split(|letter| *letter == 0).take_while(|name| !name.is_empty());
            return names.map(|name| String::from_utf8_lossy(name).into_owned().into()).collect();
        }
        let letters: Vec<u16> = names.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
        letters.split(|letter| *letter == 0).take_while(|name| !name.is_empty()).map(path_of).collect()
    }

    #[cfg(windows)]
    fn path_of(name: &[u16]) -> PathBuf {
        use std::os::windows::ffi::OsStringExt;
        std::ffi::OsString::from_wide(name).into()
    }

    #[cfg(not(windows))]
    fn path_of(name: &[u16]) -> PathBuf {
        String::from_utf16_lossy(name).into()
    }

    pub fn of_effect(is_cut: bool) -> Vec<u8> {
        (if is_cut { MOVE } else { COPY }).to_le_bytes().to_vec()
    }

    /// Some programs allow copying as well as moving: then it is copied.
    pub fn is_cut(bytes: &[u8]) -> bool {
        let effect = bytes.get(..4).and_then(|piece| piece.try_into().ok()).map_or(COPY, u32::from_le_bytes);
        effect & MOVE != 0 && effect & COPY == 0
    }
}

#[cfg(windows)]
mod system {
    use std::os::windows::ffi::OsStrExt;
    use std::path::PathBuf;
    use std::time::Duration;

    use windows_sys::Win32::Foundation::GlobalFree;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
    use windows_sys::Win32::System::Ole::CF_HDROP;

    use super::{layout, BUSY};

    const FILES: u32 = CF_HDROP as u32;

    /// The clipboard is open as long as this is there.
    struct Open;

    impl Open {
        /// Only one program can have it open, mostly for a moment.
        fn new(owner: isize) -> Result<Open, String> {
            for _ in 0..10 {
                if unsafe { OpenClipboard(owner as _) } != 0 {
                    return Ok(Open);
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(BUSY.into())
        }

        fn empty(&self) -> Result<(), String> {
            if unsafe { EmptyClipboard() } == 0 {
                return Err(BUSY.into());
            }
            Ok(())
        }

        fn set(&self, format: u32, bytes: &[u8]) -> Result<(), String> {
            unsafe {
                let memory = GlobalAlloc(GMEM_MOVEABLE, bytes.len());
                if memory.is_null() {
                    return Err("There is not enough memory for the clipboard.".into());
                }
                let place = GlobalLock(memory) as *mut u8;
                if place.is_null() {
                    GlobalFree(memory);
                    return Err(BUSY.into());
                }
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), place, bytes.len());
                GlobalUnlock(memory);
                // From then on the memory belongs to Windows.
                if SetClipboardData(format, memory).is_null() {
                    GlobalFree(memory);
                    return Err(BUSY.into());
                }
            }
            Ok(())
        }

        fn get(&self, format: u32) -> Option<Vec<u8>> {
            unsafe {
                let memory = GetClipboardData(format);
                if memory.is_null() {
                    return None;
                }
                let place = GlobalLock(memory) as *const u8;
                if place.is_null() {
                    return None;
                }
                let bytes = std::slice::from_raw_parts(place, GlobalSize(memory)).to_vec();
                GlobalUnlock(memory);
                Some(bytes)
            }
        }

        fn files(&self) -> Option<(Vec<PathBuf>, bool)> {
            let paths = layout::to_paths(&self.get(FILES)?);
            Some((paths, self.get(effect_format()).is_some_and(|bytes| layout::is_cut(&bytes))))
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            unsafe { CloseClipboard() };
        }
    }

    /// The number that Windows gives to the format by which programs tell whether files are cut.
    fn effect_format() -> u32 {
        let name: Vec<u16> = "Preferred DropEffect\0".encode_utf16().collect();
        unsafe { RegisterClipboardFormatW(name.as_ptr()) }
    }

    pub fn put(owner: isize, paths: &[PathBuf], is_cut: bool) -> Result<(), String> {
        let names: Vec<Vec<u16>> = paths.iter().map(|path| path.as_os_str().encode_wide().collect()).collect();
        let clipboard = Open::new(owner)?;
        clipboard.empty()?;
        // Before the files: without it, cut files would be taken for copied ones.
        clipboard.set(effect_format(), &layout::of_effect(is_cut))?;
        clipboard.set(FILES, &layout::of_names(&names))
    }

    /// What another program put there in the meantime stays.
    pub fn take_off(owner: isize) -> Result<(), String> {
        let clipboard = Open::new(owner)?;
        match clipboard.files() {
            Some((_, true)) => clipboard.empty(),
            _ => Ok(()),
        }
    }

    pub fn get() -> Result<Option<(Vec<PathBuf>, bool)>, String> {
        Ok(Open::new(0)?.files())
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::path::PathBuf;
    use std::sync::{Mutex, PoisonError};

    use arboard::{Clipboard, Error};

    use super::BUSY;

    /// The Finder knows no cut files, so this app remembers which ones were, for as long as they are on the clipboard.
    static CUT: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());

    fn open() -> Result<Clipboard, String> {
        Clipboard::new().map_err(|_| BUSY.to_string())
    }

    fn files(clipboard: &mut Clipboard) -> Result<Option<(Vec<PathBuf>, bool)>, String> {
        match clipboard.get().file_list() {
            Ok(paths) => {
                let is_cut = !paths.is_empty() && *CUT.lock().unwrap_or_else(PoisonError::into_inner) == paths;
                Ok(Some((paths, is_cut)))
            }
            Err(Error::ContentNotAvailable) => Ok(None),
            Err(_) => Err(BUSY.into()),
        }
    }

    pub fn put(_: isize, paths: &[PathBuf], is_cut: bool) -> Result<(), String> {
        let mut clipboard = open()?;
        clipboard.set().file_list(paths).map_err(|_| "The files could not be put on the clipboard.".to_string())?;
        // As they come back from there: a path can be written in more than one way.
        let there = if is_cut { clipboard.get().file_list().unwrap_or_default() } else { Vec::new() };
        *CUT.lock().unwrap_or_else(PoisonError::into_inner) = there;
        Ok(())
    }

    pub fn take_off(_: isize) -> Result<(), String> {
        let mut clipboard = open()?;
        if matches!(files(&mut clipboard)?, Some((_, true))) {
            clipboard.clear().map_err(|_| BUSY.to_string())?;
        }
        CUT.lock().unwrap_or_else(PoisonError::into_inner).clear();
        Ok(())
    }

    pub fn get() -> Result<Option<(Vec<PathBuf>, bool)>, String> {
        files(&mut open()?)
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use std::path::PathBuf;

    const NOT_HERE: &str = "Files cannot be put on the clipboard on this system.";

    pub fn put(_: isize, _: &[PathBuf], _: bool) -> Result<(), String> {
        Err(NOT_HERE.into())
    }

    pub fn take_off(_: isize) -> Result<(), String> {
        Ok(())
    }

    pub fn get() -> Result<Option<(Vec<PathBuf>, bool)>, String> {
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::layout::{is_cut, of_effect, of_names, to_paths};
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn writes_files_as_windows_does() {
        let bytes = of_names(&[wide("C:\\a"), wide("ä")]);
        assert_eq!(bytes[..20], [20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0]);
        let letters = [b'C', 0, b':', 0, b'\\', 0, b'a', 0, 0, 0, 0xe4, 0, 0, 0, 0, 0];
        assert_eq!(bytes[20..], letters);
    }

    #[test]
    fn reads_what_it_writes() {
        let names = ["C:\\Parts\\Gehäuse 1.stp", "\\\\server\\share\\a;b.pdf"];
        assert_eq!(to_paths(&of_names(&names.map(wide))), names.map(PathBuf::from));
        // Windows can give more memory than was asked for.
        let mut longer = of_names(&names.map(wide));
        longer.extend_from_slice(&[7; 9]);
        assert_eq!(to_paths(&longer).len(), 2);
    }

    #[test]
    fn reads_files_of_old_programs() {
        let mut bytes = vec![20, 0, 0, 0];
        bytes.extend_from_slice(&[0; 16]);
        bytes.extend_from_slice(b"C:\\a\0C:\\b\0\0");
        assert_eq!(to_paths(&bytes), ["C:\\a", "C:\\b"].map(PathBuf::from));
    }

    #[test]
    fn takes_nothing_for_granted() {
        for bytes in [&[][..], &[20, 0, 0], &[255; 24], &[20; 20]] {
            assert!(to_paths(bytes).is_empty());
        }
        let cut_short = &of_names(&[wide("C:\\abc")])[..27];
        assert_eq!(to_paths(cut_short), [PathBuf::from("C:\\")]);
    }

    #[test]
    fn tells_cut_files_from_copied_ones() {
        assert!(is_cut(&of_effect(true)) && !is_cut(&of_effect(false)));
        // Copy or link, as the Explorer says it; and copy or move, as it does when files are dragged.
        assert!(!is_cut(&5u32.to_le_bytes()) && !is_cut(&3u32.to_le_bytes()) && !is_cut(&[]));
    }

    #[test]
    fn goes_to_the_page_as_it_expects() {
        let text = serde_json::to_string(&Copied { paths: vec!["a".into()], is_cut: true }).unwrap();
        assert_eq!(text, r#"{"paths":["a"],"isCut":true}"#);
    }
}
