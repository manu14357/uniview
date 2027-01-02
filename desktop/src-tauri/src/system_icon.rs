//! The icons that the system has for programs, shortcuts and kinds of files, as PNG for the page, and where shortcuts
//! lead to. Parts of other programs can take part in this, and a drive can be away: it is done on a few threads of its
//! own, and the page does not wait long for it.

use std::collections::VecDeque;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde::Serialize;

use crate::{archive, drives};

/// An icon that takes longer is not waited for.
const LONGEST: Duration = Duration::from_millis(1500);
/// The user clicked, and a shortcut that leads to a slow place is still worth a moment.
const LONGEST_TARGET: Duration = Duration::from_secs(4);
const MOST_THREADS: usize = 4;
/// A thread without work ends after this time.
const REST: Duration = Duration::from_secs(10);
/// Of an icon, in pixels.
const LEAST: u32 = 16;
const MOST: u32 = 256;
/// A longer ending is none that a program has registered.
const LONGEST_ENDING: usize = 32;

/// Files of these kinds have an icon of their own each. All others have that of their kind.
#[cfg(not(target_os = "macos"))]
const OWN: [&str; 8] = ["exe", "lnk", "url", "ico", "msc", "cpl", "scr", "appref-ms"];
#[cfg(target_os = "macos")]
const OWN: [&str; 2] = ["app", "prefpane"];

/// Where a shortcut leads to.
#[derive(Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    path: PathBuf,
    is_folder: bool,
}

/// The icon of a file as a PNG of about `size` pixels, or nothing when there is none or it takes too long. Of a name
/// without a folder only the ending counts.
#[tauri::command]
pub async fn file_icon(path: PathBuf, size: u32) -> tauri::ipc::Response {
    let size = size.clamp(LEAST, MOST);
    tauri::ipc::Response::new(beside(LONGEST, move || icon(&path, size)).await)
}

/// The file or folder that a shortcut leads to. `None` when it leads to something else, or the target is gone: then the
/// system is to start it, and says what is wrong.
#[tauri::command]
pub async fn shortcut_target(path: PathBuf) -> Option<Target> {
    beside(LONGEST_TARGET, move || if crate::remote::is_remote(&path) || is_in_archive(&path) { None } else { system::target(&path) }).await
}

/// Whether a folder is one thing for the system. On a Mac programs are folders, and so are some documents.
#[tauri::command]
pub async fn is_package(path: PathBuf) -> bool {
    beside(LONGEST_TARGET, move || !crate::remote::is_remote(&path) && !is_in_archive(&path) && system::is_package(&path)).await
}

fn icon(path: &Path, size: u32) -> Vec<u8> {
    let own = if has_own(path) && is_near(path) { system::of_file(path, size) } else { None };
    own.or_else(|| system::of_ending(&ending_of(path), size)).unwrap_or_default()
}

fn ending_of(path: &Path) -> String {
    let ending = path.extension().and_then(OsStr::to_str).unwrap_or_default();
    if ending.chars().count() > LONGEST_ENDING {
        String::new()
    } else {
        ending.to_lowercase()
    }
}

fn has_own(path: &Path) -> bool {
    OWN.contains(&ending_of(path).as_str())
}

fn is_on_network(path: &Path) -> bool {
    drives::kind_of(path) == drives::Kind::Network
}

/// On a drive of this computer, and no part of an archive: it can be looked at without waiting.
fn is_near(path: &Path) -> bool {
    path.is_absolute() && !is_on_network(path) && !is_in_archive(path)
}

fn is_in_archive(path: &Path) -> bool {
    archive::may_be_inside(path) && archive::split(path).is_some()
}

// ── The threads ────────────────────────────────────────────────────────────

type Work = Box<dyn FnOnce() + Send>;

struct Threads {
    waiting: VecDeque<Work>,
    count: usize,
    idle: usize,
}

static THREADS: Mutex<Threads> = Mutex::new(Threads { waiting: VecDeque::new(), count: 0, idle: 0 });
static NEW: Condvar = Condvar::new();

fn threads() -> MutexGuard<'static, Threads> {
    THREADS.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Does some work on one of the threads, and gives up the wait after a while. A thread that hangs still counts, so that
