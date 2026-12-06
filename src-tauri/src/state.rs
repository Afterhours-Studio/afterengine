//! Shared state between the Tauri commands, the HTTP API and the export runner.

use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use serde::Serialize;
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;

use crate::projects::Project;

pub const DEFAULT_PORT: u16 = 47800;
const MAX_LOG_LINES: usize = 5000;

#[derive(Clone, Serialize)]
pub struct LogLine {
    pub seq: u64,
    pub ts: i64,
    /// "export", "game" or "app"
    pub source: String,
    /// "info", "warn" or "error"
    pub level: String,
    pub project: Option<String>,
    pub text: String,
}

#[derive(Clone, Serialize, Default)]
pub struct PlayStatus {
    /// "idle", "exporting", "loading", "running", "error"
    pub phase: String,
    pub project: Option<String>,
    pub url: Option<String>,
    pub detail: Option<String>,
}

pub struct AppState {
    pub port: u16,
    pub root: Mutex<PathBuf>,
    pub projects: Mutex<Vec<Project>>,
    pub logs: Mutex<VecDeque<LogLine>>,
    log_seq: AtomicU64,
    next_id: AtomicU64,
    pending: Mutex<HashMap<u64, oneshot::Sender<Value>>>,
    pub ready_waiter: Mutex<Option<(String, oneshot::Sender<()>)>>,
    pub status: Mutex<PlayStatus>,
    /// Serialises exports: one Godot export at a time.
    pub play_lock: tokio::sync::Mutex<()>,
    pub app: OnceLock<AppHandle>,
}

pub type Shared = Arc<AppState>;

impl AppState {
    pub fn new(port: u16, root: PathBuf) -> Self {
        Self {
            port,
            root: Mutex::new(root),
            projects: Mutex::new(Vec::new()),
            logs: Mutex::new(VecDeque::new()),
            log_seq: AtomicU64::new(0),
            next_id: AtomicU64::new(1),
            pending: Mutex::new(HashMap::new()),
            ready_waiter: Mutex::new(None),
            status: Mutex::new(PlayStatus {
                phase: "idle".into(),
                ..Default::default()
            }),
            play_lock: tokio::sync::Mutex::new(()),
            app: OnceLock::new(),
        }
    }

    pub fn emit<S: Serialize + Clone>(&self, event: &str, payload: S) {
        if let Some(app) = self.app.get() {
            let _ = app.emit(event, payload);
        }
    }

    pub fn log(&self, source: &str, level: &str, project: Option<&str>, text: impl Into<String>) {
        let line = LogLine {
            seq: self.log_seq.fetch_add(1, Ordering::SeqCst) + 1,
            ts: chrono::Local::now().timestamp_millis(),
            source: source.into(),
            level: level.into(),
            project: project.map(str::to_string),
            text: text.into(),
        };
        {
            let mut logs = self.logs.lock().unwrap();
            logs.push_back(line.clone());
            while logs.len() > MAX_LOG_LINES {
                logs.pop_front();
            }
        }
        self.emit("log", line);
    }

    pub fn logs_since(&self, since: u64, limit: usize, source: Option<&str>) -> Vec<LogLine> {
        let logs = self.logs.lock().unwrap();
        let mut out: Vec<LogLine> = logs
            .iter()
            .filter(|l| l.seq > since && source.is_none_or(|s| l.source == s))
            .cloned()
            .collect();
        if out.len() > limit {
            out.drain(..out.len() - limit);
        }
        out
    }

    pub fn set_status(
        &self,
        phase: &str,
        project: Option<&str>,
        url: Option<&str>,
        detail: Option<&str>,
    ) {
        let st = PlayStatus {
            phase: phase.into(),
            project: project.map(str::to_string),
            url: url.map(str::to_string),
            detail: detail.map(str::to_string),
        };
        *self.status.lock().unwrap() = st.clone();
        self.emit("status", st);
    }

    pub fn project(&self, slug: &str) -> Option<Project> {
        self.projects
            .lock()
            .unwrap()
            .iter()
            .find(|p| p.slug == slug)
            .cloned()
    }

