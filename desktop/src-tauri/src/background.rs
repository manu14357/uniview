//! UniView without a window. When the user wants it, the app goes on after its last window was closed: with an icon in
//! the notification area, and with one hidden window that is drawn already, so that the next one is there at once.
//! Without that setting the app ends with its last window.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::menu::{MenuBuilder, MenuEvent};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WebviewWindow};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::ops::Jobs;
use crate::{finder, login, win_e, MAIN};

const TRAY: &str = "uniview";
/// The window that was closed goes first.
const AFTER_LAST: Duration = Duration::from_millis(400);
/// So long a cancelled job has to clear up before the app ends.
const TO_END: Duration = Duration::from_secs(8);

const OPEN: &str = "background-open";
const FIND: &str = "background-find";
const SETTINGS: &str = "background-settings";
/// Also the word in the menu of macOS.
pub const QUIT: &str = "background-quit";

fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

// ── What is asked of the app from outside ──────────────────────────────────

#[derive(Debug, PartialEq)]
pub enum Wish {
    Files(Vec<PathBuf>),
    /// Started once more, without a word.
    Open,
    /// Also what Win+E asks for.
    NewWindow,
    Find,
    /// At the start of the computer.
    Background,
}

/// What the words of a start mean, seen from `folder`. The first word is the program.
pub fn wish_of(words: &[String], folder: &Path) -> Wish {
    let files = crate::files_in(words.iter().cloned(), folder);
    if !files.is_empty() {
        return Wish::Files(files);
    }
    let known = words.iter().skip(1).find_map(|word| match word.as_str() {
        "--new-window" => Some(Wish::NewWindow),
        "--find" => Some(Wish::Find),
        login::BACKGROUND => Some(Wish::Background),
        _ => None,
    });
    known.unwrap_or(Wish::Open)
}

/// Another start hands over what it was started for.
pub fn hear(app: &AppHandle, words: &[String], folder: &Path) {
    match wish_of(words, folder) {
        // While this one starts itself, its window comes anyway.
        Wish::NewWindow | Wish::Find if app.try_state::<Background>().is_none() => {}
        Wish::Files(files) => crate::open_files(app, files),
        Wish::Open => crate::open_files(app, Vec::new()),
        Wish::NewWindow => another(app),
        Wish::Find => finder::show(app),
        Wish::Background => {}
    }
}

// ── What is kept ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct Kept {
    pub keeps_running: bool,
    /// Whether the keys for the search work in all programs, and which ones they are, as the page writes keys.
    pub finds: bool,
    pub finder_keys: String,
}

impl Default for Kept {
    fn default() -> Self {
        Self { keeps_running: false, finds: false, finder_keys: finder::USUAL_KEYS.into() }
    }
}

/// The hidden window, which is the first one (`MAIN`) whenever there is one.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Spare {
    None,
    /// It is made, and its page not drawn yet.
    Drawing,
    Ready,
}

/// What a window is asked to show, besides files.
#[derive(Debug, Clone, Serialize)]
#[serde(tag = "what", rename_all = "camelCase")]
pub enum Show {
    Settings,
    /// A file or folder, selected where it is.
    Path { path: PathBuf },
}

pub struct Background {
    folder: PathBuf,
    kept: Mutex<Kept>,
    spare: Mutex<Spare>,
    /// For windows that are not drawn yet, by their names.
    asked: Mutex<HashMap<String, Vec<Show>>>,
    /// The question whether to quit is there already.
    is_asking: AtomicBool,
    is_quitting: AtomicBool,
}

impl Background {
    fn new(folder: PathBuf) -> Self {
        let kept = fs::read(folder.join("background.json")).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default();
        Self {
            folder,
            kept: Mutex::new(kept),
            spare: Mutex::new(Spare::None),
            asked: Mutex::default(),
            is_asking: AtomicBool::new(false),
            is_quitting: AtomicBool::new(false),
        }
    }

    pub fn kept(&self) -> Kept {
        held(&self.kept).clone()
    }

    /// Changes what is kept, and only if it could be written.
    pub fn keep(&self, change: impl FnOnce(&mut Kept)) -> Result<(), String> {
        let mut kept = held(&self.kept);
        let mut next = kept.clone();
        change(&mut next);
        if next == *kept {
            return Ok(());
        }
        let write = || -> io::Result<()> {
            fs::create_dir_all(&self.folder)?;
            let new = self.folder.join("background.json.new");
            fs::write(&new, serde_json::to_vec_pretty(&next)?)?;
            fs::rename(&new, self.folder.join("background.json"))
        };
        write().map_err(|error| format!("The setting could not be kept: {error}"))?;
        *kept = next;
        Ok(())
    }

