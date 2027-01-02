//! The search from everywhere: keys that work in all programs open a small window in the middle of the screen, which
//! finds programs, files and folders. The window stays there hidden, so that it comes at once.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::background::{self, Background};
use crate::folders::{self, Entry};

pub const LABEL: &str = "finder";
/// As the page writes keys. There `Ctrl` is Command on a Mac, where the same keys belong to the Finder.
pub const USUAL_KEYS: &str = if cfg!(target_os = "macos") { "Control+Alt+Space" } else { "Ctrl+Alt+Space" };

const WIDTH: f64 = 760.0;
const HEIGHT: f64 = 520.0;
/// The first window comes before this one is made.
const LATE: Duration = Duration::from_secs(3);
/// Going from one part of a window to another also tells of a lost focus.
const AWAY: Duration = Duration::from_millis(80);
/// Folders in the start menu are not deeper.
const DEEPEST: usize = 5;

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Page {
    None,
    Drawing { is_wanted: bool },
    Ready,
}

pub struct Finder {
    page: Mutex<Page>,
    /// The keys that the system gives to this app now.
    listens: Mutex<Option<Shortcut>>,
    problem: Mutex<String>,
    /// The settings wait for new keys: the next press is meant for them.
    is_held: AtomicBool,
}

/// Call this once at the start, before the first window.
pub fn manage(app: &AppHandle) {
    app.manage(Finder { page: Mutex::new(Page::None), listens: Mutex::default(), problem: Mutex::default(), is_held: AtomicBool::new(false) });
}

/// Listens to the keys, if the user wants it.
pub fn begin(app: &AppHandle) {
    let kept = app.state::<Background>().kept();
    if !kept.finds {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(problem) = listen(&app, &kept.finder_keys) {
            *held(&app.state::<Finder>().problem) = problem;
        }
        std::thread::sleep(LATE);
        if app.state::<Background>().kept().finds {
            make(&app, false);
        }
    });
}

pub fn problem(app: &AppHandle) -> String {
    held(&app.state::<Finder>().problem).clone()
}

// ── Keys ───────────────────────────────────────────────────────────────────

/// Keys as the system takes them. Says why some are better left to other programs.
fn shortcut_of(keys: &str, is_mac: bool) -> Result<Shortcut, String> {
    let (held, key) = keys.rsplit_once('+').unwrap_or(("", keys));
    let held: Vec<&str> = held.split('+').filter(|name| !name.is_empty()).collect();
    if keys == "Alt+F4" || (held == ["Ctrl"] && is_mac && matches!(key, "Space" | "Tab")) {
        return Err("The system needs these keys itself. Choose others.".into());
    }
    let strong = held.iter().filter(|name| **name != "Shift").count();
    let is_lonely = key == "Space" || (key.len() > 1 && key.starts_with('F') && key[1..].chars().all(|letter| letter.is_ascii_digit()));
    // With one key held these are commands in nearly every program, such as for copying.
    if strong == 0 || (strong == 1 && held.len() == 1 && !is_lonely && held != ["Meta"]) {
        return Err("Other programs use these keys for themselves. Hold two keys with a third one, such as Ctrl and Alt with a letter.".into());
    }
    let names = held.iter().map(|name| match *name {
        "Ctrl" if is_mac => "Command",
        "Ctrl" | "Control" => "Control",
        "Meta" => "Super",
        other => other,
    });
    let text = names.chain([key]).collect::<Vec<_>>().join("+");
    text.parse().map_err(|_| "These keys cannot be used everywhere. Choose others.".to_string())
}

/// Takes these keys from now on. Those before stay until the system gave the new ones.
fn listen(app: &AppHandle, keys: &str) -> Result<(), String> {
    let wanted = shortcut_of(keys, cfg!(target_os = "macos"))?;
    let finder = app.state::<Finder>();
    let mut listens = held(&finder.listens);
    if *listens == Some(wanted) {
        return Ok(());
    }
    let taken = app.global_shortcut().on_shortcut(wanted, |app, _, event| {
        if event.state == ShortcutState::Pressed {
            pressed(app);
        }
    });
    taken.map_err(|_| "Another program uses these keys already. Choose others.".to_string())?;
    if let Some(old) = listens.replace(wanted) {
        let _ = app.global_shortcut().unregister(old);
    }
    Ok(())
}

