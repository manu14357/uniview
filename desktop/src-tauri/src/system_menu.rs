//! The menu that Windows has for files, with all that other programs put into it, and the window of the system for sharing.
//! Those programs run inside of ours while the menu is open. Each menu has a thread and a hidden window of its own, so that
//! a slow one of them holds up the menu, and never the window of the app.

use std::path::{Path, PathBuf};

/// What the menu is for, and where it opens: in points of the screen, from the corner of the window on.
#[cfg_attr(not(windows), allow(dead_code))]
struct Ask {
    paths: Vec<PathBuf>,
    is_background: bool,
    is_extended: bool,
    window: isize,
    x: i32,
    y: i32,
}

/// Opens the menu of Windows for files of one folder, or for a folder itself, as if the free space in it was clicked. The
/// point is one of the page. Gives `rename` if the user chose that: the page has its own way to do it. Everything else is
/// done by Windows. On other systems there is no such menu.
#[tauri::command]
pub async fn system_menu(
    window: tauri::WebviewWindow,
    paths: Vec<PathBuf>,
    x: f64,
    y: f64,
    is_background: Option<bool>,
    is_extended: Option<bool>,
) -> Result<Option<String>, String> {
    crate::remote::refuse_any(&paths)?;
    let scale = window.scale_factor().unwrap_or(1.0);
    #[cfg(windows)]
    let own = window.hwnd().map_or(0, |window| window.0 as isize);
    #[cfg(not(windows))]
    let own = 0;
    system::menu(Ask {
        paths,
        is_background: is_background.unwrap_or(false),
        is_extended: is_extended.unwrap_or(false),
        window: own,
        x: (x * scale).round() as i32,
        y: (y * scale).round() as i32,
    })
    .await
}

/// Opens the window of the system that offers files to mail, to a phone, to devices nearby and to other programs.
#[tauri::command]
pub async fn share_sheet(window: tauri::WebviewWindow, paths: Vec<PathBuf>) -> Result<(), String> {
    if paths.is_empty() {
        return Err("Choose the files to share first.".into());
    }
    crate::remote::refuse_any(&paths)?;
    let paths = crate::beside(move || paths.iter().map(|path| crate::archive::real(path)).collect::<Result<Vec<_>, _>>()).await??;
    system::share(window, paths).await
}

#[cfg_attr(not(windows), allow(dead_code))]
fn name_of(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
}

/// The folder that all of the files are in, or `None` for drives.
#[cfg_attr(not(windows), allow(dead_code))]
fn folder_of(paths: &[PathBuf]) -> Result<Option<&Path>, String> {
    let Some((first, others)) = paths.split_first() else { return Err("Nothing is selected.".into()) };
    if let Some(path) = paths.iter().find(|path| !path.is_absolute()) {
        return Err(format!("“{}” is not a whole path, from the drive on.", path.display()));
    }
    let folder = first.parent();
    // Windows does not tell large letters from small ones.
    let is_same = |other: &PathBuf| match (other.parent(), folder) {
        (Some(other), Some(folder)) => other == folder || other.as_os_str().eq_ignore_ascii_case(folder.as_os_str()),
        (other, folder) => other == folder,
    };
    if !others.iter().all(is_same) {
        return Err("These files are in several folders. Windows only has a menu for files of one folder.".into());
    }
    Ok(folder)
}

