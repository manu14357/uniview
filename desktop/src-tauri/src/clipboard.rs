//! Files on the clipboard, as the Explorer and the Finder put them there and understand them.
//! A picture or a text on it can be pasted as a file.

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
    let work = move || {
        if far::put(&paths, is_cut) {
            return Ok(());
        }
        if paths.is_empty() { system::take_off(owner) } else { system::put(owner, &paths, is_cut) }
    };
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| BUSY.to_string())?
}

/// The files on the clipboard, from any program. `None` if something else is on it.
#[tauri::command]
pub async fn copied_files() -> Result<Option<Copied>, String> {
    let get = || far::get().map_or_else(system::get, |found| Ok(Some(found)));
    let found = tauri::async_runtime::spawn_blocking(get).await.map_err(|_| BUSY.to_string())??;
    Ok(found.filter(|(paths, _)| !paths.is_empty()).map(|(paths, is_cut)| Copied {
        paths: paths.iter().map(|path| path.to_string_lossy().into_owned()).collect(),
        is_cut,
    }))
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ClipboardKind {
    Files,
    Picture,
    Text,
}

/// What could be pasted right now. It only asks for the names of what is there, which takes no time.
#[tauri::command]
pub async fn clipboard_kind() -> Result<Option<ClipboardKind>, String> {
    let kind = || if far::get().is_some() { Some(ClipboardKind::Files) } else { system::kind() };
    tauri::async_runtime::spawn_blocking(kind).await.map_err(|_| BUSY.to_string())
}

/// Makes a file from the picture or the text on the clipboard, and gives its path.
#[tauri::command]
pub async fn paste_as_file(app: tauri::AppHandle, folder: PathBuf) -> Result<String, String> {
    let work = move || {
        let file = pasted::File::of(system::content()?);
        crate::ops::new_filled(&app, &folder, &file.name(pasted::now()), file.contents)
    };
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| BUSY.to_string())?
}

/// Files on servers and phones. Other programs could do nothing with their paths, so this app remembers them itself, until
/// something else comes onto the clipboard.
mod far {
    use std::path::PathBuf;
    use std::sync::{Mutex, PoisonError};

    use crate::remote::is_remote;

    struct Far {
        paths: Vec<PathBuf>,
        is_cut: bool,
        /// The number of the last change of the clipboard when they were copied.
        change: i64,
    }

    static FAR: Mutex<Option<Far>> = Mutex::new(None);

    /// Whether these are for here, or were taken off from here.
    pub fn put(paths: &[PathBuf], is_cut: bool) -> bool {
        put_at(paths, is_cut, super::system::change())
    }

    pub fn get() -> Option<(Vec<PathBuf>, bool)> {
        get_at(super::system::change())
    }

    fn put_at(paths: &[PathBuf], is_cut: bool, change: i64) -> bool {
        let mut far = FAR.lock().unwrap_or_else(PoisonError::into_inner);
        let had_some = far.take().is_some();
        if paths.iter().any(|path| is_remote(path)) {
            *far = Some(Far { paths: paths.to_vec(), is_cut, change });
            return true;
        }
        had_some && paths.is_empty()
    }

    fn get_at(change: i64) -> Option<(Vec<PathBuf>, bool)> {
        let mut far = FAR.lock().unwrap_or_else(PoisonError::into_inner);
        far.take_if(|far| far.change != change);
        far.as_ref().map(|far| (far.paths.clone(), far.is_cut))
    }

    #[test]
    fn remembers_them_until_something_else_is_copied() {
        let far = [PathBuf::from("ftp://h/a")];
        assert!(put_at(&far, true, 1));
        assert_eq!(get_at(1), Some((far.to_vec(), true)));
        assert_eq!((get_at(2), get_at(1)), (None, None));
        assert!(put_at(&far, false, 2) && !put_at(&["C:\\a".into()], false, 2));
        assert_eq!(get_at(2), None);
        assert!(!put_at(&[], false, 2));
        assert!(put_at(&far, true, 2) && put_at(&[], false, 2));
        assert_eq!(get_at(2), None);
    }
}