    /// Sends a command to the game iframe (through the UI) and waits for its answer.
    pub async fn bridge_call(
        &self,
        cmd: &str,
        args: Value,
        timeout: Duration,
    ) -> Result<Value, String> {
        if self.app.get().is_none() {
            return Err("app window not ready".into());
        }
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().unwrap().insert(id, tx);
        self.emit(
            "bridge-request",
            json!({ "id": id, "cmd": cmd, "args": args }),
        );
        let res = tokio::time::timeout(timeout, rx).await;
        self.pending.lock().unwrap().remove(&id);
        match res {
            Ok(Ok(v)) => {
                if let Some(err) = v.get("error").and_then(Value::as_str) {
                    Err(err.to_string())
                } else {
                    Ok(v.get("result").cloned().unwrap_or(Value::Null))
                }
            }
            Ok(Err(_)) => Err("bridge dropped the request".into()),
            Err(_) => Err(format!(
                "no answer from the game pane after {}s (is a game running?)",
                timeout.as_secs()
            )),
        }
    }

    pub fn bridge_response(&self, id: u64, payload: Value) {
        if let Some(tx) = self.pending.lock().unwrap().remove(&id) {
            let _ = tx.send(payload);
        }
    }

    pub fn game_ready(&self, slug: &str) {
        let mut w = self.ready_waiter.lock().unwrap();
        if w.as_ref().is_some_and(|(s, _)| s == slug) {
            if let Some((_, tx)) = w.take() {
                let _ = tx.send(());
            }
        }
    }
}

pub fn data_dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("afterengine")
}

pub fn cache_dir() -> PathBuf {
    dirs::cache_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("afterengine")
}

pub fn shots_dir(slug: &str) -> PathBuf {
    data_dir().join("screenshots").join(slug)
}

fn config_path() -> PathBuf {
    data_dir().join("config.json")
}

pub fn load_config() -> Value {
    std::fs::read_to_string(config_path())
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({}))
}

fn save_config(cfg: &Value) {
    let _ = std::fs::create_dir_all(data_dir());
    let _ = std::fs::write(
        config_path(),
        serde_json::to_string_pretty(cfg).unwrap_or_default(),
    );
}

/// Stores one top-level key of config.json.
pub fn save_setting(key: &str, value: Value) {
    let mut cfg = load_config();
    cfg[key] = value;
    save_config(&cfg);
}

/// First-run projects folder: `AFTERENGINE_ROOT`, else `~/Projects/Godot Projects` when it
/// exists, else `~/Projects`, else home. Changed in Settings afterwards.
fn default_root() -> PathBuf {
    if let Some(r) = std::env::var_os("AFTERENGINE_ROOT").filter(|r| !r.is_empty()) {
        return PathBuf::from(r);
    }
    let home = dirs::home_dir().unwrap_or_else(|| PathBuf::from("/"));
    [home.join("Projects/Godot Projects"), home.join("Projects")]
        .into_iter()
        .find(|p| p.is_dir())
        .unwrap_or(home)
}

pub fn load_root() -> PathBuf {
    load_config()
        .get("root")
        .and_then(Value::as_str)
        .map(PathBuf::from)
        .unwrap_or_else(default_root)
}

pub fn save_root(root: &std::path::Path) {
    let mut cfg = load_config();
    cfg["root"] = json!(root);
    save_config(&cfg);
}

/// Status per project slug (Prototype, Production, Released; "" = none, shown only under All):
/// the saved choice, else Prototype.
pub fn category_for(slug: &str) -> String {
    if let Some(c) = load_config()
        .get("statuses")
        .and_then(|c| c.get(slug))
        .and_then(Value::as_str)
    {
        return c.to_string();
    }
    "Prototype".to_string()
}

pub fn save_category(slug: &str, category: &str) {
    let mut cfg = load_config();
    if !cfg.get("statuses").is_some_and(Value::is_object) {
        cfg["statuses"] = json!({});
    }
    cfg["statuses"][slug] = json!(category);
    save_config(&cfg);
}
