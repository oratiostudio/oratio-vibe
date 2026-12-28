//! The watcher in the app: what it is told by the window, and the events it sends there. The rules are in `project-watch`.
//! The settings file is written here, only when the window hands over a folder and a switch the owner chose.

use crate::{blocking, data_dir};
use project_core::settings::{self, Saved, Settings};
use project_watch::{Snapshot, Watcher};
use serde::Serialize;
use std::sync::Arc;
use tauri::{Emitter, Manager};

pub const EVENT: &str = "watch";

pub struct Watch(Arc<Watcher>);

impl Watch {
    pub fn pause(&self, on: bool) {
        self.0.pause(on);
    }

    /// The folder and the "GitHub PRs" switch in force, which can be newer than the settings file.
    pub fn chosen(&self) -> Option<(String, bool)> {
        self.0.snapshot().list.map(|l| (l.root, l.use_gh))
    }
}

/// Start watching what is saved. Without a usable file nothing is read until the window says what to watch.
pub fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let staying = crate::stay::setup(app.handle())?;
    let data = data_dir(app.handle())?;
    let to = app.handle().clone();
    let watcher = Watcher::start(Some(data.clone()), move |event| {
        // a window that is gone needs no news
        let _ = to.emit(EVENT, event);
    })?;
    watcher.pause(staying.paused);
    if let Saved::Read(saved) = settings::read(&data) {
        watcher.watch_saved(saved);
    }
    app.manage(Watch(Arc::new(watcher)));
    Ok(())
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedSettings {
    /// saved | missing | damaged
    state: &'static str,
    settings: Option<Settings>,
}

#[tauri::command]
pub async fn settings_cmd(app: tauri::AppHandle) -> Result<SavedSettings, String> {
    let data = data_dir(&app)?;
    blocking(move || match settings::read(&data) {
        Saved::Read(s) => SavedSettings {
            state: "saved",
            settings: Some(s),
        },
        Saved::Missing => SavedSettings {
            state: "missing",
            settings: None,
        },
        Saved::Damaged(_) => SavedSettings {
            state: "damaged",
            settings: None,
        },
    })
    .await
}

/// Watch this folder, and keep the choice. The same choice again reads everything again. `by_itself`: the window hands over
/// what it knew when nothing usable was saved, which a pause holds back as it does everything that nobody clicked.
/// Resolves to why it could not be
/// saved, if so; it is watched all the same.
#[tauri::command]
pub async fn watch_cmd(
    app: tauri::AppHandle,
    watch: tauri::State<'_, Watch>,
    root: String,
    use_gh: bool,
    by_itself: bool,
) -> Result<Option<String>, String> {
    let data = data_dir(&app)?;
    let watcher = watch.0.clone();
    blocking(move || {
        let chosen = Settings { root, use_gh };
        let saved = settings::write(&data, &chosen);
        if by_itself {
            watcher.watch_saved(chosen);
        } else {
            watcher.watch(chosen);
        }
        saved.err()
    })
    .await
}

#[tauri::command]
pub async fn watch_snapshot_cmd(watch: tauri::State<'_, Watch>) -> Result<Snapshot, String> {
    let watcher = watch.0.clone();
    blocking(move || watcher.snapshot()).await
}

/// Read one project again and wait for it.
#[tauri::command]
pub async fn watch_refresh_cmd(watch: tauri::State<'_, Watch>, path: String) -> Result<(), String> {
    let watcher = watch.0.clone();
    blocking(move || watcher.refresh(&path)).await?
}

/// The project whose page is open, or none.
#[tauri::command]
pub async fn watch_screen_cmd(
    watch: tauri::State<'_, Watch>,
    path: Option<String>,
) -> Result<(), String> {
    let watcher = watch.0.clone();
    blocking(move || watcher.on_screen(path)).await
}

/// List the sessions and the runner's jobs now, and wait for it.
#[tauri::command]
pub async fn watch_work_cmd(watch: tauri::State<'_, Watch>) -> Result<(), String> {
    let watcher = watch.0.clone();
    blocking(move || watcher.refresh_work()).await?
}