    fn mark(&self) -> PathBuf {
        self.folder.join("updated")
    }
}

// ── Windows ────────────────────────────────────────────────────────────────

/// A window with tabs, unlike the small one for the search.
pub fn is_main(label: &str) -> bool {
    label == MAIN || label.strip_prefix(MAIN).is_some_and(|rest| rest.starts_with('-'))
}

/// The windows that the user has open, without the hidden one.
fn open_windows(app: &AppHandle) -> Vec<WebviewWindow> {
    let is_hidden = *held(&app.state::<Background>().spare) != Spare::None;
    let windows = app.webview_windows().into_iter();
    windows.filter(|(label, _)| is_main(label) && !(is_hidden && label == MAIN)).map(|(_, window)| window).collect()
}

fn raise(window: &WebviewWindow) {
    let _ = window.unminimize();
    let _ = window.show();
    let _ = window.set_focus();
}

/// Brings a window to the front: the one in use, the first one, or the hidden one. Without any it makes one.
/// Gives its name, and whether its page is there already.
pub fn front(app: &AppHandle) -> (String, bool) {
    // macOS can hand over files before anything is there. They wait for the first window.
    if app.try_state::<Background>().is_none() {
        return (MAIN.into(), false);
    }
    show_in_dock(app, true);
    let windows = open_windows(app);
    let used = windows.iter().find(|window| window.is_focused().unwrap_or(false));
    let used = used.or_else(|| windows.iter().find(|window| window.label() == MAIN)).or_else(|| windows.first());
    if let Some(window) = used {
        // One that is still being drawn comes by itself.
        let is_drawn = window.is_visible().unwrap_or(true);
        if is_drawn {
            raise(window);
        }
        return (window.label().into(), is_drawn);
    }
    let spare = std::mem::replace(&mut *held(&app.state::<Background>().spare), Spare::None);
    if spare == Spare::Ready {
        if let Some(window) = app.get_webview_window(MAIN) {
            raise(&window);
            let _ = app.emit_to(MAIN, "shown", ());
            return (MAIN.into(), true);
        }
    }
    // One that is being drawn is shown once it is.
    if spare != Spare::Drawing && app.get_webview_window(MAIN).is_none() {
        crate::make_first(app, || {});
    }
    (MAIN.into(), false)
}

/// One more window. The hidden one is as good as a new one.
fn another(app: &AppHandle) {
    if open_windows(app).is_empty() {
        front(app);
        return;
    }
    show_in_dock(app, true);
    let app = app.clone();
    // A window cannot be made by what the system calls.
    std::thread::spawn(move || crate::build_further(&app, None));
}

/// Asks a window for something, once its page can hear it.
fn tell(app: &AppHandle, what: Show) {
    let (label, is_drawn) = front(app);
    if is_drawn {
        let _ = app.emit_to(label, "show-here", what);
    } else {
        held(&app.state::<Background>().asked).entry(label).or_default().push(what);
    }
}

/// Shows a file or folder where it is.
pub fn show_path(app: &AppHandle, path: PathBuf) {
    tell(app, Show::Path { path });
}

/// Whether the page of this window is drawn for later. The page asks before it is shown.
pub fn is_hidden(app: &AppHandle, label: &str) -> bool {
    label == MAIN && *held(&app.state::<Background>().spare) != Spare::None
}

/// The page of a window is drawn. Gives whether it may be seen.
pub fn drawn(app: &AppHandle, label: &str) -> bool {
    let background = app.state::<Background>();
    // Work that was begun in a window that is gone goes on, and may have a question.
    app.state::<Jobs>().tell();
    if label == MAIN {
        let mut spare = held(&background.spare);
        if *spare != Spare::None {
            *spare = Spare::Ready;
            return false;
        }
    }
    // For a page that was made hidden, and is wanted by now.
    let _ = app.emit_to(label, "shown", ());
    for what in held(&background.asked).remove(label).unwrap_or_default() {
        let _ = app.emit_to(label, "show-here", what);
    }
    true
}

/// Makes the hidden window, unless there is one.
fn make_spare(app: &AppHandle, after: Duration) {
    let app = app.clone();
    std::thread::spawn(move || {
        std::thread::sleep(after);
        let background = app.state::<Background>();
        {
            let mut spare = held(&background.spare);
            let has_window = app.webview_windows().keys().any(|label| is_main(label));
            if *spare != Spare::None || has_window || background.is_quitting.load(Ordering::Relaxed) {
                return;
            }
            *spare = Spare::Drawing;
        }
        let failed = app.clone();
        crate::make_first(&app, move || *held(&failed.state::<Background>().spare) = Spare::None);
    });
}