/// What becomes of a picture or a text.
mod pasted {
    pub const NOTHING: &str = "There is nothing on the clipboard that can be pasted here.";
    /// Browsers take no longer ones.
    const LONGEST_ADDRESS: usize = 2000;

    #[derive(Debug, PartialEq)]
    pub enum Content {
        /// A PNG file.
        Picture(Vec<u8>),
        Text(String),
    }

    #[derive(Debug, PartialEq)]
    pub struct File {
        what: &'static str,
        ending: &'static str,
        pub contents: Vec<u8>,
    }

    /// Year, month, day, hour and minute on the clock of this computer.
    pub type Time = [u16; 5];

    impl File {
        pub fn of(content: Content) -> File {
            match content {
                Content::Picture(contents) => File { what: "Picture", ending: "png", contents },
                Content::Text(text) => match address_in(&text) {
                    Some(address) => File { what: "Link", ending: "url", contents: format!("[InternetShortcut]\r\nURL={address}\r\n").into_bytes() },
                    None => File { what: "Text", ending: "txt", contents: text.into_bytes() },
                },
            }
        }

        /// Such as `Picture 2027-01-02 10.15.png`: a colon cannot be in a name.
        pub fn name(&self, [year, month, day, hour, minute]: Time) -> String {
            format!("{} {year:04}-{month:02}-{day:02} {hour:02}.{minute:02}.{}", self.what, self.ending)
        }
    }

    /// The address, if the text is nothing but a single one of a web page.
    fn address_in(text: &str) -> Option<String> {
        let text = text.trim();
        let rest = ["https://", "http://"].iter().find_map(|start| text.get(..start.len()).filter(|own| own.eq_ignore_ascii_case(start)).map(|own| &text[own.len()..]))?;
        let is_one = text.len() <= LONGEST_ADDRESS && !text.contains(|letter: char| letter.is_whitespace() || letter.is_control());
        if !is_one || !rest.starts_with(|letter: char| letter.is_alphanumeric() || letter == '[') {
            return None;
        }
        // Windows reads such a file in the letters of the country.
        let mut address = String::with_capacity(text.len());
        for letter in text.chars() {
            if letter.is_ascii() {
                address.push(letter);
            } else {
                letter.encode_utf8(&mut [0; 4]).bytes().for_each(|byte| address.push_str(&format!("%{byte:02X}")));
            }
        }
        Some(address)
    }

    /// Which one is meant when both are there. Tables and documents come with a picture of themselves,
    /// and a picture from a web page can come with its address.
    pub fn prefers_picture(text: Option<&str>) -> bool {
        text.is_none_or(|text| text.trim().is_empty() || address_in(text).is_some())
    }

    #[cfg(windows)]
    pub fn now() -> Time {
        let mut time = unsafe { std::mem::zeroed() };
        unsafe { windows_sys::Win32::System::SystemInformation::GetLocalTime(&mut time) };
        [time.wYear, time.wMonth, time.wDay, time.wHour, time.wMinute]
    }

    #[cfg(not(windows))]
    pub fn now() -> Time {
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |time| time.as_secs()) as libc::time_t;
        let mut time: libc::tm = unsafe { std::mem::zeroed() };
        if unsafe { libc::localtime_r(&seconds, &mut time) }.is_null() {
            return [1970, 1, 1, 0, 0];
        }
        [time.tm_year + 1900, time.tm_mon + 1, time.tm_mday, time.tm_hour, time.tm_min].map(|number| number.try_into().unwrap_or(0))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        fn file(text: &str) -> File {
            File::of(Content::Text(text.into()))
        }

        #[test]
        fn names_what_it_makes() {
            let time = [2027, 1, 2, 9, 5];
            assert_eq!(File::of(Content::Picture(vec![1])).name(time), "Picture 2027-01-02 09.05.png");
            assert_eq!(file("a").name(time), "Text 2027-01-02 09.05.txt");
            assert_eq!(file("https://example.com").name(time), "Link 2027-01-02 09.05.url");
            let [year, month, day, hour, minute] = now();
            assert!(year >= 2026 && (1..=12).contains(&month) && (1..=31).contains(&day) && hour < 24 && minute < 60);
        }