/// there are never more of them.
async fn beside<T: Default + Send + 'static>(longest: Duration, work: impl FnOnce() -> T + Send + 'static) -> T {
    let (tell, mut told) = tauri::async_runtime::channel(1);
    give(Box::new(move || {
        // Nobody waits for it any more.
        if !tell.is_closed() {
            let _ = tell.try_send(work());
        }
    }));
    tokio::time::timeout(longest, told.recv()).await.ok().flatten().unwrap_or_default()
}

fn give(work: Work) {
    let mut threads = threads();
    threads.waiting.push_back(work);
    if threads.idle < threads.waiting.len() && threads.count < MOST_THREADS {
        let is_started = std::thread::Builder::new().name("icons".into()).spawn(serve).is_ok();
        threads.count += usize::from(is_started);
    }
    NEW.notify_one();
}

fn serve() {
    let _ready = system::Ready::new();
    loop {
        let mut threads = threads();
        while threads.waiting.is_empty() {
            threads.idle += 1;
            let (back, rest) = NEW.wait_timeout(threads, REST).unwrap_or_else(PoisonError::into_inner);
            threads = back;
            threads.idle -= 1;
            if rest.timed_out() && threads.waiting.is_empty() {
                threads.count -= 1;
                return;
            }
        }
        let work = threads.waiting.pop_front();
        drop(threads);
        if let Some(work) = work {
            work();
        }
    }
}

#[cfg(windows)]
mod system {
    use std::ffi::{OsStr, OsString};
    use std::fs::File;
    use std::io::Read;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::{Path, PathBuf};