/// A window is gone. With the last one the app goes on hidden, or ends.
pub fn closed(app: &AppHandle, label: &str) {
    let background = app.state::<Background>();
    held(&background.asked).remove(label);
    if label == finder::LABEL {
        finder::gone(app);
    } else if label == MAIN {
        *held(&background.spare) = Spare::None;
    }
    if !is_main(label) || app.webview_windows().keys().any(|other| other != label && is_main(other)) {
        return;
    }
    if background.kept().keeps_running {
        show_in_dock(app, false);
        make_spare(app, AFTER_LAST);
    } else if app.get_webview_window(finder::LABEL).is_some() {
        // The hidden window for the search would keep the app alive.
        app.exit(0);
    }
}

/// Whether the app goes on without a window.
pub fn goes_on(app: &AppHandle) -> bool {
    let background = app.state::<Background>();
    background.kept().keeps_running && !background.is_quitting.load(Ordering::Relaxed)
}

/// On macOS an app without windows is only in the menu bar.
fn show_in_dock(app: &AppHandle, is_there: bool) {
    #[cfg(target_os = "macos")]
    {
        use tauri::ActivationPolicy::{Accessory, Regular};
        let _ = app.set_activation_policy(if is_there { Regular } else { Accessory });
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (app, is_there);
}

// ── The start and the end ──────────────────────────────────────────────────

/// Call this once at the start, when all else is there. Makes the first window, seen or hidden.
pub fn begin(app: &AppHandle, wish: &Wish) -> tauri::Result<()> {
    let background = Background::new(app.path().app_config_dir()?);
    // After an update the app starts with the words that it had before. Then somebody is there and waits for it.
    let is_updated = fs::remove_file(background.mark()).is_ok();
    let kept = background.kept();
    app.manage(background);
    app.on_menu_event(on_menu);
    if kept.keeps_running {
        // Without the icon a hidden app could not be reached: then it starts with a window.
        if let Err(error) = add_tray(app) {
            eprintln!("no icon in the notification area: {error}");
        } else if !is_updated && matches!(wish, Wish::Background | Wish::Find) {
            show_in_dock(app, false);
            make_spare(app, Duration::ZERO);
            if *wish == Wish::Find {
                finder::show(app);
            }
            return Ok(());
        }
    }
    crate::build_window(app, MAIN)
}

/// Before a newer version is installed: afterwards the app comes back with its window.
pub fn updates(app: &AppHandle) {
    let background = app.state::<Background>();
    let _ = fs::create_dir_all(&background.folder).and_then(|()| fs::write(background.mark(), ""));
}

pub fn did_not_update(app: &AppHandle) {
    let _ = fs::remove_file(app.state::<Background>().mark());
}

/// Ends the app. While files are copied or moved it asks first.
pub fn quit(app: &AppHandle) {
    let background = app.state::<Background>();
    if !app.state::<Jobs>().is_busy() {
        background.is_quitting.store(true, Ordering::Relaxed);
        return app.exit(0);
    }
    if background.is_asking.swap(true, Ordering::Relaxed) {
        return;
    }
    let owner = app.clone();
    let text = "UniView is still working on your files. If you quit now, it stops with what is done so far. No file is left half copied.";
    let buttons = MessageDialogButtons::OkCancelCustom("Stop and quit".into(), "Go on working".into());
    app.dialog().message(text).title("Quit UniView?").kind(MessageDialogKind::Warning).buttons(buttons).show(move |is_sure| {
        let background = owner.state::<Background>();
        background.is_asking.store(false, Ordering::Relaxed);
        if !is_sure {
            return;
        }
        background.is_quitting.store(true, Ordering::Relaxed);
        let app = owner.clone();
        std::thread::spawn(move || {
            let started = Instant::now();
            while app.state::<Jobs>().is_busy() && started.elapsed() < TO_END {
                // Again and again: one job can begin the next one.
                app.state::<Jobs>().stop();
                std::thread::sleep(Duration::from_millis(50));
            }
            app.exit(0);
        });
    });
}

// ── The icon ───────────────────────────────────────────────────────────────

fn on_menu(app: &AppHandle, event: MenuEvent) {
    match event.id().as_ref() {
        OPEN => drop(front(app)),
        FIND => finder::show(app),
        SETTINGS => tell(app, Show::Settings),
        QUIT => quit(app),
        _ => {}
    }
}

fn add_tray(app: &AppHandle) -> tauri::Result<()> {
    if app.tray_by_id(TRAY).is_some() {
        return Ok(());
    }
    let menu = MenuBuilder::new(app).text(OPEN, "Open UniView").text(FIND, "Find files…").separator().text(SETTINGS, "Settings…").separator();
    let menu = menu.text(QUIT, "Quit UniView").build()?;
    let mut tray = TrayIconBuilder::with_id(TRAY).tooltip("UniView").menu(&menu).show_menu_on_left_click(false);
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.on_tray_icon_event(|tray, event| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
            front(tray.app_handle());
        }
    })
    .build(app)?;
    Ok(())
}

