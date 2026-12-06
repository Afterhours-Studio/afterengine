//! Actions on the running game, shared by the UI commands and the HTTP API.

use std::time::Duration;

use base64::Engine as _;
use serde_json::{json, Value};

use crate::state::{shots_dir, Shared};

fn current_project(state: &Shared) -> Result<String, String> {
    let st = state.status.lock().unwrap().clone();
    match (st.phase.as_str(), st.project) {
        ("running" | "loading", Some(p)) => Ok(p),
        _ => Err("no game is running; POST /play first".into()),
    }
}

/// Saves a PNG of the whole app window (UI + game pane).
async fn screenshot_app(state: &Shared) -> Result<Value, String> {
    let app = state.app.get().ok_or("app not ready")?;
    let (bytes, kind) = crate::native::capture_window_png(app).await?;
    let slug = state
        .status
        .lock()
        .unwrap()
        .project
        .clone()
        .unwrap_or_else(|| "_app".into());
    let dir = shots_dir(&slug);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = format!(
        "app-{}.png",
        chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")
    );
    let path = dir.join(&name);
    if kind == "window" {
        std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    } else {
        let tmp = dir.join(format!(".{name}.tiff"));
        std::fs::write(&tmp, &bytes).map_err(|e| e.to_string())?;
        let ok = std::process::Command::new("sips")
            .args(["-s", "format", "png"])
            .arg(&tmp)
            .arg("--out")
            .arg(&path)
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false);
        let _ = std::fs::remove_file(&tmp);
        if !ok {
            return Err("could not convert the window snapshot to PNG".into());
        }
    }
    state.log(
        "app",
        "info",
        Some(&slug),
        format!("app screenshot saved: {}", path.display()),
    );
    let out =
        json!({ "project": slug, "path": path, "file": name, "target": "app", "capture": kind });
    state.emit("screenshot", out.clone());
    Ok(out)
}

/// Captures the game canvas (exact game pixels) and saves it as a PNG;
/// `app = true` captures the whole app window instead.
pub async fn screenshot(state: &Shared, app: bool) -> Result<Value, String> {
    if app {
        return screenshot_app(state).await;
    }
    let slug = current_project(state)?;
    let res = state
        .bridge_call("screenshot", json!({}), Duration::from_secs(15))
        .await?;
    let data_url = res
        .get("dataUrl")
        .and_then(Value::as_str)
        .ok_or("bridge returned no image")?;
    let b64 = data_url
        .split_once(',')
        .map(|(_, b)| b)
        .ok_or("bad data url")?;
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(b64)
        .map_err(|e| e.to_string())?;
    let dir = shots_dir(&slug);
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let name = format!(
        "{}-{}.png",
        slug,
        chrono::Local::now().format("%Y%m%d-%H%M%S-%3f")
    );
    let path = dir.join(&name);
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    state.log(
        "app",
        "info",
        Some(&slug),
        format!("screenshot saved: {}", path.display()),
    );
    let out = json!({
        "project": slug,
        "path": path,
        "file": name,
        "width": res.get("width"),
        "height": res.get("height"),
    });
    state.emit("screenshot", out.clone());
    Ok(out)
}

/// `args` coordinates are in game-canvas pixels (the same space as /screenshot PNGs).
pub async fn input(state: &Shared, cmd: &str, args: Value) -> Result<Value, String> {
    current_project(state)?;
    let ms = args.get("ms").and_then(Value::as_f64).unwrap_or(0.0);
    let timeout = Duration::from_millis(5000 + ms as u64);
    state.bridge_call(cmd, args, timeout).await
}

pub fn list_shots(slug: &str) -> Vec<Value> {
    let dir = shots_dir(slug);
    let mut files: Vec<(std::time::SystemTime, Value)> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .filter(|e| e.path().extension().is_some_and(|x| x == "png"))
                .map(|e| {
                    let m = e.metadata().ok();
                    let t = m.as_ref().and_then(|m| m.modified().ok()).unwrap_or(std::time::UNIX_EPOCH);
                    let name = e.file_name().to_string_lossy().to_string();
                    (
                        t,
                        json!({
                            "file": name,
                            "path": e.path(),
                            "bytes": m.map(|m| m.len()),
                            "taken": chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M:%S").to_string(),
                        }),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    files.sort_by_key(|f| std::cmp::Reverse(f.0));
    files.into_iter().map(|(_, v)| v).collect()
}

pub fn stop(state: &Shared) {
    let slug = state.status.lock().unwrap().project.clone();
    state.set_status("idle", slug.as_deref(), None, None);
    state.log("app", "info", slug.as_deref(), "game stopped");
}