fn stop_listening(app: &AppHandle) {
    if let Some(old) = held(&app.state::<Finder>().listens).take() {
        let _ = app.global_shortcut().unregister(old);
    }
}

fn pressed(app: &AppHandle) {
    if app.state::<Finder>().is_held.swap(false, Ordering::Relaxed) {
        let _ = app.emit("finder-keys", app.state::<Background>().kept().finder_keys);
        return;
    }
    let is_open = app.get_webview_window(LABEL).is_some_and(|window| window.is_visible().unwrap_or(false));
    if is_open {
        hide(app);
    } else {
        show(app);
    }
}

// ── The window ─────────────────────────────────────────────────────────────

/// Makes the window on a thread of its own, unless it is there.
fn make(app: &AppHandle, is_wanted: bool) {
    {
        let finder = app.state::<Finder>();
        let mut page = held(&finder.page);
        match *page {
            Page::None => *page = Page::Drawing { is_wanted },
            Page::Drawing { is_wanted: before } => {
                *page = Page::Drawing { is_wanted: before || is_wanted };
                return;
            }
            Page::Ready => return,
        }
    }
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(error) = build(&app) {
            eprintln!("the window for the search could not be made: {error}");
            gone(&app);
        }
    });
}

fn build(app: &AppHandle) -> tauri::Result<()> {
    WebviewWindowBuilder::new(app, LABEL, WebviewUrl::default())
        .title("Find with UniView")
        .inner_size(WIDTH, HEIGHT)
        .resizable(false)
        .maximizable(false)
        .minimizable(false)
        .decorations(false)
        .shadow(true)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        // It has no links: nothing may take the place of the page.
        .on_navigation(|url| matches!(url.host_str(), Some("tauri.localhost" | "localhost")) || !matches!(url.scheme(), "http" | "https" | "mailto"))
        .build()?;
    Ok(())
}

/// The window was closed, or could not be made.
pub fn gone(app: &AppHandle) {
    *held(&app.state::<Finder>().page) = Page::None;
}

/// The page is drawn.
pub fn drawn(app: &AppHandle) {
    let finder = app.state::<Finder>();
    let before = std::mem::replace(&mut *held(&finder.page), Page::Ready);
    if before == (Page::Drawing { is_wanted: true }) {
        show(app);
    }
}

/// Opens the search, on the screen where the mouse is.
pub fn show(app: &AppHandle) {
    let is_ready = *held(&app.state::<Finder>().page) == Page::Ready;
    let Some(window) = app.get_webview_window(LABEL).filter(|_| is_ready) else { return make(app, true) };
    #[cfg(target_os = "macos")]
    let _ = app.show();
    put_in_place(app, &window);
    let _ = window.show();
    let _ = window.set_focus();
    let _ = app.emit_to(LABEL, "finder-shown", ());
}

pub fn hide(app: &AppHandle) {
    if let Some(window) = app.get_webview_window(LABEL) {
        let _ = window.hide();
    }
    // Other systems give the focus back to the program before by themselves.
    #[cfg(target_os = "macos")]
    if !app.webview_windows().iter().any(|(label, window)| background::is_main(label) && window.is_visible().unwrap_or(false)) {
        let _ = app.hide();
    }
}

/// Another program or window is in use now.
pub fn blurred(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(AWAY);
        let Some(window) = app.get_webview_window(LABEL) else { return };
        if !is_in_front(&window) && window.is_visible().unwrap_or(false) {
            // The focus is somewhere already, and stays there.
            let _ = window.hide();
        }
    });
}

#[cfg(windows)]
fn is_in_front(window: &WebviewWindow) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    window.hwnd().is_ok_and(|own| own.0 as isize == unsafe { GetForegroundWindow() } as isize)
}