    use windows::core::{Interface, Result, PCWSTR};
    use windows::Win32::Foundation::{E_FAIL, SIZE};
    use windows::Win32::Graphics::Gdi::{
        DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS, HBITMAP,
    };
    use windows::Win32::Storage::FileSystem::{FILE_ATTRIBUTE_DIRECTORY, WIN32_FIND_DATAW};
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
        STGM_READ,
    };
    use windows::Win32::UI::Shell::{
        ILFree, IShellItemImageFactory, IShellLinkDataList, IShellLinkW, SHCreateItemFromIDList, SHCreateItemFromParsingName,
        SHSimpleIDListFromPath, ShellLink, SIIGBF_ICONONLY, SIIGBF_SCALEUP, SLDF_HAS_DARWINID,
    };
    use windows_sys::Win32::System::Diagnostics::Debug::{SetThreadErrorMode, SEM_FAILCRITICALERRORS};

    use super::{ending_of, is_on_network, Target};

    /// So much of a shortcut to a web page is read. They have a few lines.
    const MOST_OF_URL: u64 = 1 << 16;
    /// Letters in a path that a shortcut can have.
    const LONGEST_PATH: usize = 2048;

    fn wide(text: &OsStr) -> Vec<u16> {
        text.encode_wide().chain(std::iter::once(0)).collect()
    }

    fn path_of(letters: &[u16]) -> PathBuf {
        OsString::from_wide(letters.split(|letter| *letter == 0).next().unwrap_or_default()).into()
    }

    // ── What is given back at the end ──────────────────────────────────────

    /// The thread is set up for the objects of the shell.
    pub struct Ready(bool);

    impl Ready {
        pub fn new() -> Self {
            // Else Windows itself asks the user to put a disc into an empty drive.
            unsafe { SetThreadErrorMode(SEM_FAILCRITICALERRORS, std::ptr::null_mut()) };
            Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.is_ok())
        }
    }

    impl Drop for Ready {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    struct Bitmap(HBITMAP);

    impl Drop for Bitmap {
        fn drop(&mut self) {
            let _ = unsafe { DeleteObject(self.0.into()) };
        }
    }

    // ── Icons ──────────────────────────────────────────────────────────────

    /// The icon of this very file.
    pub fn of_file(path: &Path, size: u32) -> Option<Vec<u8>> {
        match ending_of(path).as_str() {
            "lnk" => {
                let link = Link::read(path).ok()?;
                let target = link.target();
                let place = link.icon_place().or_else(|| target.as_ref().map(|(path, _)| path.clone()));
                if place.is_some_and(|place| is_on_network(&place)) {
                    // That drive is not asked: what the target is has to do.
                    return match target? {
                        (_, true) => of_folder(size),
                        (path, false) => of_ending(&ending_of(&path), size),
                    };
                }
            }
            "url" if icon_of_url(path).is_some_and(|place| is_on_network(&place)) => return None,
            _ => {}
        }
        of_path(path, size).ok()
    }

    fn of_path(path: &Path, size: u32) -> Result<Vec<u8>> {
        let name = wide(path.as_os_str());
        let item: IShellItemImageFactory = unsafe { SHCreateItemFromParsingName(PCWSTR(name.as_ptr()), None) }?;
        picture(&item, size)
    }

    /// That of an ordinary folder, such as the one of Windows itself.
    fn of_folder(size: u32) -> Option<Vec<u8>> {
        of_path(Path::new(&std::env::var_os("SystemRoot")?), size).ok()
    }

    /// The icon of all files with this ending. The shell takes the name for that of a file, and does not look for it.
    pub fn of_ending(ending: &str, size: u32) -> Option<Vec<u8>> {
        let drive = std::env::var("SystemDrive").unwrap_or_else(|_| "C:".into());
        let dot = if ending.is_empty() { "" } else { "." };
        let name = wide(OsStr::new(&format!("{drive}\\file{dot}{ending}")));
        let id = unsafe { SHSimpleIDListFromPath(PCWSTR(name.as_ptr())) };
        if id.is_null() {
            return None;
        }
        let item = unsafe { SHCreateItemFromIDList::<IShellItemImageFactory>(id) };
        unsafe { ILFree(Some(id)) };
        item.and_then(|item| picture(&item, size)).ok()
    }

    fn picture(item: &IShellItemImageFactory, size: u32) -> Result<Vec<u8>> {
        let size = SIZE { cx: size as i32, cy: size as i32 };
        let bitmap = Bitmap(unsafe { item.GetImage(size, SIIGBF_ICONONLY | SIIGBF_SCALEUP) }?);
        let (width, height, mut dots) = dots_of(&bitmap)?;
        to_rgba(&mut dots);
        png_of(width, height, &dots).ok_or_else(|| E_FAIL.into())
    }

    /// Blue, green, red and how much can be seen, from the top on.
    fn dots_of(bitmap: &Bitmap) -> Result<(u32, u32, Vec<u8>)> {
        const MOST: i32 = 1024;
        let mut about = BITMAP::default();
        let size = size_of::<BITMAP>() as i32;
        if unsafe { GetObjectW(bitmap.0.into(), size, Some((&raw mut about).cast())) } == 0 {
            return Err(E_FAIL.into());
        }
        let (width, height) = (about.bmWidth, about.bmHeight.abs());
        if !(1..=MOST).contains(&width) || !(1..=MOST).contains(&height) {
            return Err(E_FAIL.into());
        }
        let mut wanted = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // Less than nothing: the first line is the one at the top.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut dots = vec![0u8; width as usize * height as usize * 4];
        let lines = unsafe {
            let screen = GetDC(None);
            let lines = GetDIBits(screen, bitmap.0, 0, height as u32, Some(dots.as_mut_ptr().cast()), &mut wanted, DIB_RGB_COLORS);
            ReleaseDC(None, screen);
            lines
        };
        if lines == height {
            Ok((width as u32, height as u32, dots))
        } else {
            Err(E_FAIL.into())
        }
    }

    /// Windows keeps colours that are darker by how much can be seen through them, and blue first. A PNG has neither.
    pub(super) fn to_rgba(dots: &mut [u8]) {
        // Very old icons have no transparency at all.
        let is_solid = dots.chunks_exact(4).all(|dot| dot[3] == 0);
        for dot in dots.chunks_exact_mut(4) {
            dot.swap(0, 2);
            let seen = u32::from(dot[3]);
            if is_solid {
                dot[3] = 255;
            } else if seen > 0 && seen < 255 {
                for colour in &mut dot[..3] {
                    *colour = ((u32::from(*colour) * 255 + seen / 2) / seen).min(255) as u8;
                }
            }
        }
    }

    pub(super) fn png_of(width: u32, height: u32, dots: &[u8]) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, width, height);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().ok()?;
        writer.write_image_data(dots).ok()?;
        writer.finish().ok()?;
        Some(bytes)
    }

    // ── Shortcuts ──────────────────────────────────────────────────────────

    /// A shortcut as it was saved. Where it leads to is not looked for.
    struct Link(IShellLinkW);

    impl Link {
        fn read(path: &Path) -> Result<Self> {
            let name = wide(path.as_os_str());
            let link: IShellLinkW = unsafe { CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER) }?;
            unsafe { link.cast::<IPersistFile>()?.Load(PCWSTR(name.as_ptr()), STGM_READ) }?;
            Ok(Self(link))
        }

        /// Its path, and whether it was a folder when the shortcut was made. `None` for what has no path, such as a page of
        /// the settings, and for programs that Windows installs when they are first used: those only have a path for show.
        fn target(&self) -> Option<(PathBuf, bool)> {
            let flags = self.0.cast::<IShellLinkDataList>().and_then(|list| unsafe { list.GetFlags() }).unwrap_or(0);
            if flags & SLDF_HAS_DARWINID.0 as u32 != 0 {
                return None;
            }
            let mut letters = [0u16; LONGEST_PATH];
            let mut about = WIN32_FIND_DATAW::default();
            unsafe { self.0.GetPath(&mut letters, &mut about, 0) }.ok()?;
            let path = path_of(&letters);
            let is_folder = about.dwFileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0 || path.parent().is_none();
            path.is_absolute().then_some((path, is_folder))
        }

        /// The file that its icon is in, if it is not that of the target.
        fn icon_place(&self) -> Option<PathBuf> {
            let mut letters = [0u16; LONGEST_PATH];
            let mut number = 0;
            unsafe { self.0.GetIconLocation(&mut letters, &mut number) }.ok()?;
            Some(path_of(&letters)).filter(|place| !place.as_os_str().is_empty())
        }
    }

    /// The file that the icon of a shortcut to a web page is in.
    pub(super) fn icon_of_url(path: &Path) -> Option<PathBuf> {
        let mut bytes = Vec::new();
        File::open(path).ok()?.take(MOST_OF_URL).read_to_end(&mut bytes).ok()?;
        let text = String::from_utf8_lossy(&bytes);
        text.lines().find_map(|line| {
            let (key, value) = line.split_once('=')?;
            key.trim().eq_ignore_ascii_case("IconFile").then(|| PathBuf::from(value.trim()))
        })
    }

    pub fn is_package(_: &Path) -> bool {
        false
    }

    pub fn target(path: &Path) -> Option<Target> {
        if ending_of(path) != "lnk" {
            return None;
        }
        let (path, was_folder) = Link::read(path).ok()?.target()?;
        // A network drive is asked by what comes next, which tells the user about it.
        let is_folder = if is_on_network(&path) { was_folder } else { std::fs::metadata(&path).ok()?.is_dir() };
        Some(Target { path, is_folder })
    }
}

