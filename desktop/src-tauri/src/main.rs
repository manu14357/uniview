// Without a console window beside the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod archive;
mod association;
mod background;
mod clipboard;
#[cfg(windows)]
mod dib;
mod drives;
mod duplicates;
mod finder;
mod folders;
mod index;
mod item;
mod login;
mod names;
mod nearby;
mod ops;
mod parts;
mod projects;
mod properties;
mod remote;
mod run;
mod scan;
mod send;
mod server;
mod shell;
mod speed;
mod system_icon;
mod system_menu;
mod update;
mod usage;
mod watch;
mod win_e;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use tauri::webview::{DownloadEvent, NewWindowResponse};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use folders::{Entry, Place};
use index::{Index, Known};
use parts::{Finder, Part};
use server::Address;

/// Files that the system asked for before the page was there to open them.
#[derive(Default)]
struct Waiting(Mutex<Option<Vec<PathBuf>>>);

/// The tab that a further window begins with, by the name of the window.
#[derive(Default)]
struct Handed(Mutex<HashMap<String, String>>);

type Answer<T> = Result<T, String>;

/// The first window. Further ones are `main-2` and so on.
const MAIN: &str = "main";

const NOT_ANSWERED: &str = "The app did not finish reading. Try again.";

/// Runs what may wait for a slow disk or network drive beside the window.
async fn beside<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Answer<T> {
    tauri::async_runtime::spawn_blocking(work).await.map_err(|_| NOT_ANSWERED.to_string())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Start {
    address: Address,
    /// The files to open first.
    files: Vec<Entry>,
    /// What another window handed over, as the page wrote it.
    tab: Option<String>,
    is_main: bool,
    /// Made for later: the event `shown` tells when somebody looks at it.
    is_hidden: bool,
    separator: char,
    is_mac: bool,
    version: String,
}

/// What the page needs once, at its start. From then on it gets files by the event `open-files`.
#[tauri::command]
async fn start(app: AppHandle, window: tauri::WebviewWindow) -> Answer<Start> {
    let is_main = window.label() == MAIN;
    let files = if is_main { app.state::<Waiting>().0.lock().unwrap().take().unwrap_or_default() } else { Vec::new() };
    let files = beside(move || entries(&files)).await?;
    Ok(Start {
        address: app.state::<Address>().inner().clone(),
        files,
        tab: app.state::<Handed>().0.lock().unwrap().remove(window.label()),
        is_main,
        is_hidden: background::is_hidden(&app, window.label()),
        separator: std::path::MAIN_SEPARATOR,
        is_mac: cfg!(target_os = "macos"),
        version: app.package_info().version.to_string(),
    })
}

#[tauri::command]
async fn places() -> Answer<Vec<Place>> {
    beside(folders::places).await
}

#[tauri::command]
async fn file_entry(path: PathBuf) -> Answer<Entry> {
    beside(move || folders::entry(&path)).await?
}

/// What a file says of itself.
#[tauri::command]
async fn properties(path: PathBuf) -> Answer<Vec<properties::Group>> {
    beside(move || properties::read(&archive::real(&path)?)).await?
}

/// A part of the assembly at `from`: by the path that the assembly stores, or near the assembly.
#[tauri::command]
async fn find_part(app: AppHandle, from: PathBuf, stored: String) -> Answer<Option<Part>> {
    beside(move || {
        // The neighbours of an assembly in an archive were unpacked with it.
        let from = archive::real(&from).unwrap_or(from);
        app.state::<Finder>().find(&stored, &from, &app.state::<Index>())
    })
    .await
}

/// Looks for parts on all drives, and tells by the event `parts-search` how far it is. Gives how many it found.
#[tauri::command]
async fn search_parts(app: AppHandle, from: PathBuf, wanted: Vec<String>) -> Answer<usize> {
    beside(move || {
        app.state::<Index>().search(&from, &wanted, &folders::roots(), |progress| {
            let _ = app.emit("parts-search", progress);
        })
    })
    .await
}

#[tauri::command]
fn stop_parts_search(app: AppHandle) {
    app.state::<Index>().stop();
}

#[tauri::command]
async fn known_parts(app: AppHandle) -> Answer<Known> {
    beside(move || app.state::<Index>().known()).await
}

#[tauri::command]
async fn forget_parts(app: AppHandle) -> Answer<()> {
    beside(move || app.state::<Index>().forget()).await
}

#[tauri::command]
async fn pick_files(app: AppHandle, extensions: Vec<String>) -> Answer<Vec<Entry>> {
    let extensions: Vec<&str> = extensions.iter().map(String::as_str).collect();
    let dialog = app.dialog().file().add_filter("Files that UniView shows", &extensions).add_filter("All files", &["*"]);
    let picked = dialog.blocking_pick_files().unwrap_or_default();
    let paths: Vec<PathBuf> = picked.into_iter().filter_map(|path| path.into_path().ok()).collect();
    beside(move || entries(&paths)).await
}

#[tauri::command]
async fn pick_folder(app: AppHandle) -> Option<PathBuf> {
    app.dialog().file().blocking_pick_folder()?.into_path().ok()
}

/// Shows a file in the Explorer or the Finder.
#[tauri::command]
fn reveal(app: AppHandle, path: PathBuf) -> Answer<()> {
    // What is in an archive is not in a folder: the archive is shown.
    remote::refuse(&path)?;
    let path = archive::split(&path).map_or(path, |(archive, _)| archive);
    app.opener().reveal_item_in_dir(path).map_err(|error| error.to_string())
}

/// Lets the user drop files on another program, which gets copies. `image` is a PNG that goes along with the pointer.
/// Answers when they were dropped, or not.
#[tauri::command]
async fn drag_out(window: tauri::WebviewWindow, paths: Vec<PathBuf>, image: Vec<u8>) -> Answer<bool> {
    remote::refuse_any(&paths)?;
    let paths = beside(move || paths.iter().map(|path| archive::real(path)).collect::<Result<Vec<_>, _>>()).await??;
    if let Some(gone) = paths.iter().find(|path| !path.exists()) {
        return Err(format!("“{}” is not there any more.", gone.file_name().unwrap_or_default().to_string_lossy()));
    }
    let (ended, mut end) = tauri::async_runtime::channel::<Answer<bool>>(2);
    let main = window.clone();
    window
        .run_on_main_thread(move || {
            let failed = ended.clone();
            let options = drag::Options { mode: drag::DragMode::Copy, ..Default::default() };
            let tell = move |result, _| {
                let _ = ended.try_send(Ok(matches!(result, drag::DragResult::Dropped)));
            };
            if let Err(error) = drag::start_drag(&main, drag::DragItem::Files(paths), drag::Image::Raw(image), tell, options) {
                let _ = failed.try_send(Err(format!("The file could not be dragged: {error}")));
            }
        })
        .map_err(|error| error.to_string())?;
    end.recv().await.unwrap_or(Ok(false))
}

/// Packs an assembly with its parts, and tells by the event `pack` how much is done.
#[tauri::command]
async fn pack(app: AppHandle, path: PathBuf, parts: Vec<PathBuf>) -> Answer<Entry> {
    remote::refuse(&path)?;
    beside(move || {
        let mut told = std::time::Instant::now();
        let packed = send::pack(&path, &parts, |share| {
            if share == 1.0 || told.elapsed().as_millis() > 100 {
                told = std::time::Instant::now();
                let _ = app.emit("pack", serde_json::json!({ "path": path, "share": share }));
            }
        });
        packed.map_err(|error| format!("It could not be packed: {error}")).and_then(|target| folders::entry(&target))
    })
    .await?
}

/// Opens a file with the program that the system has for it. Of one in an archive it gets a copy.
#[tauri::command]
async fn open_elsewhere(app: AppHandle, path: PathBuf) -> Answer<()> {
    let real = beside(move || archive::real(&path)).await??;
    app.opener().open_path(real.to_string_lossy(), None::<&str>).map_err(|error| error.to_string())
}

#[tauri::command]
fn association() -> association::State {
    association::state()
}

#[tauri::command]
async fn set_association(is_on: bool) -> Answer<association::State> {
    beside(move || association::set(is_on)).await??;
    Ok(association::state())
}

/// The window of the system where the user chooses which program opens which files.
#[tauri::command]
fn default_apps(app: AppHandle) -> Answer<()> {
    let Some(address) = association::SETTINGS else { return Ok(()) };
    app.opener().open_url(address, None::<&str>).map_err(|error| error.to_string())
}

fn entries(paths: &[PathBuf]) -> Vec<Entry> {
    paths.iter().filter_map(|path| folders::entry(path).ok()).collect()
}

/// The files among the words that the app was started with, seen from `folder`.
fn files_in(words: impl IntoIterator<Item = String>, folder: &Path) -> Vec<PathBuf> {
    let words = words.into_iter().skip(1).filter(|word| !word.starts_with("--"));
    words.map(|word| folder.join(word)).collect()
}

fn open_files(app: &AppHandle, paths: Vec<PathBuf>) {
    let (label, _) = background::front(app);
    if paths.is_empty() {
        return;
    }
    if let Some(waiting) = app.state::<Waiting>().0.lock().unwrap().as_mut() {
        waiting.extend(paths);
        return;
    }
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        if let Ok(files) = beside(move || entries(&paths)).await {
            let _ = app.emit_to(label, "open-files", files);
        }
    });
}