#[cfg(windows)]
mod system {
    use std::cell::RefCell;
    use std::os::windows::ffi::OsStrExt;
    use std::path::{Path, PathBuf};
    use std::ptr::{null_mut, without_provenance};
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    use windows::core::{factory, w, IUnknown, Interface, BOOL, HSTRING, PCSTR, PCWSTR, PSTR};
    use windows::ApplicationModel::DataTransfer::{DataRequestedEventArgs, DataTransferManager};
    use windows::Foundation::TypedEventHandler;
    use windows::Storage::{IStorageItem, StorageFile, StorageFolder};
    use windows::Win32::Foundation::{E_FAIL, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::ClientToScreen;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        IContextMenu, IContextMenu2, IContextMenu3, IDataTransferManagerInterop, ILFree, IShellFolder, SHBindToObject, SHBindToParent,
        SHCreateThreadRef, SHParseDisplayName, SHSetThreadRef, CMF_CANRENAME, CMF_EXTENDEDVERBS, CMF_ITEMMENU, CMF_NORMAL, CMIC_MASK_PTINVOKE,
        CMINVOKECOMMANDINFOEX, GCS_VERBW, SEE_MASK_UNICODE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW, EnumThreadWindows, GetForegroundWindow,
        IsWindowVisible, MsgWaitForMultipleObjectsEx, PeekMessageW, PostMessageW, RegisterClassW, SetForegroundWindow, TrackPopupMenuEx,
        TranslateMessage, HMENU, MSG, MWMO_INPUTAVAILABLE, PM_REMOVE, QS_ALLINPUT, SW_SHOWNORMAL, TPM_RETURNCMD, TPM_RIGHTBUTTON, WM_DRAWITEM,
        WM_INITMENUPOPUP, WM_MEASUREITEM, WM_MENUCHAR, WM_NULL, WNDCLASSW, WS_EX_TOOLWINDOW, WS_POPUP,
    };
    use windows_collections::IIterable;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;

    use super::{folder_of, name_of, Ask};
    use crate::archive;

    type Answer = Result<Option<String>, String>;

    const NOT_SHOWN: &str = "Windows could not show its menu for this. Try again.";
    const NOT_SHARED: &str = "Windows could not open its window for sharing.";

    /// The numbers that the commands of the menu can have. 0 is for no choice.
    const FIRST: u32 = 1;
    const LAST: u32 = 0x7FFF;

    fn wide(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    }

    // ── What is given back at the end ──────────────────────────────────────

    /// The thread is set up for the objects of other programs.
    struct Ole;

    impl Ole {
        fn start() -> windows::core::Result<Self> {
            unsafe { OleInitialize(None) }.map(|()| Self)
        }
    }

    impl Drop for Ole {
        fn drop(&mut self) {
            unsafe { OleUninitialize() };
        }
    }

    /// The window that the menu belongs to. It is never seen; what a command shows opens near it.
    struct Hidden(HWND);

    impl Hidden {
        fn new(at: POINT) -> windows::core::Result<Self> {
            const CLASS: PCWSTR = w!("UniViewSystemMenu");
            unsafe {
                let program = GetModuleHandleW(PCWSTR::null())?.into();
                let class = WNDCLASSW { lpfnWndProc: Some(hear), hInstance: program, lpszClassName: CLASS, ..Default::default() };
                // Only the first menu makes it. Without it there is no window, and that is told.
                RegisterClassW(&class);
                CreateWindowExW(WS_EX_TOOLWINDOW, CLASS, CLASS, WS_POPUP, at.x, at.y, 0, 0, None, None, Some(program), None).map(Self)
            }
        }
    }

    impl Drop for Hidden {
        fn drop(&mut self) {
            let _ = unsafe { DestroyWindow(self.0) };
        }
    }

    struct Popup(HMENU);

    impl Drop for Popup {
        fn drop(&mut self) {
            let _ = unsafe { DestroyMenu(self.0) };
        }
    }

    /// Files as the shell names them.
    #[derive(Default)]
    struct Ids(Vec<*mut ITEMIDLIST>);

    impl Ids {
        fn of(paths: &[PathBuf]) -> Result<Self, String> {
            let mut ids = Self::default();
            for path in paths {
                let name = wide(path);
                let mut id = null_mut();
                let is_there = unsafe { SHParseDisplayName(PCWSTR(name.as_ptr()), None, &mut id, 0, None) }.is_ok();
                if !is_there || id.is_null() {
                    return Err(format!("“{}” is not there any more, or its drive is not connected.", name_of(path)));
                }
                ids.0.push(id);
            }
            Ok(ids)
        }
    }

    impl Drop for Ids {
        fn drop(&mut self) {
            for id in &self.0 {
                unsafe { ILFree(Some(id.cast_const())) };
            }
        }
    }

    // ── What the menu asks for while it is open ────────────────────────────

    /// Entries with pictures, and submenus that are only filled when they open, are made by who put them into the menu.
    #[derive(Clone)]
    enum Drawn {
        Two(IContextMenu2),
        Three(IContextMenu3),
    }

    thread_local! {
        static OPEN: RefCell<Option<Drawn>> = const { RefCell::new(None) };
    }