#[cfg(not(windows))]
fn is_in_front(window: &WebviewWindow) -> bool {
    window.is_focused().unwrap_or(false)
}

/// Where a window of this size is in the middle, a little above it: `area` is left, top, width and height.
fn middle(area: (i32, i32, u32, u32), size: (u32, u32)) -> (i32, i32) {
    let (left, top, width, height) = area;
    let free = |all: u32, own: u32| i32::try_from(all.saturating_sub(own)).unwrap_or(0);
    (left + free(width, size.0) / 2, top + free(height, size.1) / 3)
}

fn put_in_place(app: &AppHandle, window: &WebviewWindow) {
    let mouse = app.cursor_position().ok();
    let screens = app.available_monitors().unwrap_or_default();
    let has_mouse = |screen: &&tauri::Monitor| {
        let (at, size) = (screen.position(), screen.size());
        mouse.is_some_and(|mouse| {
            let (x, y) = (mouse.x - f64::from(at.x), mouse.y - f64::from(at.y));
            x >= 0.0 && y >= 0.0 && x < f64::from(size.width) && y < f64::from(size.height)
        })
    };
    let Some(screen) = screens.iter().find(has_mouse).or(screens.first()) else { return };
    let area = screen.work_area();
    let scale = screen.scale_factor();
    let size = PhysicalSize::new(((WIDTH * scale) as u32).min(area.size.width), ((HEIGHT * scale) as u32).min(area.size.height));
    let (x, y) = middle((area.position.x, area.position.y, area.size.width, area.size.height), (size.width, size.height));
    // Twice: on a screen of another scale the system changes the size once the window is there.
    let _ = window.set_position(PhysicalPosition::new(x, y));
    let _ = window.set_size(size);
    let _ = window.set_position(PhysicalPosition::new(x, y));
}

// ── Programs ───────────────────────────────────────────────────────────────

/// The entries of the start menu, or the apps of a Mac.
fn programs() -> Vec<Entry> {
    #[cfg(windows)]
    let places: Vec<PathBuf> =
        ["APPDATA", "ProgramData"].iter().filter_map(std::env::var_os).map(|folder| Path::new(&folder).join(r"Microsoft\Windows\Start Menu\Programs")).collect();
    #[cfg(not(windows))]
    let places: Vec<PathBuf> = ["/Applications", "/System/Applications"].iter().map(PathBuf::from).chain(std::env::home_dir().map(|home| home.join("Applications"))).collect();
    programs_in(&places, if cfg!(windows) { "lnk" } else { "app" })
}

fn programs_in(places: &[PathBuf], ending: &str) -> Vec<Entry> {
    let mut found = Vec::new();
    for place in places {
        collect(place, ending, DEEPEST, &mut found);
    }
    // The user's own entry comes before that of all users.
    let mut names = HashSet::new();
    found.retain(|entry| names.insert(entry.name.to_lowercase()));
    found.sort_by_cached_key(|entry| entry.name.to_lowercase());
    found
}

fn collect(folder: &Path, ending: &str, deep: usize, found: &mut Vec<Entry>) {
    for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|own| own.eq_ignore_ascii_case(ending)) {
            // On a Mac an app is a folder, and the page knows that it is not to look into.
            found.extend(folders::entry(&path));
        } else if deep > 0 && entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            collect(&path, ending, deep - 1, found);
        }
    }
}

// ── Commands ───────────────────────────────────────────────────────────────

/// Turns the search from everywhere on or off, or gives it other keys.
#[tauri::command]
pub async fn finder_set(app: AppHandle, is_on: bool, keys: String) -> Result<background::State, String> {
    background::changing(app, move |app| {
        let finder = app.state::<Finder>();
        finder.is_held.store(false, Ordering::Relaxed);
        let kept = app.state::<Background>();
        if is_on {
            listen(app, &keys)?;
            held(&finder.problem).clear();
            kept.keep(|kept| {
                kept.finds = true;
                kept.finder_keys = keys;
            })?;
            make(app, false);
            return Ok(());
        }
        kept.keep(|kept| kept.finds = false)?;
        stop_listening(app);
        held(&finder.problem).clear();
        if let Some(window) = app.get_webview_window(LABEL) {
            let _ = window.destroy();
        }
        Ok(())
    })
    .await
}

