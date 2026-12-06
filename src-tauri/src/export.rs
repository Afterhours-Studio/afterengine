//! Shadow-project web export. The game repo is never written: we build a cache folder
//! whose top-level entries are symlinks to the repo, plus our own `export_presets.cfg`
//! and a copied `.godot` import cache, then run the Godot CLI on it.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, Instant, SystemTime};

use serde::Serialize;
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::state::{cache_dir, Shared};

const SKIP: &[&str] = &[".git", ".godot", "export_presets.cfg", ".DS_Store"];

const PRESETS: &str = r#"[preset.0]

name="Web"
platform="Web"
runnable=true
dedicated_server=false
custom_features=""
export_filter="all_resources"
include_filter=""
exclude_filter="tests/*, tools/*, docs/*, level_design/*, native/*, store/*"
export_path=""

[preset.0.options]

custom_template/debug=""
custom_template/release=""
variant/extensions_support=false
variant/thread_support=false
vram_texture_compression/for_desktop=true
vram_texture_compression/for_mobile=false
html/export_icon=true
html/custom_html_shell=""
html/head_include=""
html/canvas_resize_policy=2
html/focus_canvas_on_start=true
html/experimental_virtual_keyboard=false
progressive_web_app/enabled=false
"#;

pub fn shadow_dir(slug: &str) -> PathBuf {
    cache_dir().join(slug).join("proj")
}

pub fn web_dir(slug: &str) -> PathBuf {
    cache_dir().join(slug).join("web")
}

/// `GODOT` env, then the usual install spots (a Finder-launched app has a short PATH).
pub fn godot_bin() -> PathBuf {
    if let Ok(g) = std::env::var("GODOT") {
        if !g.is_empty() {
            return PathBuf::from(g);
        }
    }
    let home = dirs::home_dir().unwrap_or_default();
    #[cfg(windows)]
    for c in [
        home.join("scoop/shims/godot.exe"),
        PathBuf::from(r"C:\Program Files\Godot\godot.exe"),
    ] {
        if c.exists() {
            return c;
        }
    }
    #[cfg(not(windows))]
    for c in [
        home.join(".local/bin/godot"),
        PathBuf::from("/opt/homebrew/bin/godot"),
        PathBuf::from("/usr/local/bin/godot"),
        PathBuf::from("/Applications/Godot.app/Contents/MacOS/Godot"),
    ] {
        if c.exists() {
            return c;
        }
    }
    PathBuf::from("godot")
}

/// Creates or refreshes the shadow project. Returns a short description of what changed.
pub(crate) fn sync_shadow(repo: &Path, proj: &Path) -> std::io::Result<String> {
    std::fs::create_dir_all(proj)?;
    let mut added = 0;
    let mut removed = 0;
    let mut wanted = std::collections::HashSet::new();
    for e in std::fs::read_dir(repo)?.flatten() {
        let name = e.file_name();
        let n = name.to_string_lossy().to_string();
        if SKIP.contains(&n.as_str()) {
            continue;
        }
        wanted.insert(n.clone());
        let dst = proj.join(&name);
        if dst.symlink_metadata().is_err() {
            crate::platform::link(&e.path(), &dst)?;
            added += 1;
        }
    }
    // Drop symlinks whose repo entry is gone (only symlinks; real dirs such as
    // android/ that Godot creates inside the shadow stay).
    for e in std::fs::read_dir(proj)?.flatten() {
        let n = e.file_name().to_string_lossy().to_string();
        if crate::platform::is_link(&e.path()) && !wanted.contains(&n) {
            crate::platform::unlink(&e.path())?;
            removed += 1;
        }
    }
    std::fs::write(proj.join("export_presets.cfg"), PRESETS)?;
    let mut copied = String::new();
    if !proj.join(".godot").exists() && repo.join(".godot").is_dir() {
        crate::platform::copy_dir(&repo.join(".godot"), &proj.join(".godot"))?;
        copied = ", copied .godot".into();
    }
    Ok(format!("shadow synced (+{added} -{removed} links{copied})"))
}

#[derive(Serialize, Clone)]
pub struct PlayResult {
    pub project: String,
    pub url: String,
    /// "full" (html+wasm+pck) or "pack" (pck only)
    pub export: String,
    pub export_seconds: f64,
    pub ready: bool,
    pub ready_seconds: f64,
    pub script_errors: usize,
}

async fn run_godot(state: &Shared, slug: &str, args: &[String]) -> Result<(bool, usize), String> {
    let bin = godot_bin();
    state.log(
        "export",
        "info",
        Some(slug),
        format!("$ {} {}", bin.display(), args.join(" ")),
    );
    let mut child = Command::new(&bin)
        .args(args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("cannot start Godot ({}): {e}", bin.display()))?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let errors = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let pump = |stream: Box<dyn tokio::io::AsyncRead + Unpin + Send>, is_err: bool| {
        let errors = errors.clone();
        let slug = slug.to_string();
        let st = state.clone();
        async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let clean = strip_ansi(&line);
                let t = clean.trim_end();
                // Per-file progress lines drown everything else (thousands per export).
                if t.is_empty() || t.contains("| Storing File:") {
                    continue;
                }
                let lvl = if t.contains("ERROR") {
                    errors.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    "error"
                } else if t.contains("WARNING") || is_err {
                    "warn"
                } else {
                    "info"
                };
                st.log("export", lvl, Some(&slug), t);
            }
        }
    };
    let a = pump(Box::new(out), false);
    let b = pump(Box::new(err), true);
    let (status, _, _) = tokio::join!(child.wait(), a, b);
    let status = status.map_err(|e| e.to_string())?;
    Ok((
        status.success(),
        errors.load(std::sync::atomic::Ordering::SeqCst),
    ))
}

