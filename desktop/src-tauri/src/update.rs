//! Newer versions of the app. It asks the releases on GitHub for the newest one; what it installs must be
//! signed with the key whose public half is in `tauri.conf.json`.

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The start of the app does not wait longer for an answer.
const CHECK_TIME: Duration = Duration::from_secs(10);

/// The newer version that was found last.
#[derive(Default)]
pub struct Found(Mutex<Option<Update>>);

/// How much of the download is there, in bytes.
#[derive(Clone, Serialize)]
pub struct Progress {
    done: u64,
    all: Option<u64>,
}

/// The number of a newer version, if there is one.
#[tauri::command]
pub async fn newer_version(app: AppHandle) -> Result<Option<String>, String> {
    let updater = app.updater_builder().timeout(CHECK_TIME).build().map_err(|error| error.to_string())?;
    let update = updater.check().await.map_err(|error| error.to_string())?;
    let version = update.as_ref().map(|update| update.version.clone());
    *app.state::<Found>().0.lock().unwrap() = update;
    Ok(version)
}

/// Downloads the version that `newer_version` found, installs it and starts it.
#[tauri::command]
pub async fn install_update(app: AppHandle, progress: Channel<Progress>) -> Result<(), String> {
    let mut update = app.state::<Found>().0.lock().unwrap().clone().ok_or("There is no newer version.")?;
    // The time for the check is too short for a download.
    update.timeout = None;
    let mut done = 0;
    let tell = |bytes: usize, all| {
        done += bytes as u64;
        let _ = progress.send(Progress { done, all });
    };
    // On Windows the installer ends this app here, and starts the new one.
    crate::background::updates(&app);
    update.download_and_install(tell, || {}).await.map_err(|error| {
        crate::background::did_not_update(&app);
        error.to_string()
    })?;
    app.request_restart();
    Ok(())
}