/// While the settings wait for new keys, the old ones are only told and open nothing.
#[tauri::command]
pub fn finder_hold(app: AppHandle, is_held: bool) {
    app.state::<Finder>().is_held.store(is_held, Ordering::Relaxed);
}

#[tauri::command]
pub async fn finder_programs() -> Result<Vec<Entry>, String> {
    crate::beside(programs).await
}

#[tauri::command]
pub fn finder_show(app: AppHandle) {
    show(&app);
}

#[tauri::command]
pub fn finder_hide(app: AppHandle) {
    hide(&app);
}

/// Opens something that was found in a window with tabs, or shows it in its folder there.
#[tauri::command]
pub fn finder_open(app: AppHandle, path: PathBuf, is_shown: bool) {
    if is_shown {
        background::show_path(&app, path);
    } else {
        crate::open_files(&app, vec![path]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use tauri_plugin_global_shortcut::{Code, Modifiers};

    #[test]
    fn takes_keys_as_the_page_writes_them() {
        let good = |keys: &str, is_mac: bool| shortcut_of(keys, is_mac).unwrap();
        assert_eq!(good("Ctrl+Alt+Space", false), Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space));
        assert_eq!(good("Ctrl+Shift+K", true), Shortcut::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::KeyK));
        assert_eq!(good("Control+Alt+Space", true), Shortcut::new(Some(Modifiers::CONTROL | Modifiers::ALT), Code::Space));
        assert_eq!(good("Meta+Alt+Up", false), Shortcut::new(Some(Modifiers::SUPER | Modifiers::ALT), Code::ArrowUp));
        for keys in ["Ctrl+Alt+`", "Ctrl+Alt+=", "Ctrl+F9", "Alt+Space", "Ctrl+Alt+PageDown", "Ctrl+Alt+7", USUAL_KEYS] {
            assert!(shortcut_of(keys, false).is_ok(), "{keys}");
        }
    }

    #[test]
    fn leaves_usual_keys_to_other_programs() {
        for keys in ["Ctrl+C", "Alt+Left", "Shift+A", "F2", "A", "", "Alt+F4", "Ctrl+Alt+Nothing"] {
            assert!(shortcut_of(keys, false).is_err(), "{keys}");
        }
        assert!(shortcut_of("Ctrl+Space", true).is_err() && shortcut_of("Ctrl+Space", false).is_ok());
    }

    #[test]
    fn is_in_the_middle_of_the_screen() {
        assert_eq!(middle((0, 0, 1920, 1040), (760, 520)), (580, 173));
        assert_eq!(middle((-1920, 40, 1920, 1040), (760, 520)), (-1340, 213));
        assert_eq!(middle((0, 0, 600, 400), (760, 520)), (0, 0));
    }

    #[test]
    fn finds_programs_by_their_names() {
        let folder = tempfile::tempdir().unwrap();
        let (own, all) = (folder.path().join("own"), folder.path().join("all"));
        fs::create_dir_all(own.join("Tools")).unwrap();
        fs::create_dir(&all).unwrap();
        for path in [own.join("writer.lnk"), own.join("Tools/Calc.LNK"), own.join("desktop.ini"), all.join("Writer.lnk"), all.join("Atlas.lnk")] {
            fs::write(path, "1").unwrap();
        }
        let found = programs_in(&[own.clone(), all, folder.path().join("gone")], "lnk");
        let names: Vec<&str> = found.iter().map(|entry| entry.name.as_str()).collect();
        assert_eq!(names, ["Atlas.lnk", "Calc.LNK", "writer.lnk"]);
        assert_eq!(found[2].path, own.join("writer.lnk"));
        assert!(found.iter().all(|entry| !entry.is_folder && entry.modified > 0));
    }
}