#[cfg(target_os = "macos")]
mod system {
    use std::path::Path;

    use objc2::rc::{autoreleasepool, Retained};
    use objc2::AnyThread;
    use objc2_app_kit::{NSBitmapImageFileType, NSBitmapImageRep, NSImage, NSWorkspace};
    use objc2_foundation::{NSDictionary, NSPoint, NSRect, NSSize, NSString};

    use super::Target;

    pub struct Ready;

    impl Ready {
        pub fn new() -> Self {
            Self
        }
    }

    pub fn of_file(path: &Path, size: u32) -> Option<Vec<u8>> {
        autoreleasepool(|_| picture(&NSWorkspace::sharedWorkspace().iconForFile(&NSString::from_str(&path.to_string_lossy())), size))
    }

    // The newer call is not there on macOS 10.
    #[allow(deprecated)]
    pub fn of_ending(ending: &str, size: u32) -> Option<Vec<u8>> {
        autoreleasepool(|_| picture(&NSWorkspace::sharedWorkspace().iconForFileType(&NSString::from_str(ending)), size))
    }

    pub fn is_package(path: &Path) -> bool {
        autoreleasepool(|_| NSWorkspace::sharedWorkspace().isFilePackageAtPath(&NSString::from_str(&path.to_string_lossy())))
    }

