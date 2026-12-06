//! Play-test tab: recorded input scripts per project (tap, swipe, wait, screenshot, cheat),
//! saved as JSON in the app's data folder and replayed into the running game.

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::actions;
use crate::state::{data_dir, Shared};

static CANCEL: AtomicBool = AtomicBool::new(false);
static RUNNING: AtomicBool = AtomicBool::new(false);

fn dir(slug: &str) -> PathBuf {
    data_dir().join("playtests").join(slug)
}

/// Names are kept to letters, digits, space, dash and underscore (they become file names).
pub fn clean_name(name: &str) -> Option<String> {
    let n: String = name
        .trim()
        .chars()
        .filter(|c| c.is_alphanumeric() || " -_".contains(*c))
        .collect();
    let n = n.trim().to_string();
    (!n.is_empty() && n.len() <= 80).then_some(n)
}

pub fn list(slug: &str) -> Vec<Value> {
    let Ok(rd) = std::fs::read_dir(dir(slug)) else {
        return vec![];
    };
    let mut v: Vec<Value> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| {
            let text = std::fs::read_to_string(e.path()).ok()?;
            let data: Value = serde_json::from_str(&text).ok()?;
            let name = e.path().file_stem()?.to_string_lossy().to_string();
            let modified = e.metadata().ok()?.modified().ok()?;
            Some(json!({
                "name": name,
                "steps": data.get("steps").cloned().unwrap_or(json!([])),
                "modified": chrono::DateTime::<chrono::Local>::from(modified).format("%Y-%m-%d %H:%M").to_string(),
            }))
        })
        .collect();
    v.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    v
}

pub fn save(slug: &str, name: &str, steps: &Value) -> Result<String, String> {
    let name = clean_name(name).ok_or("use letters, digits, spaces, - or _ for the name")?;
    if !steps.is_array() {
        return Err("steps must be a list".into());
    }
    std::fs::create_dir_all(dir(slug)).map_err(|e| e.to_string())?;
    let body = json!({ "version": 1, "project": slug, "steps": steps });
    std::fs::write(
        dir(slug).join(format!("{name}.json")),
        serde_json::to_string_pretty(&body).unwrap(),
    )
    .map_err(|e| e.to_string())?;
    Ok(name)
}

pub fn delete(slug: &str, name: &str) -> Result<(), String> {
    let name = clean_name(name).ok_or("bad name")?;
    std::fs::remove_file(dir(slug).join(format!("{name}.json"))).map_err(|e| e.to_string())
}

pub fn cancel() {
    CANCEL.store(true, Ordering::SeqCst);
}

/// Replays `steps` into the running game. Emits `playtest {index, total}` per step.
pub async fn run(state: &Shared, steps: &[Value]) -> Result<Value, String> {
    if RUNNING.swap(true, Ordering::SeqCst) {
        return Err("a play-test is already running".into());
    }
    CANCEL.store(false, Ordering::SeqCst);
    let t0 = Instant::now();
    let mut shots = Vec::new();
    let mut error = None;
    let total = steps.len();
    for (i, step) in steps.iter().enumerate() {
        if CANCEL.load(Ordering::SeqCst) {
            error = Some("stopped".to_string());
            break;
        }
        state.emit(
            "playtest",
            json!({ "index": i, "total": total, "phase": "step" }),
        );
        let kind = step.get("kind").and_then(Value::as_str).unwrap_or("");
        let r: Result<(), String> = async {
            match kind {
                "wait" => {
                    let ms = step
                        .get("ms")
                        .and_then(Value::as_u64)
                        .unwrap_or(500)
                        .min(30_000);
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                }
                "tap" | "swipe" | "cheat" => {
                    actions::input(state, kind, step.clone()).await?;
                }
                "shot" => {
                    let v = actions::screenshot(state, false).await?;
                    shots.push(v.get("path").cloned().unwrap_or(Value::Null));
                }
                other => return Err(format!("unknown step kind '{other}'")),
            }
            Ok(())
        }
        .await;
        if let Err(e) = r {
            error = Some(format!("step {}: {e}", i + 1));
            break;
        }
    }
    RUNNING.store(false, Ordering::SeqCst);
    let res = json!({
        "ok": error.is_none(), "error": error, "steps": total, "shots": shots,
        "seconds": (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0,
    });
    state.emit("playtest", json!({ "phase": "done", "result": res }));
    Ok(res)
}

#[cfg(test)]
mod t {
    use super::*;

    #[test]
    fn names_are_file_safe() {
        assert_eq!(
            clean_name(" Level 1 / win ").as_deref(),
            Some("Level 1  win")
        );
        assert_eq!(clean_name("../.."), None);
        assert_eq!(clean_name("   "), None);
    }
}
