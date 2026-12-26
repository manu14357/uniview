// Without a console window beside the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod association;
mod folders;
mod parts;
mod server;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

use serde::Serialize;
use tauri::webview::{DownloadEvent, NewWindowResponse};
use tauri::{AppHandle, Emitter, Manager, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;

use folders::{Entry, Folder, Place};
use parts::Finder;
use server::Address;

/// Files that the system asked for before the page was there to open them.
#[derive(Default)]
struct Waiting(Mutex<Option<Vec<PathBuf>>>);

/// Counts the searches: only the last one goes on.
#[derive(Default)]
struct Searches(AtomicU64);

type Answer<T> = Result<T, String>;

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
    separator: char,
    is_mac: bool,
    version: String,
}

/// What the page needs once, at its start. From then on it gets files by the event `open-files`.
#[tauri::command]
async fn start(app: AppHandle) -> Answer<Start> {
    let files = app.state::<Waiting>().0.lock().unwrap().take().unwrap_or_default();
    let files = beside(move || entries(&files)).await?;
    Ok(Start {
        address: app.state::<Address>().inner().clone(),
        files,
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
async fn list_folder(path: PathBuf) -> Answer<Folder> {
    beside(move || folders::list(&path)).await?
}

/// Files below a folder. A new search ends the one before it.
#[tauri::command]
async fn search(app: AppHandle, path: PathBuf, words: String) -> Answer<Folder> {
    let own = app.state::<Searches>().0.fetch_add(1, Ordering::Relaxed) + 1;
    beside(move || folders::search(&path, &words, || app.state::<Searches>().0.load(Ordering::Relaxed) == own)).await?
}

#[tauri::command]
async fn file_entry(path: PathBuf) -> Answer<Entry> {
    beside(move || folders::entry(&path)).await?
}

/// A part of the assembly at `from`: by the path that the assembly stores, or near the assembly.
#[tauri::command]
async fn find_part(app: AppHandle, from: PathBuf, stored: String) -> Answer<Option<Entry>> {
    beside(move || app.state::<Finder>().find(&stored, &from)).await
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
    app.opener().reveal_item_in_dir(path).map_err(|error| error.to_string())
}

/// Opens a file with the program that the system has for it.
#[tauri::command]
fn open_elsewhere(app: AppHandle, path: String) -> Answer<()> {
    app.opener().open_path(path, None::<&str>).map_err(|error| error.to_string())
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
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
    }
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
            let _ = app.emit("open-files", files);
        }
    });
}

fn build_window(app: &AppHandle) -> tauri::Result<()> {
    let downloads = app.clone();
    let links = app.clone();
    let windows = app.clone();
    WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .title("UniView")
        .inner_size(1360.0, 860.0)
        .min_inner_size(640.0, 420.0)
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
                    let _ = downloads.emit("exported", path.filter(|_| success));
                }
                _ => {}
            }
            true
        })
        .build()?;
    Ok(())
}

fn main() {
    if let Some(done) = association::from_installer(std::env::args().nth(1).as_deref()) {
        std::process::exit(if done { 0 } else { 1 });
    }
    let folder = std::env::current_dir().unwrap_or_default();
    let first = files_in(std::env::args(), &folder);
    tauri::Builder::default()
        // The first one: another start only hands its files to the app that runs.
        .plugin(tauri_plugin_single_instance::init(|app, words, folder| open_files(app, files_in(words, Path::new(&folder)))))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_window_state::Builder::default().with_state_flags(window_state()).build())
        .manage(Waiting(Mutex::new(Some(first))))
        .manage(Finder::default())
        .manage(Searches::default())
        .invoke_handler(tauri::generate_handler![
            start,
            places,
            list_folder,
            search,
            file_entry,
            find_part,
            pick_files,
            pick_folder,
            reveal,
            open_elsewhere,
            association,
            set_association,
            default_apps,
            show_window
        ])
        .setup(|app| {
            app.manage(tauri::async_runtime::block_on(server::serve())?);
            build_window(app.handle())?;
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
            let _ = (app, event);
        });
}

/// The page is drawn. Until then the window is not shown.
#[tauri::command]
fn show_window(app: AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.set_focus();
    }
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