/// Makes the first window on a thread of its own. Until its page asks for them, files wait for it.
fn make_first(app: &AppHandle, failed: impl FnOnce() + Send + 'static) {
    app.state::<Waiting>().0.lock().unwrap().get_or_insert_with(Vec::new);
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(error) = build_window(&app, MAIN) {
            eprintln!("the window could not be made: {error}");
            failed();
        }
    });
}

/// Makes another window, with the tab that it begins with.
fn build_further(app: &AppHandle, tab: Option<String>) -> tauri::Result<()> {
    static NEXT: AtomicU32 = AtomicU32::new(2);
    let label = format!("{MAIN}-{}", NEXT.fetch_add(1, Ordering::Relaxed));
    if let Some(tab) = tab {
        app.state::<Handed>().0.lock().unwrap().insert(label.clone(), tab);
    }
    build_window(app, &label)
}

fn build_window(app: &AppHandle, label: &str) -> tauri::Result<()> {
    let own = label.to_string();
    let downloads = app.clone();
    let links = app.clone();
    let windows = app.clone();
    WebviewWindowBuilder::new(app, label, WebviewUrl::default())
        .title("UniView")
        .inner_size(1360.0, 860.0)
        .min_inner_size(480.0, 360.0)
        // Shown once the page is drawn, so that it does not flash.
        .visible(false)
        // Links in documents open in the browser and not in place of the app.
        .on_navigation(move |url| {
            let is_own = matches!(url.host_str(), Some("tauri.localhost" | "localhost")) || !matches!(url.scheme(), "http" | "https" | "mailto");
            if !is_own {
                let _ = links.opener().open_url(url.as_str(), None::<&str>);
            }
            is_own
        })
        .on_new_window(move |url, _| {
            if matches!(url.scheme(), "http" | "https" | "mailto") {
                let _ = windows.opener().open_url(url.as_str(), None::<&str>);
            }
            NewWindowResponse::Deny
        })
        // What a viewer exports goes into the folder for downloads.
        .on_download(move |_, event| {
            match event {
                DownloadEvent::Requested { destination, .. } => {
                    let Ok(folder) = downloads.path().download_dir() else { return true };
                    let name = destination.file_name().map(PathBuf::from).unwrap_or_else(|| "export".into());
                    *destination = folders::free_path(&folder, &name);
                }
                DownloadEvent::Finished { path, success, .. } => {
                    let _ = downloads.emit_to(own.as_str(), "exported", path.filter(|_| success));
                }
                _ => {}
            }
            true
        })
        .build()?;
    Ok(())
}

