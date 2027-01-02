//! Nearby: files go straight to another computer on the same network that has UniView open, without a server.
//!
//! It is off until the user turns it on. While it is off no port is open and nothing is sent.
//!
//! - `find`: computers find each other
//! - `secure`: the encrypted connection, and the code that both screens show
//! - `list`, `names`: what is sent, and where it may go here
//! - `put`, `take`: the files, out and in
//! - `again`, `journal`: how it goes on after a break, also when the app was closed
//! - `transfer`, `end`: how far it is, and why it ended
//! - `engine`: all of it together, without the window; `kept`: what stays when the app is closed

mod again;
#[cfg(test)]
mod breaks;
mod bytes;
mod end;
mod engine;
mod find;
mod journal;
mod kept;
mod list;
mod names;
mod put;
mod secure;
mod take;
#[cfg(test)]
mod tests;
mod transfer;

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use tauri::{AppHandle, Emitter, Manager};

use engine::{Engine, Reach, State};

/// Takes a lock also after a panic of another thread: what it guards is good at any time.
fn held<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Managed by the app.
pub struct Nearby(Arc<Engine>);

/// Called once when the app starts. It goes on beside the window, and only if the user has turned it on before.
pub fn begin(app: &AppHandle) -> tauri::Result<()> {
    let place = app.path().app_local_data_dir()?.join("nearby");
    let downloads = app.path().download_dir().or_else(|_| app.path().home_dir())?;
    let teller = app.clone();
    let engine = Engine::new(place, downloads.join("UniView"), Reach::NETWORK, move |state| {
        let _ = teller.emit("nearby", state);
    });
    app.manage(Nearby(engine.clone()));
    std::thread::spawn(move || engine.resume());
    Ok(())
}

/// Called when the app ends, so that the others know it at once.
pub fn close(app: &AppHandle) {
    if let Some(nearby) = app.try_state::<Nearby>() {
        nearby.0.close();
    }
}

/// Does something with it beside the window.
async fn with<T: Send + 'static>(app: &AppHandle, work: impl FnOnce(&Arc<Engine>) -> Result<T, String> + Send + 'static) -> Result<T, String> {
    let engine = app.state::<Nearby>().0.clone();
    crate::beside(move || work(&engine)).await?
}

#[tauri::command]
pub async fn nearby_state(app: AppHandle) -> Result<State, String> {
    with(&app, |engine| Ok(engine.state())).await
}

#[tauri::command]
pub async fn nearby_set(app: AppHandle, is_on: bool, name: String) -> Result<State, String> {
    with(&app, move |engine| engine.set(is_on, &name).map(|()| engine.state())).await
}

#[tauri::command]
pub async fn nearby_folder(app: AppHandle, folder: PathBuf) -> Result<State, String> {
    crate::remote::refuse(&folder)?;
    with(&app, move |engine| engine.set_folder(folder).map(|()| engine.state())).await
}

/// Gives the number of the transfer.
#[tauri::command]
pub async fn nearby_send(app: AppHandle, to: String, paths: Vec<PathBuf>) -> Result<u64, String> {
    crate::remote::refuse_any(&paths)?;
    with(&app, move |engine| {
        // What is in an archive is unpacked for it.
        let paths = paths.iter().map(|path| crate::archive::real(path)).collect::<Result<Vec<_>, _>>()?;
        engine.send(&to, paths)
    })
    .await
}

#[tauri::command]
pub async fn nearby_answer(app: AppHandle, id: u64, is_accepted: bool, is_trusted: bool) -> Result<(), String> {
    with(&app, move |engine| engine.answer(id, is_accepted, is_trusted)).await
}

/// Whether both screens show the same code. Before that nothing of the files goes out.
#[tauri::command]
pub async fn nearby_confirm(app: AppHandle, id: u64, is_same: bool) -> Result<(), String> {
    with(&app, move |engine| engine.confirm(id, is_same)).await
}

#[tauri::command]
pub async fn nearby_cancel(app: AppHandle, id: u64) -> Result<(), String> {
    with(&app, move |engine| {
        engine.cancel(id);
        Ok(())
    })
    .await
}

/// The connection broke, and the user does not want to wait for the next try.
#[tauri::command]
pub async fn nearby_try_again(app: AppHandle, id: u64) -> Result<(), String> {
    with(&app, move |engine| {
        engine.hurry(id);
        Ok(())
    })
    .await
}

/// Forgets a computer altogether: both ways are asked for again.
#[tauri::command]
pub async fn nearby_forget_trusted(app: AppHandle, key: String) -> Result<(), String> {
    with(&app, move |engine| engine.forget_trusted(&key)).await
}

#[tauri::command]
pub async fn nearby_forget_transfer(app: AppHandle, id: u64) -> Result<(), String> {
    with(&app, move |engine| {
        engine.forget_transfer(id);
        Ok(())
    })
    .await
}