    /// An icon has several sizes: this is the one that fits best.
    fn picture(image: &NSImage, size: u32) -> Option<Vec<u8>> {
        let mut place = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(f64::from(size), f64::from(size)));
        let fitting = unsafe { image.CGImageForProposedRect_context_hints(&mut place, None, None) }?;
        let dots: Retained<NSBitmapImageRep> = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &fitting);
        let bytes = unsafe { dots.representationUsingType_properties(NSBitmapImageFileType::PNG, &NSDictionary::new()) }?;
        Some(bytes.to_vec())
    }

    /// Links are followed by the system itself here.
    pub fn target(_: &Path) -> Option<Target> {
        None
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod system {
    use std::path::Path;

    use super::Target;

    pub struct Ready;

    impl Ready {
        pub fn new() -> Self {
            Self
        }
    }

    pub fn of_file(_: &Path, _: u32) -> Option<Vec<u8>> {
        None
    }

    pub fn of_ending(_: &str, _: u32) -> Option<Vec<u8>> {
        None
    }

    pub fn is_package(_: &Path) -> bool {
        false
    }

    pub fn target(_: &Path) -> Option<Target> {
        None
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::Arc;
    use std::time::Instant;

    use super::*;

    #[test]
    fn only_some_kinds_have_icons_of_their_own() {
        let own = if cfg!(target_os = "macos") { "Notes.app" } else { "Setup.EXE" };
        assert!(has_own(Path::new(own)));
        assert!(!has_own(Path::new("a.stp")));
        assert!(!has_own(Path::new("exe")));
        assert_eq!(ending_of(Path::new("a.tar.GZ")), "gz");
        assert_eq!(ending_of(Path::new(&format!("a.{}", "x".repeat(40)))), "");
    }

    #[test]
    fn only_a_mac_takes_a_folder_for_one_thing() {
        let folder = tempfile::tempdir().unwrap();
        let named = |name: &str| {
            let path = folder.path().join(name);
            std::fs::create_dir(&path).unwrap();
            tauri::async_runtime::block_on(is_package(path))
        };
        assert_eq!(named("Notes.app"), cfg!(target_os = "macos"));
        assert!(!named("version 1.2"));
        assert!(!named("Job"));
    }

    #[test]
    fn what_is_in_an_archive_or_without_a_folder_is_not_looked_at() {
        let folder = tempfile::tempdir().unwrap();
        let archive = folder.path().join("a.zip");
        std::fs::write(&archive, b"").unwrap();
        assert!(!is_near(&archive.join("setup.exe")));
        assert!(is_near(&folder.path().join("setup.exe")));
        assert!(!is_near(Path::new("setup.exe")));
        #[cfg(windows)]
        assert!(!is_near(Path::new(r"\\server\share\setup.exe")));
    }

    #[test]
    fn a_few_threads_do_all_and_nobody_waits_long() {
        let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let work = || {
            let (now, most) = (now.clone(), most.clone());
            move || {
                most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                std::thread::sleep(Duration::from_millis(30));
                now.fetch_sub(1, Ordering::SeqCst);
                7
            }
        };
        tauri::async_runtime::block_on(async {
            let all: Vec<_> = (0..12).map(|_| tauri::async_runtime::spawn(beside(Duration::from_secs(20), work()))).collect();
            for one in all {
                assert_eq!(one.await.unwrap(), 7);
            }
            let started = Instant::now();
            let late = beside(Duration::from_millis(50), || {
                std::thread::sleep(Duration::from_millis(600));
                7
            });
            assert_eq!(late.await, 0);
            assert!(started.elapsed() < Duration::from_millis(500));
        });
        assert!(most.load(Ordering::SeqCst) <= MOST_THREADS);
    }

    #[cfg(windows)]
    mod on_windows {
        use windows::core::{Interface, HSTRING};
        use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER};
        use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};

        use super::*;

        fn read(bytes: &[u8]) -> (u32, u32, Vec<u8>) {
            let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().unwrap();
            let mut dots = vec![0; reader.output_buffer_size().unwrap()];
            let about = reader.next_frame(&mut dots).unwrap();
            assert_eq!(about.color_type, png::ColorType::Rgba);
            (about.width, about.height, dots)
        }

        fn has_picture(bytes: &[u8], size: u32) -> bool {
            let (width, height, dots) = read(bytes);
            let seen = dots.chunks_exact(4).filter(|dot| dot[3] > 0).count();
            (width, height) == (size, size) && seen > (size * size / 10) as usize
        }

        fn notepad() -> PathBuf {
            PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join(r"System32\notepad.exe")
        }

        /// Runs as the command does, on a thread that is set up for it.
        fn run<T: Default + Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
            tauri::async_runtime::block_on(beside(Duration::from_secs(20), work))
        }

        fn shortcut(at: &Path, to: &Path, icon: Option<&str>) {
            let (at, to, icon) = (HSTRING::from(at.as_os_str()), HSTRING::from(to.as_os_str()), icon.map(HSTRING::from));
            let is_made = run(move || {
                let make = || -> windows::core::Result<()> {
                    unsafe {
                        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                        link.SetPath(&to)?;
                        if let Some(icon) = icon {
                            link.SetIconLocation(&icon, 0)?;
                        }
                        link.cast::<IPersistFile>()?.Save(&at, true)
                    }
                };
                make().is_ok()
            });
            assert!(is_made);
        }

        #[test]
        fn a_png_has_the_colours_of_the_icon() {
            let mut dots = vec![0, 0, 255, 255, 64, 0, 0, 128, 0, 0, 0, 0, 1, 2, 3, 255];
            system::to_rgba(&mut dots);
            assert_eq!(dots, [255, 0, 0, 255, 0, 0, 128, 128, 0, 0, 0, 0, 3, 2, 1, 255]);
            assert_eq!(read(&system::png_of(2, 2, &dots).unwrap()), (2, 2, dots));
            let mut old = vec![1, 2, 3, 0];
            system::to_rgba(&mut old);
            assert_eq!(old, [3, 2, 1, 255]);
        }

        #[test]
        fn a_program_has_its_own_icon_in_every_size() {
            for size in [16, 20, 32, 48, 128, 256] {
                let bytes = run(move || icon(&notepad(), size));
                assert!(has_picture(&bytes, size), "{size}");
            }
            assert_ne!(run(|| icon(&notepad(), 48)), run(|| icon(Path::new("any.exe"), 48)));
        }

        #[test]
        fn a_kind_has_an_icon_without_a_file() {
            for name in ["any.exe", "any.dll", "any.nobodyknowsthis", "any", "any.lnk"] {
                assert!(has_picture(&run(move || icon(Path::new(name), 48)), 48), "{name}");
            }
            assert_ne!(run(|| icon(Path::new("any.exe"), 48)), run(|| icon(Path::new("any.dll"), 48)));
            // That server is not asked for it.
            let started = Instant::now();
            assert!(has_picture(&run(|| icon(Path::new(r"\\no-such-server\share\a.exe"), 48)), 48));
            assert!(started.elapsed() < Duration::from_secs(1));
        }

        #[test]
        fn a_shortcut_has_the_icon_of_its_target_and_leads_to_it() {
            let folder = tempfile::tempdir().unwrap();
            let at = |name: &str| folder.path().join(name);
            shortcut(&at("program.lnk"), &notepad(), None);
            shortcut(&at("folder.lnk"), folder.path(), None);
            shortcut(&at("gone.lnk"), &at("gone.pdf"), None);
            shortcut(&at("far.lnk"), &notepad(), Some(r"\\no-such-server\share\a.ico"));
            let (program, to_folder, gone, far) = (at("program.lnk"), at("folder.lnk"), at("gone.lnk"), at("far.lnk"));
            let same = program.clone();
            let target = run(move || system::target(&same)).unwrap();
            assert!(target.path.as_os_str().eq_ignore_ascii_case(notepad().as_os_str()) && !target.is_folder);
            let bytes = run(move || icon(&program, 48));
            assert!(has_picture(&bytes, 48));
            assert_ne!(bytes, run(|| icon(Path::new("any.lnk"), 48)));
            let same = to_folder.clone();
            assert!(run(move || system::target(&same)).is_some_and(|target| target.is_folder));
            assert!(has_picture(&run(move || icon(&to_folder, 48)), 48));
            let same = gone.clone();
            assert_eq!(run(move || system::target(&same)), None);
            assert!(has_picture(&run(move || icon(&gone, 48)), 48));
            let started = Instant::now();
            assert!(has_picture(&run(move || icon(&far, 48)), 48));
            assert!(started.elapsed() < Duration::from_secs(1));
        }

        #[test]
        fn a_shortcut_to_a_page_tells_where_its_icon_is() {
            let folder = tempfile::tempdir().unwrap();
            let path = folder.path().join("a.url");
            std::fs::write(&path, "[InternetShortcut]\r\nURL=https://example.org\r\nIconFile=\\\\server\\a.ico\r\nIconIndex=0\r\n").unwrap();
            assert_eq!(system::icon_of_url(&path), Some(r"\\server\a.ico".into()));
        }
    }
}