// ── The settings ───────────────────────────────────────────────────────────

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct State {
    keeps_running: bool,
    starts_with_system: bool,
    /// `null` where there are no such keys.
    opens_by_keys: Option<bool>,
    finds: bool,
    finder_keys: String,
    /// Why the keys for the search do not work.
    finder_problem: String,
}

fn state(app: &AppHandle) -> State {
    let kept = app.state::<Background>().kept();
    State {
        keeps_running: kept.keeps_running,
        starts_with_system: login::state(),
        opens_by_keys: win_e::state(),
        finds: kept.finds,
        finder_keys: kept.finder_keys,
        finder_problem: finder::problem(app),
    }
}

/// Changes something beside the window, and gives how all of it is now.
pub async fn changing(app: AppHandle, change: impl FnOnce(&AppHandle) -> Result<(), String> + Send + 'static) -> Result<State, String> {
    crate::beside(move || change(&app).map(|()| state(&app))).await?
}

#[tauri::command]
pub async fn background_state(app: AppHandle) -> Result<State, String> {
    changing(app, |_| Ok(())).await
}

/// The page of the hidden window has something to ask.
#[tauri::command]
pub fn come_forward(app: AppHandle) {
    front(&app);
}

#[tauri::command]
pub async fn keep_running(app: AppHandle, is_on: bool) -> Result<State, String> {
    changing(app, move |app| {
        let background = app.state::<Background>();
        if is_on {
            add_tray(app).map_err(|error| format!("The icon could not be made: {error}"))?;
            return background.keep(|kept| kept.keeps_running = true).inspect_err(|_| drop(app.remove_tray_by_id(TRAY)));
        }
        // Hidden and without an icon nobody would know of it.
        login::set(false)?;
        background.keep(|kept| kept.keeps_running = false)?;
        drop(app.remove_tray_by_id(TRAY));
        Ok(())
    })
    .await
}

#[tauri::command]
pub async fn start_with_system(app: AppHandle, is_on: bool) -> Result<State, String> {
    changing(app, move |app| {
        if is_on && !app.state::<Background>().kept().keeps_running {
            return Err("UniView has to keep running in the background for that. Turn that on first.".into());
        }
        login::set(is_on)
    })
    .await
}

#[tauri::command]
pub async fn open_by_keys(app: AppHandle, is_on: bool) -> Result<State, String> {
    changing(app, move |_| win_e::set(is_on)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(words: &[&str]) -> Wish {
        let words: Vec<String> = std::iter::once("uniview.exe").chain(words.iter().copied()).map(String::from).collect();
        wish_of(&words, Path::new("here"))
    }

    #[test]
    fn knows_what_a_start_is_for() {
        assert_eq!(wish(&[]), Wish::Open);
        assert_eq!(wish(&["--new-window"]), Wish::NewWindow);
        assert_eq!(wish(&["--else", "--find"]), Wish::Find);
        assert_eq!(wish(&["--background"]), Wish::Background);
        // Files always count.
        assert_eq!(wish(&["--background", "a b.stp"]), Wish::Files(vec![Path::new("here").join("a b.stp")]));
    }

    #[test]
    fn tells_windows_apart() {
        assert!(is_main("main") && is_main("main-2"));
        assert!(!is_main("finder") && !is_main("mainly"));
    }

    #[test]
    fn keeps_what_was_chosen() {
        let folder = tempfile::tempdir().unwrap();
        let place = folder.path().join("new");
        let background = Background::new(place.clone());
        assert_eq!(background.kept(), Kept::default());
        assert!(!background.kept().keeps_running && !background.kept().finds);
        background.keep(|kept| kept.keeps_running = true).unwrap();
        assert!(Background::new(place.clone()).kept().keeps_running);
        // A file of a later version, and a broken one.
        fs::write(place.join("background.json"), r#"{"finds":true,"more":1}"#).unwrap();
        assert_eq!(Background::new(place.clone()).kept(), Kept { finds: true, ..Kept::default() });
        fs::write(place.join("background.json"), "{").unwrap();
        assert_eq!(Background::new(place).kept(), Kept::default());
    }

    #[test]
    fn asks_as_the_page_expects_it() {
        assert_eq!(serde_json::to_string(&Show::Settings).unwrap(), r#"{"what":"settings"}"#);
        assert_eq!(serde_json::to_string(&Show::Path { path: "a".into() }).unwrap(), r#"{"what":"path","path":"a"}"#);
    }
}