pub(crate) fn strip_ansi(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        if c == '\u{1b}' && it.peek() == Some(&'[') {
            it.next();
            for d in it.by_ref() {
                if d.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// `git status --porcelain` of the repo, to detect writes through the shadow symlinks.
pub(crate) fn repo_status(repo: &Path) -> Option<std::collections::BTreeSet<String>> {
    let out = std::process::Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["status", "--porcelain"])
        .output()
        .ok()?;
    out.status.success().then(|| {
        String::from_utf8_lossy(&out.stdout)
            .lines()
            .map(str::to_string)
            .collect()
    })
}

fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Exports (full the first time, pck-only afterwards) and asks the UI to load the game.
pub async fn play(state: &Shared, slug: &str, force_full: bool) -> Result<PlayResult, String> {
    let project = state
        .project(slug)
        .ok_or_else(|| format!("unknown project '{slug}'"))?;
    let _guard = state.play_lock.lock().await;
    state.set_status("exporting", Some(slug), None, None);
    let proj = shadow_dir(slug);
    let web = web_dir(slug);
    let result = async {
        let msg = sync_shadow(&project.path, &proj).map_err(|e| format!("shadow project: {e}"))?;
        state.log("export", "info", Some(slug), format!("{} → {}", msg, proj.display()));
        std::fs::create_dir_all(&web).map_err(|e| e.to_string())?;
        let full = force_full || !web.join("index.wasm").exists() || !web.join("index.html").exists();
        let target = if full { web.join("index.html") } else { web.join("index.pck") };
        let args: Vec<String> = vec![
            "--headless".into(),
            "--path".into(),
            proj.to_string_lossy().into(),
            if full { "--export-debug" } else { "--export-pack" }.into(),
            "Web".into(),
            target.to_string_lossy().into(),
        ];
        let before = repo_status(&project.path);
        let start_sys = SystemTime::now();
        let t0 = Instant::now();
        let (ok, script_errors) = run_godot(state, slug, &args).await?;
        let secs = t0.elapsed().as_secs_f64();
        if let (Some(b), Some(a)) = (before, repo_status(&project.path)) {
            let changed: Vec<&String> = a.symmetric_difference(&b).collect();
            if !changed.is_empty() {
                state.log(
                    "export",
                    "warn",
                    Some(slug),
                    format!("git status of the game repo changed during export (Godot wrote through the shadow links): {changed:?}"),
                );
            }
        }
        let pck_fresh = modified(&web.join("index.pck")).is_some_and(|m| m >= start_sys - Duration::from_secs(1));
        if !pck_fresh {
            return Err(format!("export failed (exit ok={ok}): index.pck was not written; see Logs"));
        }
        state.log(
            "export",
            "info",
            Some(slug),
            format!("{} export done in {:.1}s ({} error lines, exit ok={})", if full { "full" } else { "pack" }, secs, script_errors, ok),
        );
        Ok::<_, String>((full, secs, script_errors))
    }
    .await;
    let (full, secs, script_errors) = match result {
        Ok(v) => v,
        Err(e) => {
            state.log("export", "error", Some(slug), e.clone());
            state.set_status("error", Some(slug), None, Some(&e));
            return Err(e);
        }
    };

    let url = format!(
        "http://127.0.0.1:{}/game/{}/index.html?t={}",
        state.port,
        slug,
        chrono::Local::now().timestamp_millis()
    );
    let (tx, rx) = tokio::sync::oneshot::channel();
    *state.ready_waiter.lock().unwrap() = Some((slug.to_string(), tx));
    state.set_status("loading", Some(slug), Some(&url), None);
    let t1 = Instant::now();
    let ready = matches!(
        tokio::time::timeout(Duration::from_secs(60), rx).await,
        Ok(Ok(()))
    );
    let ready_secs = t1.elapsed().as_secs_f64();
    if ready {
        let detail = format!(
            "{} export {:.1} s",
            if full { "Full" } else { "Pack" },
            secs
        );
        state.set_status("running", Some(slug), Some(&url), Some(&detail));
    } else {
        state.log(
            "app",
            "warn",
            Some(slug),
            "game did not report ready within 60s",
        );
    }
    Ok(PlayResult {
        project: slug.into(),
        url,
        export: if full { "full" } else { "pack" }.into(),
        export_seconds: (secs * 10.0).round() / 10.0,
        ready,
        ready_seconds: (ready_secs * 10.0).round() / 10.0,
        script_errors,
    })
}
