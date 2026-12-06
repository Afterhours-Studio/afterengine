//! Afterengine: Godot Hub. Tauri shell + Rust core (project scan, shadow web export,
//! local HTTP API). See docs/DECISIONS.md.

mod actions;
mod builds;
mod cheats;
mod export;
mod native;
mod platform;
mod playtest;
mod projects;
mod server;
mod state;
mod tests;
mod updater;

use std::path::PathBuf;
use std::sync::Arc;

use serde_json::{json, Value};
use tauri::{Emitter, Manager, State};

use state::{AppState, LogLine, Shared};

type Cmd<T> = Result<T, String>;

#[tauri::command]
fn app_info(s: State<'_, Shared>) -> Value {
    json!({
        "port": s.port,
        "version": env!("CARGO_PKG_VERSION"),
        "root": *s.root.lock().unwrap(),
        "godot": export::godot_bin(),
        "status": *s.status.lock().unwrap(),
    })
}

#[tauri::command]
fn list_projects(s: State<'_, Shared>) -> Value {
    json!(*s.projects.lock().unwrap())
}

#[tauri::command]
async fn rescan(s: State<'_, Shared>, root: Option<String>) -> Cmd<Value> {
    let s = s.inner().clone();
    if let Some(r) = root.filter(|r| !r.trim().is_empty()) {
        let p = PathBuf::from(r.trim());
        if !p.is_dir() {
            return Err(format!("not a folder: {}", p.display()));
        }
        state::save_root(&p);
        *s.root.lock().unwrap() = p;
    }
    let root = s.root.lock().unwrap().clone();
    let list = tokio::task::spawn_blocking(move || projects::scan(&root))
        .await
        .map_err(|e| e.to_string())?;
    s.log(
        "app",
        "info",
        None,
        format!("found {} Godot projects", list.len()),
    );
    *s.projects.lock().unwrap() = list.clone();
    Ok(json!(list))
}

