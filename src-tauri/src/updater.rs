//! In-app updates from GitHub Releases (`latest.json` of the newest published release, signed
//! with the updater key; see docs/DECISIONS.md).

use std::sync::Mutex;

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// The update found by the last check, kept for [`update_install`].
#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

/// `null` when up to date, else `{version, current, notes, date}`.
#[tauri::command]
pub async fn update_check(app: AppHandle, pending: State<'_, Pending>) -> Result<Value, String> {
    let update = app
        .updater()
        .map_err(|e| e.to_string())?
        .check()
        .await
        .map_err(|e| e.to_string())?;
    let info = update.as_ref().map(|u| {
        json!({
            "version": u.version,
            "current": u.current_version,
            "notes": u.body,
            "date": u.date.map(|d| d.to_string()),
        })
    });
    *pending.0.lock().unwrap() = update;
    Ok(info.unwrap_or(Value::Null))
}

/// Downloads and installs the update found by [`update_check`], emitting
/// `update {phase: "download", got, total}` then `{phase: "restart"}`, and restarts the app.
#[tauri::command]
pub async fn update_install(app: AppHandle, pending: State<'_, Pending>) -> Result<(), String> {
    let update = pending
        .0
        .lock()
        .unwrap()
        .take()
        .ok_or("No update to install: check again.")?;
    let mut got = 0usize;
    let progress = app.clone();
    let done = app.clone();
    update
        .download_and_install(
            move |chunk, total| {
                got += chunk;
                let _ = progress.emit(
                    "update",
                    json!({"phase": "download", "got": got, "total": total}),
                );
            },
            move || {
                let _ = done.emit("update", json!({"phase": "restart"}));
            },
        )
        .await
        .map_err(|e| e.to_string())?;
    if let Some(s) = app.try_state::<crate::state::Shared>() {
        s.log(
            "app",
            "info",
            None,
            format!("updated to {}, restarting", update.version),
        );
    }
    app.restart()
}