    struct Opened;

    impl Opened {
        fn new(menu: &IContextMenu) -> Self {
            let drawn = menu.cast().map(Drawn::Three).or_else(|_| menu.cast().map(Drawn::Two)).ok();
            OPEN.with(|open| *open.borrow_mut() = drawn);
            Self
        }
    }

    impl Drop for Opened {
        fn drop(&mut self) {
            // Let go of it only after it is out of its place: that can lead to `hear` again.
            let drawn = OPEN.with(|open| open.borrow_mut().take());
            drop(drawn);
        }
    }

    unsafe extern "system" fn hear(window: HWND, message: u32, word: WPARAM, long: LPARAM) -> LRESULT {
        if matches!(message, WM_INITMENUPOPUP | WM_DRAWITEM | WM_MEASUREITEM | WM_MENUCHAR) {
            let drawn = OPEN.try_with(|open| open.borrow().clone()).ok().flatten();
            let mut answer = LRESULT(0);
            let is_done = match drawn {
                Some(Drawn::Three(menu)) => unsafe { menu.HandleMenuMsg2(message, word, long, Some(&mut answer)) }.is_ok(),
                Some(Drawn::Two(menu)) => unsafe { menu.HandleMenuMsg(message, word, long) }.is_ok(),
                None => false,
            };
            if is_done {
                return answer;
            }
        }
        unsafe { DefWindowProcW(window, message, word, long) }
    }

    // ── The menu ───────────────────────────────────────────────────────────

    enum Choice {
        Nothing,
        /// The name of a command that the page does.
        Own(&'static str),
        /// Something was started, and this is what became of it so far.
        Started(Result<(), String>),
    }

    fn menu_for(window: HWND, ask: &Ask, ids: &Ids) -> windows::core::Result<IContextMenu> {
        let first = ids.0.first().copied().ok_or(E_FAIL)?;
        if ask.is_background {
            let folder: IShellFolder = unsafe { SHBindToObject(None, first, None) }?;
            return unsafe { folder.CreateViewObject(window) };
        }
        let mut folder: Option<IShellFolder> = None;
        // Seen from the folder, each is only the last piece. These are inside of the whole ones.
        let mut pieces: Vec<*const ITEMIDLIST> = Vec::new();
        for id in &ids.0 {
            let mut piece = null_mut();
            let parent: IShellFolder = unsafe { SHBindToParent(*id, Some(&mut piece)) }?;
            pieces.push(piece);
            folder.get_or_insert(parent);
        }
        let folder = folder.ok_or(E_FAIL)?;
        unsafe { folder.GetUIObjectOf(window, &pieces, None) }
    }

    /// The name that programs know a command by, such as `delete`. Many have none.
    fn verb_of(menu: &IContextMenu, number: u32) -> String {
        let mut word = [0u16; 128];
        // One less, so that there is an end in any case.
        let room = word.len() as u32 - 1;
        match unsafe { menu.GetCommandString(number as usize, GCS_VERBW, None, PSTR(word.as_mut_ptr().cast()), room) } {
            Ok(()) => text_of(&word),
            Err(_) => String::new(),
        }
    }

    pub(super) fn text_of(letters: &[u16]) -> String {
        String::from_utf16_lossy(letters.split(|letter| *letter == 0).next().unwrap_or_default())
    }

    fn start(menu: &IContextMenu, number: u32, window: HWND, folder: &Path, at: POINT) -> Result<(), String> {
        /// The user said no to a question of the command.
        const ENDED_BY_USER: [u32; 3] = [0x8007_04C7, 0x8000_4004, 0x8027_0000];
        let folder = wide(folder);
        // A small number in place of a name.
        let about = CMINVOKECOMMANDINFOEX {
            cbSize: size_of::<CMINVOKECOMMANDINFOEX>() as u32,
            fMask: SEE_MASK_UNICODE | CMIC_MASK_PTINVOKE,
            hwnd: window,
            lpVerb: PCSTR(without_provenance(number as usize)),
            lpVerbW: PCWSTR(without_provenance(number as usize)),
            lpDirectoryW: PCWSTR(folder.as_ptr()),
            nShow: SW_SHOWNORMAL.0,
            ptInvoke: at,
            ..Default::default()
        };
        match unsafe { menu.InvokeCommand((&raw const about).cast()) } {
            Err(error) if !ENDED_BY_USER.contains(&(error.code().0 as u32)) => Err(format!("Windows could not do that: {}", error.message())),
            _ => Ok(()),
        }
    }