#[tauri::command]
async fn project_info(s: State<'_, Shared>, slug: String) -> Cmd<Value> {
    let p = s.project(&slug).ok_or("unknown project")?;
    tokio::task::spawn_blocking(move || projects::info(&p))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn play(s: State<'_, Shared>, slug: String, full: bool) -> Cmd<export::PlayResult> {
    let s = s.inner().clone();
    export::play(&s, &slug, full).await
}

#[tauri::command]
fn stop(s: State<'_, Shared>) {
    actions::stop(s.inner());
}

#[tauri::command]
async fn screenshot(s: State<'_, Shared>, target: Option<String>) -> Cmd<Value> {
    let s = s.inner().clone();
    actions::screenshot(&s, target.as_deref() == Some("app")).await
}

#[tauri::command]
fn list_shots(slug: String) -> Value {
    json!({ "dir": state::shots_dir(&slug), "shots": actions::list_shots(&slug) })
}

#[tauri::command]
fn get_logs(s: State<'_, Shared>, since: u64) -> Vec<LogLine> {
    s.logs_since(since, 5000, None)
}

#[tauri::command]
fn bridge_response(s: State<'_, Shared>, id: u64, payload: Value) {
    s.bridge_response(id, payload);
}

#[tauri::command]
fn bridge_ready(s: State<'_, Shared>, slug: String) {
    s.log("app", "info", Some(&slug), "game started");
    s.game_ready(&slug);
}

#[tauri::command]
fn game_log(s: State<'_, Shared>, slug: Option<String>, level: String, text: String) {
    let lvl = match level.as_str() {
        "error" => "error",
        "warn" => "warn",
        _ => "info",
    };
    s.log("game", lvl, slug.as_deref(), text);
}

/// Batched game console lines from the bridge.
#[tauri::command]
fn game_logs(s: State<'_, Shared>, slug: Option<String>, lines: Vec<Value>) {
    for l in lines {
        let level = match l.get("level").and_then(Value::as_str).unwrap_or("info") {
            "error" => "error",
            "warn" => "warn",
            _ => "info",
        };
        let text = l.get("text").and_then(Value::as_str).unwrap_or("");
        s.log("game", level, slug.as_deref(), text);
    }
}

/// Shows a file or folder in Finder / Explorer.
#[tauri::command]
fn reveal(path: String) -> Cmd<()> {
    platform::reveal(&PathBuf::from(&path)).map_err(|e| e.to_string())
}

/// "light", "dark" or "system": overrides the window appearance (for checking both looks
/// without touching the system setting).
pub fn set_appearance(app: &tauri::AppHandle, mode: &str) -> Result<(), String> {
    let theme = match mode {
        "light" => Some(tauri::Theme::Light),
        "dark" => Some(tauri::Theme::Dark),
        "system" | "" => None,
        other => {
            return Err(format!(
                "unknown appearance '{other}' (light, dark, system)"
            ))
        }
    };
    let w = app.get_webview_window("main").ok_or("no main window")?;
    w.set_theme(theme).map_err(|e| e.to_string())
}

#[tauri::command]
fn appearance(app: tauri::AppHandle, mode: String) -> Cmd<()> {
    set_appearance(&app, &mode)?;
    state::save_setting("appearance", json!(mode));
    Ok(())
}

/// The game's cheat rows (data/cheats.csv + ui.csv labels) for the Cheats tab.
#[tauri::command]
async fn cheats(s: State<'_, Shared>, slug: String) -> Cmd<Value> {
    let p = s.project(&slug).ok_or("unknown project")?;
    tokio::task::spawn_blocking(move || cheats::load(&p.path))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn tests_list(s: State<'_, Shared>, slug: String) -> Cmd<Value> {
    let p = s.project(&slug).ok_or("unknown project")?;
    Ok(tests::list(&p.path))
}

#[tauri::command]
async fn run_test(s: State<'_, Shared>, slug: String, file: String) -> Cmd<Value> {
    let s = s.inner().clone();
    tests::run(&s, &slug, &file).await
}

#[tauri::command]
async fn build_info(s: State<'_, Shared>, slug: String) -> Cmd<Value> {
    let p = s.project(&slug).ok_or("unknown project")?;
    let root = s.root.lock().unwrap().clone();
    tokio::task::spawn_blocking(move || builds::info(&root, &p.path, &p.slug, &p.name))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn playtests(slug: String) -> Value {
    json!(playtest::list(&slug))
}

#[tauri::command]
fn playtest_save(slug: String, name: String, steps: Value) -> Cmd<String> {
    playtest::save(&slug, &name, &steps)
}

#[tauri::command]
fn playtest_delete(slug: String, name: String) -> Cmd<()> {
    playtest::delete(&slug, &name)
}

#[tauri::command]
async fn playtest_run(s: State<'_, Shared>, steps: Vec<Value>) -> Cmd<Value> {
    let s = s.inner().clone();
    playtest::run(&s, &steps).await
}

#[tauri::command]
fn playtest_cancel() {
    playtest::cancel();
}

fn dir_size(p: &std::path::Path) -> u64 {
    let Ok(rd) = std::fs::read_dir(p) else {
        return 0;
    };
    rd.flatten()
        .map(|e| match e.file_type() {
            Ok(t) if t.is_dir() => dir_size(&e.path()),
            Ok(t) if t.is_file() => e.metadata().map(|m| m.len()).unwrap_or(0),
            _ => 0,
        })
        .sum()
}

/// Everything the Settings window shows that only the core knows.
#[tauri::command]
async fn settings_info(s: State<'_, Shared>) -> Cmd<Value> {
    let port = s.port;
    let api_on = std::net::TcpStream::connect_timeout(
        &([127, 0, 0, 1], port).into(),
        std::time::Duration::from_millis(300),
    )
    .is_ok();
    tokio::task::spawn_blocking(move || {
        let godot = export::godot_bin();
        let version = std::process::Command::new(&godot)
            .arg("--version")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|v| !v.is_empty());
        let cfg = state::load_config();
        json!({
            "godot": godot,
            "godot_version": version,
            "cache_dir": state::cache_dir(),
            "cache_bytes": dir_size(&state::cache_dir()),
            "shots_dir": state::data_dir().join("screenshots"),
            "shots_bytes": dir_size(&state::data_dir().join("screenshots")),
            "data_dir": state::data_dir(),
            "api": format!("http://127.0.0.1:{port}"),
            "api_on": api_on,
            "appearance": cfg.get("appearance").and_then(Value::as_str).unwrap_or("system"),
        })
    })
    .await
    .map_err(|e| e.to_string())
}

/// Deletes the shadow projects and web exports (all rebuilt on the next Play). Refused while
/// a game runs or exports.
#[tauri::command]
fn clear_cache(s: State<'_, Shared>) -> Cmd<()> {
    let phase = s.status.lock().unwrap().phase.clone();
    if phase != "idle" && phase != "error" {
        return Err("Stop the game first.".into());
    }
    let dir = state::cache_dir();
    if dir.exists() {
        std::fs::remove_dir_all(&dir).map_err(|e| e.to_string())?;
    }
    s.log("app", "info", None, "export cache cleared");
    Ok(())
}

fn build_menu(app: &tauri::AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{AboutMetadata, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
    let item = |id: &str, text: &str, accel: Option<&str>| {
        let mut b = MenuItemBuilder::with_id(id, text);
        if let Some(a) = accel {
            b = b.accelerator(accel_for_platform(a));
        }
        b.build(app)
    };
    let about = AboutMetadata {
        name: Some("Afterengine".into()),
        version: Some(env!("CARGO_PKG_VERSION").into()),
        comments: Some("Godot Hub: play, cheat, test and check Godot projects".into()),
        ..Default::default()
    };
    let app_menu = SubmenuBuilder::new(app, "Afterengine")
        .about(Some(about))
        .item(&item("check-updates", "Check for Updates…", None)?)
        .separator()
        .item(&item("settings", "Settings…", Some("Cmd+,"))?)
        .separator()
        .services()
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .quit()
        .build()?;
    let file = SubmenuBuilder::new(app, "File")
        .item(&item("rescan", "Rescan Projects", Some("Cmd+Shift+R"))?)
        .item(&item(
            "reveal",
            if cfg!(target_os = "macos") {
                "Show Project in Finder"
            } else {
                "Show Project in Explorer"
            },
            Some("Cmd+Alt+R"),
        )?)
        .separator()
        .close_window()
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit")
        .undo()
        .redo()
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .build()?;
    let view = SubmenuBuilder::new(app, "View")
        .item(&item("sidebar", "Toggle Sidebar", Some("Ctrl+Cmd+S"))?)
        .item(&item("back", "Back", Some("Cmd+["))?)
        .item(&item("forward", "Forward", Some("Cmd+]"))?)
        .separator()
        .item(&item("tab:overview", "Overview", Some("Cmd+1"))?)
        .item(&item("tab:cheats", "Cheats", Some("Cmd+2"))?)
        .item(&item("tab:logs", "Logs", Some("Cmd+3"))?)
        .item(&item("tab:shots", "Screenshots", Some("Cmd+4"))?)
        .item(&item("tab:playtest", "Play-test", Some("Cmd+5"))?)
        .item(&item("tab:build", "Build", Some("Cmd+6"))?)
        .item(&item("tab:tests", "Tests", Some("Cmd+7"))?)
        .separator()
        .item(&item("touch", "Toggle Touch Input", Some("Cmd+T"))?)
        .separator()
        .fullscreen()
        .build()?;
    let product = SubmenuBuilder::new(app, "Product")
        .item(&item("run", "Run", Some("Cmd+R"))?)
        .item(&item(
            "rebuild",
            "Clean Build and Run",
            Some("Cmd+Alt+Shift+R"),
        )?)
        .item(&item("stop", "Stop", Some("Cmd+."))?)
        .separator()
        .item(&item("shot", "Take Game Screenshot", Some("Cmd+Shift+S"))?)
        .item(&item(
            "shot-app",
            "Take Window Screenshot",
            Some("Cmd+Alt+Shift+S"),
        )?)
        .item(&item("clear-logs", "Clear Logs", Some("Cmd+K"))?)
        .build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .minimize()
        .maximize()
        .separator()
        .close_window()
        .build()?;
    MenuBuilder::new(app)
        .items(&[&app_menu, &file, &edit, &view, &product, &window])
        .build()
}

#[tauri::command]
fn set_category(s: State<'_, Shared>, slug: String, category: String) -> Value {
    state::save_category(&slug, &category);
    let mut list = s.projects.lock().unwrap();
    if let Some(p) = list.iter_mut().find(|p| p.slug == slug) {
        p.category = category;
    }
    json!(*list)
}

/// Opens a file with its default app (Preview for PNGs).
#[tauri::command]
fn open_path(path: String) -> Cmd<()> {
    platform::open(&PathBuf::from(&path)).map_err(|e| e.to_string())
}

/// Menu shortcuts are written the macOS way; elsewhere ⌘ becomes Ctrl (and ⌃⌘ becomes Ctrl+Alt).
fn accel_for_platform(a: &str) -> String {
    if cfg!(target_os = "macos") {
        a.to_string()
    } else {
        a.replace("Ctrl+Cmd+", "Ctrl+Alt+").replace("Cmd+", "Ctrl+")
    }
}

/// Main window. Dev loads the Vite
/// server (which proxies /game); release loads the UI from our own server, so the game iframe
/// is same-origin with the UI either way.
fn create_main_window(app: &tauri::AppHandle, port: u16) -> tauri::Result<()> {
    let url = if cfg!(debug_assertions) {
        tauri::WebviewUrl::App("index.html".into())
    } else {
        tauri::WebviewUrl::External(
            format!("http://127.0.0.1:{port}/")
                .parse()
                .expect("valid url"),
        )
    };
    let builder = tauri::WebviewWindowBuilder::new(app, "main", url)
        .title("Afterengine: Godot Hub")
        .inner_size(1440.0, 900.0)
        .min_inner_size(980.0, 600.0);
    // macOS: hidden title bar, traffic lights over the vibrant sidebar.
    #[cfg(target_os = "macos")]
    let builder = {
        use tauri::utils::config::WindowEffectsConfig;
        use tauri::window::{Effect, EffectState};
        builder
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true)
            .traffic_light_position(tauri::LogicalPosition::new(18.0, 28.0))
            .transparent(true)
            .effects(WindowEffectsConfig {
                effects: vec![Effect::Sidebar],
                state: Some(EffectState::FollowsWindowActiveState),
                radius: None,
                color: None,
                ..Default::default()
            })
    };
    // Windows and Linux keep the system title bar; the UI draws an opaque sidebar there.
    builder.build()?;
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let port = std::env::var("AFTERENGINE_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(state::DEFAULT_PORT);
    let shared: Shared = Arc::new(AppState::new(port, state::load_root()));
    {
        let root = shared.root.lock().unwrap().clone();
        *shared.projects.lock().unwrap() = projects::scan(&root);
    }
    let mut listener = server::bind(port).ok();
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(shared.clone())
        .manage(updater::Pending::default())
        .menu(build_menu)
        .on_menu_event(|app, event| {
            let _ = app.emit("menu", event.id().0.clone());
        })
        .setup(move |app| {
            let _ = shared.app.set(app.handle().clone());
            create_main_window(app.handle(), shared.port)?;
            native::keep_alive_when_occluded(app.handle());
            if let Some(mode) = state::load_config()
                .get("appearance")
                .and_then(Value::as_str)
            {
                let _ = set_appearance(app.handle(), mode);
            }
            match listener.take() {
                Some(l) => {
                    tauri::async_runtime::spawn(server::serve(shared.clone(), l));
                }
                None => shared.log(
                    "app",
                    "error",
                    None,
                    format!(
                        "port {} is busy: the API is off (another Afterengine running?)",
                        shared.port
                    ),
                ),
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            app_info,
            list_projects,
            rescan,
            project_info,
            play,
            stop,
            screenshot,
            list_shots,
            get_logs,
            bridge_response,
            bridge_ready,
            game_log,
            game_logs,
            reveal,
            cheats,
            tests_list,
            run_test,
            build_info,
            playtests,
            playtest_save,
            playtest_delete,
            playtest_run,
            playtest_cancel,
            settings_info,
            clear_cache,
            open_path,
            set_category,
            appearance,
            updater::update_check,
            updater::update_install
        ])
        .run(tauri::generate_context!())
        .expect("error while running Afterengine");
}