/// The menu at the top of the screen. The usual one closes the window with Command+W, where here a tab is closed.
#[cfg(target_os = "macos")]
fn menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{AboutMetadata, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
    // One of our own: it asks before it ends work on files.
    let quit = MenuItemBuilder::with_id(background::QUIT, "Quit UniView").accelerator("Cmd+Q").build(app)?;
    let about = AboutMetadata { version: Some(app.package_info().version.to_string()), ..Default::default() };
    let own = SubmenuBuilder::new(app, "UniView").about(Some(about)).separator().services().separator().hide().hide_others().show_all().separator().item(&quit).build()?;
    let edit = SubmenuBuilder::new(app, "Edit").undo().redo().separator().cut().copy().paste().select_all().build()?;
    let window = SubmenuBuilder::new(app, "Window").minimize().maximize().fullscreen().build()?;
    MenuBuilder::new(app).items(&[&own, &edit, &window]).build()
}

fn main() {
    if let Some(done) = association::from_installer(std::env::args().nth(1).as_deref()) {
        std::process::exit(if done { 0 } else { 1 });
    }
    let folder = std::env::current_dir().unwrap_or_default();
    let first = files_in(std::env::args(), &folder);
    let wish = background::wish_of(&std::env::args().collect::<Vec<_>>(), &folder);
    tauri::Builder::default()
        // The first one: another start only hands its files to the app that runs.
        .plugin(tauri_plugin_single_instance::init(|app, words, folder| background::hear(app, &words, Path::new(&folder))))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_window_state::Builder::default().with_state_flags(window_state()).with_denylist(&[finder::LABEL]).build())
        .manage(Waiting(Mutex::new(Some(first))))
        .manage(scan::Running::default())
        .manage(usage::Running::default())
        .manage(duplicates::Running::default())
        .manage(watch::Watches::default())
        .manage(ops::Jobs::default())
        .manage(ops::Past::default())
        .manage(Handed::default())
        .manage(update::Found::default())
        .invoke_handler(tauri::generate_handler![
            start,
            places,
            scan::list_folder,
            scan::search_folder,
            scan::stop_search,
            scan::more_found,
            scan::measure_folders,
            scan::stop_measuring,
            watch::watch,
            drives::drives,
            ops::safety,
            ops::start_job,
            ops::tidy,
            ops::files_below,
            ops::control_job,
            ops::answer_job,
            ops::new_folder,
            ops::new_file,
            ops::rename,
            ops::rename_many,
            ops::undo,
            ops::redo,
            ops::history,
            clipboard::copy_files,
            clipboard::copied_files,
            clipboard::clipboard_kind,
            clipboard::paste_as_file,
            run::look_up,
            run::run_in,
            shell::open_terminal,
            shell::system_properties,
            shell::open_with,
            speed::test_speed,
            remote::remote_servers,
            remote::remote_save,
            remote::remote_remove,
            remote::remote_test,
            remote::remote_answer,
            remote::remote_phones,
            nearby::nearby_state,
            nearby::nearby_set,
            nearby::nearby_folder,
            nearby::nearby_send,
            nearby::nearby_answer,
            nearby::nearby_cancel,
            nearby::nearby_try_again,
            nearby::nearby_confirm,
            nearby::nearby_forget_trusted,
            nearby::nearby_forget_transfer,
            names::find_everywhere,
            names::find_state,
            names::find_set,
            names::find_again,
            system_icon::file_icon,
            system_icon::shortcut_target,
            system_icon::is_package,
            system_menu::system_menu,
            system_menu::share_sheet,
            usage::disk_usage,
            usage::stop_usage,
            duplicates::find_duplicates,
            duplicates::stop_duplicates,
            duplicates::check_duplicates,
            duplicates::gone_files,
            file_entry,
            properties,
            find_part,
            search_parts,
            stop_parts_search,
            known_parts,
            forget_parts,
            pick_files,
            pick_folder,
            reveal,
            open_elsewhere,
            drag_out,
            pack,
            association,
            set_association,
            default_apps,
            background::background_state,
            background::come_forward,
            background::keep_running,
            background::start_with_system,
            background::open_by_keys,
            finder::finder_set,
            finder::finder_hold,
            finder::finder_programs,
            finder::finder_show,
            finder::finder_hide,
            finder::finder_open,
            update::newer_version,
            update::install_update,
            show_window,
            new_window
        ])
        .setup(move |app| {
            app.manage(tauri::async_runtime::block_on(server::serve())?);
            #[cfg(target_os = "macos")]
            app.set_menu(menu(app.handle())?)?;
            std::thread::spawn(send::tidy);
            std::thread::spawn(archive::tidy);
            std::thread::spawn(speed::tidy);
            let index = Index::new(app.path().app_local_data_dir()?.join("parts"));
            app.manage(index);
            app.manage(Finder::new(folders::roots().into_iter().map(|root| root.path).chain(std::env::home_dir()).collect()));
            names::start(app.handle())?;
            remote::begin(app.handle(), &app.path().app_local_data_dir()?);
            nearby::begin(app.handle())?;
            let handle = app.handle().clone();
            // Beside the window: a list of many files takes a moment to read.
            std::thread::spawn(move || handle.state::<Index>().load(&folders::roots()));
            finder::manage(app.handle());
            background::begin(app.handle(), &wish)?;
            finder::begin(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the window could not be made")
        .run(|app, event| {
            // macOS hands over files this way, also those that the app is started with.
            #[cfg(target_os = "macos")]
            if let tauri::RunEvent::Opened { urls } = &event {
                open_files(app, urls.iter().filter_map(|url| url.to_file_path().ok()).collect());
            }
            match &event {
                // The last window is closed. When the app is told to end there is a code.
                tauri::RunEvent::ExitRequested { code: None, api, .. } if background::goes_on(app) => api.prevent_exit(),
                tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } => background::closed(app, label),
                tauri::RunEvent::WindowEvent { label, event: tauri::WindowEvent::Focused(false), .. } if label == finder::LABEL => finder::blurred(app),
                // A click on the icon in the Dock.
                #[cfg(target_os = "macos")]
                tauri::RunEvent::Reopen { has_visible_windows: false, .. } => drop(background::front(app)),
                tauri::RunEvent::Exit => nearby::close(app),
                _ => {}
            }
        });
}

/// The page is drawn. Until then the window is not shown.
#[tauri::command]
fn show_window(app: AppHandle, window: tauri::WebviewWindow) {
    if window.label() == finder::LABEL {
        return finder::drawn(&app);
    }
    if background::drawn(&app, window.label()) {
        let _ = window.show();
        let _ = window.set_focus();
    }
}

/// Opens a further window, with a tab that the page writes and reads itself.
#[tauri::command]
async fn new_window(app: AppHandle, tab: Option<String>) -> Answer<()> {
    build_further(&app, tab).map_err(|error| format!("The window could not be opened: {error}"))
}

fn window_state() -> tauri_plugin_window_state::StateFlags {
    use tauri_plugin_window_state::StateFlags;
    StateFlags::SIZE | StateFlags::POSITION | StateFlags::MAXIMIZED
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_the_files_of_a_start() {
        let words = ["uniview.exe", "--flag", "a b.stp", "c.pdf"].map(String::from);
        let folder = Path::new("here");
        assert_eq!(files_in(words, folder), [folder.join("a b.stp"), folder.join("c.pdf")]);
    }
}