    fn show(ask: &Ask, window: HWND, at: POINT) -> Result<Choice, String> {
        let first = ask.paths.first().ok_or("Nothing is selected.")?;
        let folder = if ask.is_background { Some(first.as_path()) } else { folder_of(&ask.paths)? };
        if ask.is_background && ask.paths.len() > 1 {
            return Err("Only one folder can be opened at a time.".into());
        }
        if ask.paths.iter().any(|path| archive::may_be_inside(path) && archive::split(path).is_some()) {
            return Err("Windows has no menu for what is inside of an archive. Extract it first.".into());
        }
        let ids = Ids::of(&ask.paths)?;
        let not_shown = |_| NOT_SHOWN.to_string();
        let menu = menu_for(window, ask, &ids).map_err(not_shown)?;
        let popup = Popup(unsafe { CreatePopupMenu() }.map_err(not_shown)?);
        let mut flags = if ask.is_background { CMF_NORMAL } else { CMF_ITEMMENU | CMF_CANRENAME };
        if ask.is_extended {
            flags |= CMF_EXTENDEDVERBS;
        }
        unsafe { menu.QueryContextMenu(popup.0, 0, FIRST, LAST, flags) }.ok().map_err(not_shown)?;
        let chosen = {
            let _opened = Opened::new(&menu);
            unsafe {
                // A click beside the menu only closes it if its window is the one in front.
                let _ = SetForegroundWindow(window);
                let chosen = TrackPopupMenuEx(popup.0, (TPM_RETURNCMD | TPM_RIGHTBUTTON).0, at.x, at.y, window, None).0;
                let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
                // Back to the app, if the user did not go elsewhere.
                if GetForegroundWindow() == window {
                    let _ = SetForegroundWindow(HWND(ask.window as *mut _));
                }
                chosen
            }
        };
        let Some(number) = u32::try_from(chosen).ok().and_then(|chosen| chosen.checked_sub(FIRST)) else { return Ok(Choice::Nothing) };
        // These two are done by the page, which can undo them.
        for own in ["rename", "delete"] {
            if verb_of(&menu, number).eq_ignore_ascii_case(own) {
                return Ok(Choice::Own(own));
            }
        }
        // A drive is in no folder.
        Ok(Choice::Started(start(&menu, number, window, folder.unwrap_or(first), at)))
    }

    // ── After the menu ─────────────────────────────────────────────────────

    /// Counts who still needs this thread: windows that a command opened on threads of its own, such as the properties.
    struct Held {
        count: &'static AtomicI32,
        /// With nobody else.
        usual: i32,
        own: Option<IUnknown>,
    }

    impl Held {
        fn new() -> Self {
            // These four bytes stay: another program may only let go when the thread is long gone.
            let count: &'static AtomicI32 = Box::leak(Box::new(AtomicI32::new(0)));
            let mut own = None;
            unsafe {
                if SHCreateThreadRef(count.as_ptr(), &mut own).is_ok() {
                    let _ = SHSetThreadRef(own.as_ref());
                }
            }
            Self { count, usual: count.load(Ordering::SeqCst), own }
        }

        fn is_needed(&self) -> bool {
            self.count.load(Ordering::SeqCst) > self.usual
        }
    }

    impl Drop for Held {
        fn drop(&mut self) {
            if self.own.is_some() {
                let _ = unsafe { SHSetThreadRef(None) };
            }
        }
    }

    /// Whether something that can be seen was opened by this thread.
    fn has_windows() -> bool {
        unsafe extern "system" fn see(window: HWND, found: LPARAM) -> BOOL {
            let is_seen = unsafe { IsWindowVisible(window) }.as_bool();
            if is_seen {
                unsafe { *(found.0 as *mut bool) = true };
            }
            (!is_seen).into()
        }
        let mut found = false;
        let _ = unsafe { EnumThreadWindows(GetCurrentThreadId(), Some(see), LPARAM(&raw mut found as isize)) };
        found
    }