        #[test]
        fn keeps_a_text_as_it_is() {
            for text in ["Größe\r\n 2", "<p>a</p>", "see https://example.com", "https://a.b https://c.d", "https://", "http:// a", "ftp://a.b", "é"] {
                assert_eq!(file(text), File { what: "Text", ending: "txt", contents: text.as_bytes().to_vec() }, "{text}");
            }
            assert_eq!(file(&format!("https://a.b/{}", "x".repeat(LONGEST_ADDRESS))).ending, "txt");
        }

        #[test]
        fn makes_a_link_of_an_address() {
            let link = |text: &str| String::from_utf8(file(text).contents).unwrap();
            assert_eq!(link(" https://example.com/a?b=1&c=2#d\r\n"), "[InternetShortcut]\r\nURL=https://example.com/a?b=1&c=2#d\r\n");
            assert_eq!(link("HTTP://example.com/ö"), "[InternetShortcut]\r\nURL=HTTP://example.com/%C3%B6\r\n");
        }

        #[test]
        fn chooses_between_a_text_and_a_picture() {
            for (text, expected) in [(None, true), (Some(" \r\n"), true), (Some("https://a.b/c.png"), true), (Some("1\t2"), false)] {
                assert_eq!(prefers_picture(text), expected, "{text:?}");
            }
        }
    }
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

    /// A text up to the zero that ends it.
    pub fn to_text(bytes: &[u8]) -> String {
        let letters: Vec<u16> = bytes.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).take_while(|letter| *letter != 0).collect();
        String::from_utf16_lossy(&letters)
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
        CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard, RegisterClipboardFormatW,
        SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE};
    use windows_sys::Win32::System::Ole::{CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT};

    use super::pasted::{prefers_picture, Content, NOTHING};
    use super::{layout, ClipboardKind, BUSY};
    use crate::dib;

    const FILES: u32 = CF_HDROP as u32;
    const TEXT: u32 = CF_UNICODETEXT as u32;
    const PICTURE: u32 = CF_DIB as u32;
    const LATER_PICTURE: u32 = CF_DIBV5 as u32;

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

    /// A picture as it is on the clipboard. It is only read when other programs can use the clipboard again.
    enum Raw {
        Png(Vec<u8>),
        Dib(Vec<u8>),
    }

    impl Open {
        fn picture(&self) -> Option<Raw> {
            if let Some(bytes) = self.get(png_format()).filter(|bytes| dib::whole_png(bytes).is_some()) {
                return Some(Raw::Png(bytes));
            }
            // Windows makes the one from the other and loses something on the way: the first is what the program wrote.
            let mut format = 0;
            loop {
                format = unsafe { EnumClipboardFormats(format) };
                if format == 0 {
                    return None;
                }
                if format == PICTURE || format == LATER_PICTURE {
                    return self.get(format).map(Raw::Dib);
                }
            }
        }
    }

    impl Raw {
        fn into_content(self) -> Result<Content, String> {
            match self {
                Raw::Png(bytes) => dib::whole_png(&bytes).map(|whole| Content::Picture(whole.to_vec())).ok_or_else(|| NOTHING.into()),
                Raw::Dib(bytes) => dib::to_png(&bytes).map(Content::Picture),
            }
        }
    }

    impl Drop for Open {
        fn drop(&mut self) {
            unsafe { CloseClipboard() };
        }
    }

    /// The number that Windows gives to a format that has only a name.
    fn format_of(name: &str) -> u32 {
        let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
        unsafe { RegisterClipboardFormatW(name.as_ptr()) }
    }

    /// By this one programs tell whether files are cut.
    fn effect_format() -> u32 {
        format_of("Preferred DropEffect")
    }

    fn png_format() -> u32 {
        format_of("PNG")
    }

    pub fn kind() -> Option<ClipboardKind> {
        let has = |format: u32| unsafe { IsClipboardFormatAvailable(format) } != 0;
        if has(FILES) {
            Some(ClipboardKind::Files)
        } else if has(TEXT) {
            Some(ClipboardKind::Text)
        } else {
            (has(PICTURE) || has(LATER_PICTURE) || has(png_format())).then_some(ClipboardKind::Picture)
        }
    }

    pub fn content() -> Result<Content, String> {
        let (text, picture) = {
            let clipboard = Open::new(0)?;
            let text = clipboard.get(TEXT).map(|bytes| layout::to_text(&bytes));
            let picture = if prefers_picture(text.as_deref()) { clipboard.picture() } else { None };
            (text.filter(|text| !text.trim().is_empty()), picture)
        };
        match (picture.map(Raw::into_content), text) {
            (Some(Ok(picture)), _) => Ok(picture),
            (_, Some(text)) => Ok(Content::Text(text)),
            (Some(Err(problem)), None) => Err(problem),
            (None, None) => Err(NOTHING.into()),
        }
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

    /// Another number after each change of the clipboard.
    pub fn change() -> i64 {
        i64::from(unsafe { windows_sys::Win32::System::DataExchange::GetClipboardSequenceNumber() })
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::path::PathBuf;
    use std::sync::{Mutex, PoisonError};

    use arboard::{Clipboard, Error};
    use objc2::rc::autoreleasepool;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSPasteboard, NSPasteboardTypeFileURL, NSPasteboardTypePNG, NSPasteboardTypeString, NSPasteboardTypeTIFF};
    use objc2_foundation::{NSArray, NSDictionary};

    use super::pasted::{prefers_picture, Content, NOTHING};
    use super::{ClipboardKind, BUSY};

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

    /// Another number after each change of the clipboard.
    pub fn change() -> i64 {
        autoreleasepool(|_| NSPasteboard::generalPasteboard().changeCount() as i64)
    }

    pub fn kind() -> Option<ClipboardKind> {
        autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            let (file, text, png, tiff) = unsafe { (NSPasteboardTypeFileURL, NSPasteboardTypeString, NSPasteboardTypePNG, NSPasteboardTypeTIFF) };
            let has = |kinds: &[_]| board.availableTypeFromArray(&NSArray::from_slice(kinds)).is_some();
            if has(&[file]) {
                Some(ClipboardKind::Files)
            } else if has(&[text]) {
                Some(ClipboardKind::Text)
            } else {
                has(&[png, tiff]).then_some(ClipboardKind::Picture)
            }
        })
    }

    /// The picture as a PNG file. Most programs of the Mac put a TIFF there.
    fn picture() -> Option<Vec<u8>> {
        autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            if let Some(png) = board.dataForType(unsafe { NSPasteboardTypePNG }) {
                return Some(png.to_vec());
            }
            let tiff = board.dataForType(unsafe { NSPasteboardTypeTIFF })?;
            let picture = NSBitmapImageRep::imageRepWithData(&tiff)?;
            let png = unsafe { picture.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) };
            png.map(|png| png.to_vec())
        })
    }

    pub fn content() -> Result<Content, String> {
        let text = open()?.get_text().ok();
        let picture = if prefers_picture(text.as_deref()) { picture() } else { None };
        let text = text.filter(|text| !text.trim().is_empty()).map(Content::Text);
        picture.map(Content::Picture).or(text).ok_or_else(|| NOTHING.into())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use std::path::PathBuf;

    use super::pasted::{Content, NOTHING};
    use super::ClipboardKind;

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

    pub fn change() -> i64 {
        0
    }

    pub fn kind() -> Option<ClipboardKind> {
        None
    }

    pub fn content() -> Result<Content, String> {
        Err(NOTHING.into())
    }
}

#[cfg(test)]
mod tests {
    use super::layout::{is_cut, of_effect, of_names, to_paths, to_text};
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
    fn reads_a_text_up_to_its_end() {
        let bytes: Vec<u8> = wide("Größe 2\0rest").iter().flat_map(|letter| letter.to_le_bytes()).collect();
        assert_eq!(to_text(&bytes), "Größe 2");
        assert_eq!(to_text(&bytes[..3]), "G");
        assert_eq!(to_text(&[]), "");
    }

    #[test]
    fn goes_to_the_page_as_it_expects() {
        let text = serde_json::to_string(&Copied { paths: vec!["a".into()], is_cut: true }).unwrap();
        assert_eq!(text, r#"{"paths":["a"],"isCut":true}"#);
        assert_eq!(serde_json::to_string(&Some(ClipboardKind::Picture)).unwrap(), r#""picture""#);
    }
}
