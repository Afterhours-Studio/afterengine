//! Local HTTP server on 127.0.0.1: the API for scripts and agents, plus static hosting of
//! the web exports (with the input/screenshot bridge injected), icons and screenshots.

use std::path::{Component, Path, PathBuf};

use axum::body::Body;
use axum::extract::{Path as UrlPath, Query, Request, State};
use axum::http::{header, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::state::{shots_dir, Shared};
use crate::{actions, export, projects};

const BRIDGE_JS: &str = include_str!("bridge.js");

type ApiResult = Result<Json<Value>, (StatusCode, Json<Value>)>;

fn err(code: StatusCode, msg: impl Into<String>) -> (StatusCode, Json<Value>) {
    (code, Json(json!({ "ok": false, "error": msg.into() })))
}

/// Binds 127.0.0.1:<port> synchronously, so the window can load from it right away.
pub fn bind(port: u16) -> std::io::Result<std::net::TcpListener> {
    let l = std::net::TcpListener::bind(std::net::SocketAddr::from(([127, 0, 0, 1], port)))?;
    l.set_nonblocking(true)?;
    Ok(l)
}

pub async fn serve(state: Shared, listener: std::net::TcpListener) {
    let port = state.port;
    let app = Router::new()
        .route("/api", get(index))
        .route(
            "/health",
            get(|| async { Json(json!({ "ok": true, "app": "afterengine" })) }),
        )
        .route("/projects", get(list_projects))
        .route("/projects/{slug}", get(project_info))
        .route("/status", get(status))
        .route("/play", post(play))
        .route("/stop", post(stop))
        .route("/screenshot", post(screenshot))
        .route("/tap", post(tap))
        .route("/swipe", post(swipe))
        .route("/perf", post(perf))
        .route("/cheats/{slug}", get(cheat_list))
        .route("/cheat", post(cheat))
        .route("/tests/{slug}", get(test_list))
        .route("/test", post(test_run))
        .route("/builds/{slug}", get(build_info))
        .route("/playtests/{slug}", get(playtest_list))
        .route("/playtest", post(playtest_run))
        .route("/logs", get(logs))
        .route("/appearance", post(appearance))
        .route("/tab", post(tab))
        .route("/menu", post(menu))
        .route("/shots/{slug}", get(shots))
        .route("/shots/{slug}/{file}", get(shot_file))
        .route("/icon/{slug}", get(icon))
        .route(
            "/bridge.js",
            get(|| async { ([(header::CONTENT_TYPE, "text/javascript")], BRIDGE_JS) }),
        )
        .route("/game/{slug}/{*path}", get(game_file))
        .fallback(get(ui_asset))
        .layer(middleware::from_fn_with_state(port, host_guard))
        .with_state(state.clone());
    let addr = listener
        .local_addr()
        .map(|a| a.to_string())
        .unwrap_or_default();
    match tokio::net::TcpListener::from_std(listener) {
        Ok(listener) => {
            state.log(
                "app",
                "info",
                None,
                format!("API listening on http://{addr}"),
            );
            if let Err(e) = axum::serve(listener, app).await {
                state.log("app", "error", None, format!("API server stopped: {e}"));
            }
        }
        Err(e) => state.log("app", "error", None, format!("cannot use {addr}: {e}")),
    }
}

/// The app UI (frontend bundled in the binary). The release window loads it from here so the
/// game iframe is same-origin with the UI (see docs/DECISIONS.md).
async fn ui_asset(State(s): State<Shared>, uri: axum::http::Uri) -> Response {
    let Some(app) = s.app.get() else {
        return StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    let path = match uri.path() {
        "/" | "" => "index.html".to_string(),
        p => p.trim_start_matches('/').to_string(),
    };
    match app.asset_resolver().get(path) {
        Some(asset) => (
            [
                (header::CONTENT_TYPE, asset.mime_type.clone()),
                (header::CACHE_CONTROL, "no-store".to_string()),
            ],
            asset.bytes.clone(),
        )
            .into_response(),
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

/// Rejects requests whose Host is not localhost (blocks DNS-rebinding from web pages).
async fn host_guard(State(port): State<u16>, req: Request, next: Next) -> Response {
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    let ok = [format!("127.0.0.1:{port}"), format!("localhost:{port}")]
        .iter()
        .any(|h| h == host);
    if !ok {
        return (StatusCode::FORBIDDEN, "bad host").into_response();
    }
    next.run(req).await
}

async fn index(State(s): State<Shared>) -> Json<Value> {
    Json(json!({
        "app": "Afterengine: Godot Hub",
        "port": s.port,
        "routes": [
            "GET /projects", "GET /projects/{slug}", "GET /status",
            "POST /play {project, full?}", "POST /stop",
            "POST /screenshot {target?: \"game\"|\"app\"}", "POST /tap {x,y}", "POST /swipe {x1,y1,x2,y2,ms}", "POST /perf {seconds?}", "GET /cheats/{slug}", "POST /cheat {id, value?}",
            "GET /tests/{slug}", "POST /test {project, file}", "GET /builds/{slug}",
            "GET /playtests/{slug}", "POST /playtest {project, name} or {steps}",
            "GET /logs?since=&limit=&source=export|game|app", "POST /appearance {mode: light|dark|system}", "POST /tab {tab}", "POST /menu {id}", "GET /shots/{slug}"
        ]
    }))
}

async fn list_projects(State(s): State<Shared>) -> Json<Value> {
    let list = s.projects.lock().unwrap().clone();
    Json(json!({ "root": *s.root.lock().unwrap(), "projects": list }))
}

async fn project_info(State(s): State<Shared>, UrlPath(slug): UrlPath<String>) -> ApiResult {
    let p = s
        .project(&slug)
        .ok_or_else(|| err(StatusCode::NOT_FOUND, "unknown project"))?;
    Ok(Json(
        tokio::task::spawn_blocking(move || projects::info(&p))
            .await
            .unwrap_or(Value::Null),
    ))
}

async fn status(State(s): State<Shared>) -> Json<Value> {
    Json(json!(*s.status.lock().unwrap()))
}

#[derive(Deserialize)]
struct PlayReq {
    project: String,
    #[serde(default)]
    full: bool,
}

/// Resolves a slug, a folder path or a display name to a project slug.
fn resolve(s: &Shared, key: &str) -> Option<String> {
    let list = s.projects.lock().unwrap();
    let k = key.trim().trim_end_matches('/');
    list.iter()
        .find(|p| p.slug == k || p.path.to_string_lossy() == k)
        .or_else(|| list.iter().find(|p| p.name.eq_ignore_ascii_case(k)))
        .or_else(|| list.iter().find(|p| p.slug == format!("godot-{k}")))
        .map(|p| p.slug.clone())
}

async fn play(State(s): State<Shared>, Json(req): Json<PlayReq>) -> ApiResult {
    let slug = resolve(&s, &req.project).ok_or_else(|| {
        err(
            StatusCode::NOT_FOUND,
            format!("unknown project '{}'", req.project),
        )
    })?;
    s.emit("select-project", slug.clone());
    export::play(&s, &slug, req.full)
        .await
        .map(|r| Json(json!({ "ok": true, "result": r })))
        .map_err(|e| err(StatusCode::INTERNAL_SERVER_ERROR, e))
}

async fn stop(State(s): State<Shared>) -> Json<Value> {
    actions::stop(&s);
    Json(json!({ "ok": true }))
}

async fn screenshot(State(s): State<Shared>, body: Option<Json<Value>>) -> ApiResult {
    let app = body
        .as_ref()
        .and_then(|b| b.get("target"))
        .and_then(Value::as_str)
        == Some("app");
    actions::screenshot(&s, app)
        .await
        .map(|v| Json(json!({ "ok": true, "result": v })))
        .map_err(|e| err(StatusCode::CONFLICT, e))
}

async fn tap(State(s): State<Shared>, Json(args): Json<Value>) -> ApiResult {
    actions::input(&s, "tap", args)
        .await
        .map(|v| Json(json!({ "ok": true, "result": v })))
        .map_err(|e| err(StatusCode::CONFLICT, e))
}

/// Frame timing of the running game: `{seconds: N}` measures fresh for N s (max 20).
async fn perf(State(s): State<Shared>, body: Option<Json<Value>>) -> ApiResult {
    let args = body.map(|b| b.0).unwrap_or(json!({}));
    let secs = args
        .get("seconds")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
        .min(20.0);
    actions::input(&s, "perf", json!({ "seconds": secs, "ms": secs * 1000.0 }))
        .await
        .map(|v| Json(json!({ "ok": true, "result": v })))
        .map_err(|e| err(StatusCode::CONFLICT, e))
}

/// Cheat rows of a project (data/cheats.csv), as the Cheats tab shows them.
async fn cheat_list(State(s): State<Shared>, UrlPath(slug): UrlPath<String>) -> ApiResult {
    let p = resolve(&s, &slug)
        .and_then(|k| s.project(&k))
        .ok_or_else(|| err(StatusCode::NOT_FOUND, format!("unknown project '{slug}'")))?;
    Ok(Json(
        tokio::task::spawn_blocking(move || crate::cheats::load(&p.path))
            .await
            .unwrap_or(Value::Null),
    ))
}

/// Runs a cheat in the running game through its hub bridge; answers with the game's state after it.
async fn cheat(State(s): State<Shared>, Json(args): Json<Value>) -> ApiResult {
    if args
        .get("id")
        .and_then(Value::as_str)
        .is_none_or(str::is_empty)
    {
        return Err(err(StatusCode::BAD_REQUEST, "id is required"));
    }
    actions::input(&s, "cheat", args)
        .await
        .map(|v| Json(json!({ "ok": true, "result": v })))
        .map_err(|e| err(StatusCode::CONFLICT, e))
}

fn project_for(
    s: &Shared,
    key: &str,
) -> Result<crate::projects::Project, (StatusCode, Json<Value>)> {
    resolve(s, key)
        .and_then(|k| s.project(&k))
        .ok_or_else(|| err(StatusCode::NOT_FOUND, format!("unknown project '{key}'")))
}

async fn test_list(State(s): State<Shared>, UrlPath(slug): UrlPath<String>) -> ApiResult {
    let p = project_for(&s, &slug)?;
    Ok(Json(crate::tests::list(&p.path)))
}

#[derive(Deserialize)]
struct TestReq {
    project: String,
    file: String,
}

/// Runs one GUT test file (`res://tests/…/test_x.gd`) in the shadow project; waits for the result.
async fn test_run(State(s): State<Shared>, Json(req): Json<TestReq>) -> ApiResult {
    let p = project_for(&s, &req.project)?;
    crate::tests::run(&s, &p.slug, &req.file)
        .await
        .map(|v| Json(json!({ "ok": true, "result": v })))
        .map_err(|e| err(StatusCode::CONFLICT, e))
}

async fn build_info(State(s): State<Shared>, UrlPath(slug): UrlPath<String>) -> ApiResult {
    let p = project_for(&s, &slug)?;
    let root = s.root.lock().unwrap().clone();
    Ok(Json(
        tokio::task::spawn_blocking(move || crate::builds::info(&root, &p.path, &p.slug, &p.name))
            .await
            .unwrap_or(Value::Null),
    ))
}

async fn playtest_list(State(s): State<Shared>, UrlPath(slug): UrlPath<String>) -> ApiResult {
    let p = project_for(&s, &slug)?;
    Ok(Json(json!({ "playtests": crate::playtest::list(&p.slug) })))
}

/// Replays a saved play-test (`{project, name}`) or inline `{steps}` into the running game.
async fn playtest_run(State(s): State<Shared>, Json(req): Json<Value>) -> ApiResult {
    let steps: Vec<Value> = if let Some(steps) = req.get("steps").and_then(Value::as_array) {
        steps.clone()
    } else {
        let key = req
            .get("project")
            .and_then(Value::as_str)
            .ok_or_else(|| err(StatusCode::BAD_REQUEST, "project and name, or steps"))?;
        let name = req
            .get("name")
            .and_then(Value::as_str)
            .ok_or_else(|| err(StatusCode::BAD_REQUEST, "name is required"))?;
        let p = project_for(&s, key)?;
        let steps = crate::playtest::list(&p.slug)
            .into_iter()
            .find(|t| t["name"] == name)
            .and_then(|t| t["steps"].as_array().cloned())
            .ok_or_else(|| err(StatusCode::NOT_FOUND, format!("no play-test '{name}'")))?;
        s.emit(
            "playtest",
            json!({ "phase": "open", "slug": p.slug, "name": name }),
        );
        steps
    };
    crate::playtest::run(&s, &steps)
        .await
        .map(|v| Json(json!({ "ok": true, "result": v })))
        .map_err(|e| err(StatusCode::CONFLICT, e))
}

async fn swipe(State(s): State<Shared>, Json(args): Json<Value>) -> ApiResult {
    actions::input(&s, "swipe", args)
        .await
        .map(|v| Json(json!({ "ok": true, "result": v })))
        .map_err(|e| err(StatusCode::CONFLICT, e))
}

#[derive(Deserialize)]
struct TabReq {
    tab: String,
}

/// Switches the middle tab (overview, cheats, logs, shots, playtest, build, tests).
async fn tab(State(s): State<Shared>, Json(req): Json<TabReq>) -> ApiResult {
    const TABS: &[&str] = &[
        "overview", "cheats", "logs", "shots", "playtest", "build", "tests",
    ];
    if !TABS.contains(&req.tab.as_str()) {
        return Err(err(
            StatusCode::BAD_REQUEST,
            format!("tab must be one of {TABS:?}"),
        ));
    }
    s.emit("menu", format!("tab:{}", req.tab));
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct MenuReq {
    id: String,
}

/// Runs an app menu command as if picked from the menu bar (e.g. "settings", "touch").
async fn menu(State(s): State<Shared>, Json(req): Json<MenuReq>) -> ApiResult {
    const IDS: &[&str] = &[
        "settings",
        "run",
        "rebuild",
        "stop",
        "shot",
        "shot-app",
        "clear-logs",
        "touch",
        "rescan",
        "reveal",
        "close-sheet",
        "sidebar",
        "back",
        "forward",
        "app-menu",
        "aspect-menu",
        "scale-1",
        "scale-2",
    ];
    if !IDS.contains(&req.id.as_str()) && !req.id.starts_with("tab:") {
        return Err(err(
            StatusCode::BAD_REQUEST,
            format!("id must be one of {IDS:?} or tab:<name>"),
        ));
    }
    s.emit("menu", req.id);
    Ok(Json(json!({ "ok": true })))
}

#[derive(Deserialize)]
struct AppearanceReq {
    mode: String,
}

async fn appearance(State(s): State<Shared>, Json(req): Json<AppearanceReq>) -> ApiResult {
    let app = s
        .app
        .get()
        .ok_or_else(|| err(StatusCode::SERVICE_UNAVAILABLE, "app not ready"))?;
    crate::set_appearance(app, &req.mode).map_err(|e| err(StatusCode::BAD_REQUEST, e))?;
    Ok(Json(json!({ "ok": true, "mode": req.mode })))
}

#[derive(Deserialize)]
struct LogQuery {
    since: Option<u64>,
    limit: Option<usize>,
    source: Option<String>,
}

async fn logs(State(s): State<Shared>, Query(q): Query<LogQuery>) -> Json<Value> {
    let lines = s.logs_since(
        q.since.unwrap_or(0),
        q.limit.unwrap_or(500),
        q.source.as_deref(),
    );
    let last = lines.last().map(|l| l.seq).unwrap_or(q.since.unwrap_or(0));
    Json(json!({ "last": last, "lines": lines }))
}

async fn shots(UrlPath(slug): UrlPath<String>) -> Json<Value> {
    Json(json!({ "dir": shots_dir(&slug), "shots": actions::list_shots(&slug) }))
}

fn safe_join(base: &Path, rel: &str) -> Option<PathBuf> {
    let rel = Path::new(rel);
    if rel.components().any(|c| !matches!(c, Component::Normal(_))) {
        return None;
    }
    Some(base.join(rel))
}

fn mime(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "html" => "text/html; charset=utf-8",
        "js" => "text/javascript",
        "wasm" => "application/wasm",
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "jpg" | "jpeg" => "image/jpeg",
        "json" => "application/json",
        "css" => "text/css",
        _ => "application/octet-stream",
    }
}

async fn send_file(path: PathBuf) -> Response {
    match tokio::fs::read(&path).await {
        Ok(bytes) => {
            let mut r = Response::new(Body::from(bytes));
            r.headers_mut()
                .insert(header::CONTENT_TYPE, HeaderValue::from_static(mime(&path)));
            r.headers_mut()
                .insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
            r
        }
        Err(_) => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

async fn shot_file(UrlPath((slug, file)): UrlPath<(String, String)>) -> Response {
    match safe_join(&shots_dir(&slug), &file) {
        Some(p) if !slug.contains('/') && !slug.contains("..") => send_file(p).await,
        _ => StatusCode::BAD_REQUEST.into_response(),
    }
}

async fn icon(State(s): State<Shared>, UrlPath(slug): UrlPath<String>) -> Response {
    match s.project(&slug).and_then(|p| p.icon) {
        Some(p) => send_file(p).await,
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

async fn game_file(UrlPath((slug, path)): UrlPath<(String, String)>) -> Response {
    if slug.contains('/') || slug.contains("..") {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let Some(p) = safe_join(&export::web_dir(&slug), &path) else {
        return StatusCode::BAD_REQUEST.into_response();
    };
    if path == "index.html" {
        // Inject the bridge before anything else so it can hook getContext and console.
        return match tokio::fs::read_to_string(&p).await {
            Ok(html) => {
                let tag = "<script src=\"/bridge.js\"></script>";
                let html = match html.find("<head>") {
                    Some(i) => format!("{}{}{}", &html[..i + 6], tag, &html[i + 6..]),
                    None => format!("{tag}{html}"),
                };
                (
                    [
                        (header::CONTENT_TYPE, "text/html; charset=utf-8"),
                        (header::CACHE_CONTROL, "no-store"),
                    ],
                    html,
                )
                    .into_response()
            }
            Err(_) => (StatusCode::NOT_FOUND, "not exported yet").into_response(),
        };
    }
    send_file(p).await
}