    /// Lets the windows and objects of this thread work, for a moment.
    fn pump() {
        unsafe {
            MsgWaitForMultipleObjectsEx(None, 200, QS_ALLINPUT, MWMO_INPUTAVAILABLE);
            let mut message = MSG::default();
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
    }

    /// Some commands only begin now, and need this thread for it. Not all of them tell.
    fn stay(held: &Held) {
        const ALWAYS: Duration = Duration::from_secs(60);
        const LONGEST: Duration = Duration::from_secs(60 * 60);
        let started = Instant::now();
        while started.elapsed() < ALWAYS || has_windows() || (held.is_needed() && started.elapsed() < LONGEST) {
            pump();
        }
    }

    fn run(ask: &Ask, tell: impl FnOnce(Answer)) {
        let mut at = POINT { x: ask.x, y: ask.y };
        let _ = unsafe { ClientToScreen(HWND(ask.window as *mut _), &mut at) };
        let Ok(_ole) = Ole::start() else { return tell(Err(NOT_SHOWN.into())) };
        let Ok(window) = Hidden::new(at) else { return tell(Err(NOT_SHOWN.into())) };
        let held = Held::new();
        match show(ask, window.0, at) {
            Ok(Choice::Nothing) => tell(Ok(None)),
            Ok(Choice::Own(word)) => tell(Ok(Some(word.into()))),
            Ok(Choice::Started(done)) => {
                tell(done.map(|()| None));
                stay(&held);
            }
            Err(reason) => tell(Err(reason)),
        }
    }

    pub async fn menu(ask: Ask) -> Answer {
        let (tell, mut told) = tauri::async_runtime::channel(1);
        let work = move || {
            run(&ask, |answer| {
                let _ = tell.try_send(answer);
            })
        };
        if std::thread::Builder::new().name("system menu".into()).spawn(work).is_err() {
            return Err(NOT_SHOWN.into());
        }
        told.recv().await.unwrap_or_else(|| Err(NOT_SHOWN.into()))
    }

    // ── Sharing ────────────────────────────────────────────────────────────

    /// Files and folders as the window for sharing takes them.
    struct Items(Vec<Option<IStorageItem>>);

    // Windows lets every thread use these objects; the library only says so of some.
    unsafe impl Send for Items {}

    impl Items {
        fn of(paths: &[PathBuf]) -> Result<Self, String> {
            let item = |path: &PathBuf| -> windows::core::Result<IStorageItem> {
                let name = HSTRING::from(path.as_path().as_os_str());
                if path.is_dir() {
                    StorageFolder::GetFolderFromPathAsync(&name)?.join()?.cast()
                } else {
                    StorageFile::GetFileFromPathAsync(&name)?.join()?.cast()
                }
            };
            let items = paths.iter().map(|path| item(path).map(Some).map_err(|_| format!("Windows cannot share “{}”.", name_of(path))));
            items.collect::<Result<Vec<_>, _>>().map(Self)
        }

        fn all(&self) -> IIterable<IStorageItem> {
            self.0.clone().into()
        }
    }

    /// Only the thread of the window may do this.
    fn open_share(window: HWND, items: Items, title: HSTRING) -> windows::core::Result<()> {
        /// Who gives the files to the window for sharing. There is only one at a time.
        static GIVER: Mutex<Option<i64>> = Mutex::new(None);
        let interop: IDataTransferManagerInterop = factory::<DataTransferManager, IDataTransferManagerInterop>()?;
        let manager: DataTransferManager = unsafe { interop.GetForWindow(window) }?;
        let giver = TypedEventHandler::<DataTransferManager, DataRequestedEventArgs>::new(move |_, asked| {
            let data = asked.ok()?.Request()?.Data()?;
            data.Properties()?.SetTitle(&title)?;
            data.SetStorageItemsReadOnly(&items.all())
        });
        let before = GIVER.lock().unwrap().take();
        if let Some(before) = before {
            let _ = manager.RemoveDataRequested(before);
        }
        let now = manager.DataRequested(&giver)?;
        *GIVER.lock().unwrap() = Some(now);
        unsafe { interop.ShowShareUIForWindow(window) }
    }

    pub async fn share(window: tauri::WebviewWindow, paths: Vec<PathBuf>) -> Result<(), String> {
        let title = match paths.as_slice() {
            [path] => name_of(path),
            _ => format!("{} items", paths.len()),
        };
        let items = crate::beside(move || Items::of(&paths)).await??;
        let own = window.hwnd().map_err(|_| NOT_SHARED)?.0 as isize;
        let (tell, mut told) = tauri::async_runtime::channel(1);
        let work = move || {
            let done = open_share(HWND(own as *mut _), items, HSTRING::from(title));
            let _ = tell.try_send(done.map_err(|_| NOT_SHARED.to_string()));
        };
        window.run_on_main_thread(work).map_err(|_| NOT_SHARED)?;
        told.recv().await.unwrap_or_else(|| Err(NOT_SHARED.into()))
    }
}

#[cfg(not(windows))]
mod system {
    use std::path::PathBuf;

    use super::Ask;

    /// The page does not offer it here.
    pub async fn menu(_: Ask) -> Result<Option<String>, String> {
        Ok(None)
    }

    #[cfg(not(target_os = "macos"))]
    pub async fn share(_: tauri::WebviewWindow, _: Vec<PathBuf>) -> Result<(), String> {
        Err("There is no window for sharing on this system.".into())
    }

    #[cfg(target_os = "macos")]
    pub async fn share(window: tauri::WebviewWindow, paths: Vec<PathBuf>) -> Result<(), String> {
        const NOT_SHARED: &str = "The window for sharing could not be opened.";
        let (tell, mut told) = tauri::async_runtime::channel(1);
        let own = window.clone();
        let work = move || {
            let done = own.ns_view().map_err(|_| NOT_SHARED.to_string());
            let _ = tell.try_send(done.map(|view| unsafe { open_share(view, &paths) }));
        };
        window.run_on_main_thread(work).map_err(|_| NOT_SHARED)?;
        told.recv().await.unwrap_or_else(|| Err(NOT_SHARED.into()))
    }

    /// Only the main thread may do this. `view` is the content of the window.
    #[cfg(target_os = "macos")]
    unsafe fn open_share(view: *mut std::ffi::c_void, paths: &[PathBuf]) {
        use objc2::rc::Retained;
        use objc2::runtime::AnyObject;
        use objc2::AnyThread;
        use objc2_app_kit::{NSSharingServicePicker, NSView};
        use objc2_foundation::{NSArray, NSPoint, NSRect, NSRectEdge, NSSize, NSString, NSURL};

        let view = unsafe { &*view.cast::<NSView>() };
        let files: Vec<Retained<AnyObject>> =
            paths.iter().map(|path| NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy())).into()).collect();
        let picker = unsafe { NSSharingServicePicker::initWithItems(NSSharingServicePicker::alloc(), &NSArray::from_retained_slice(&files)) };
        // In the middle of the window.
        let size = view.bounds().size;
        let place = NSRect::new(NSPoint::new(size.width / 2.0, size.height / 2.0), NSSize::new(1.0, 1.0));
        picker.showRelativeToRect_ofView_preferredEdge(place, view, NSRectEdge::MinY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_files_have_to_be_in_one_folder() {
        let root = tempfile::tempdir().unwrap().path().to_path_buf();
        let paths = |names: &[&str]| names.iter().map(|name| root.join(name)).collect::<Vec<_>>();
        assert_eq!(folder_of(&paths(&["a.stp", "b.stp"])), Ok(Some(root.as_path())));
        assert!(folder_of(&paths(&["a.stp", "sub/b.stp"])).unwrap_err().contains("several folders"));
        assert!(folder_of(&[PathBuf::from("a.stp")]).unwrap_err().contains("whole path"));
        assert!(folder_of(&[]).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn large_and_small_letters_are_the_same_folder() {
        let paths = ["C:\\Work\\a.stp", "c:\\work\\b.stp"].map(PathBuf::from);
        assert_eq!(folder_of(&paths), Ok(Some(Path::new("C:\\Work"))));
        let drives = ["C:\\", "D:\\"].map(PathBuf::from);
        assert_eq!(folder_of(&drives), Ok(None));
        assert!(folder_of(&["C:\\", "C:\\a"].map(PathBuf::from)).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn reads_a_word_up_to_its_end() {
        assert_eq!(system::text_of(&[114, 101, 110, 0, 120]), "ren");
        assert_eq!(system::text_of(&[]), "");
    }
}
