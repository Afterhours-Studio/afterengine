//! Finds Godot projects under the workspace folder and reads their metadata.
//! Read-only: never writes into a game repo.

use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use serde_json::{json, Value};

#[derive(Clone, Serialize)]
pub struct Project {
    /// Folder name, used as the id everywhere (API, cache dir).
    pub slug: String,
    pub name: String,
    pub version: Option<String>,
    pub path: PathBuf,
    /// Absolute path of the icon file, if `config/icon` points to an existing png/svg/jpg.
    pub icon: Option<PathBuf>,
    pub main_scene: Option<String>,
    pub features: Option<String>,
    /// Prototype, Production, Released, or "" for none (sidebar status filter).
    pub category: String,
}

/// Scans `root` and its direct children for folders holding `project.godot`.
pub fn scan(root: &Path) -> Vec<Project> {
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_dir())
        .filter(|p| {
            !p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with('.'))
        })
        .collect();
    dirs.sort();
    if root.join("project.godot").is_file() {
        dirs.insert(0, root.to_path_buf());
    }
    for dir in dirs {
        if let Some(p) = read_project(&dir) {
            out.push(p);
        }
    }
    out.sort_by_key(|p| p.name.to_lowercase());
    out
}

fn read_project(dir: &Path) -> Option<Project> {
    let text = std::fs::read_to_string(dir.join("project.godot")).ok()?;
    let slug = dir.file_name()?.to_string_lossy().to_string();
    let get = |key: &str| -> Option<String> {
        text.lines()
            .find_map(|l| l.strip_prefix(key).and_then(|r| r.strip_prefix('=')))
            .map(|v| v.trim().trim_matches('"').to_string())
    };
    let icon = get("config/icon")
        .and_then(|r| r.strip_prefix("res://").map(|s| dir.join(s)))
        .filter(|p| p.is_file());
    Some(Project {
        name: get("config/name").unwrap_or_else(|| slug.clone()),
        version: get("config/version"),
        main_scene: get("run/main_scene"),
        features: get("config/features"),
        icon,
        path: dir.to_path_buf(),
        category: crate::state::category_for(&slug),
        slug,
    })
}

fn git(dir: &Path, args: &[&str]) -> Option<String> {
    let out = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim_end().to_string())
}

/// Overview data: git branch/status/last commits plus the shadow-export cache state.
pub fn info(p: &Project) -> Value {
    let is_git = p.path.join(".git").exists();
    let (branch, dirty, last, ahead) = if is_git {
        let status = git(&p.path, &["status", "--porcelain"]).unwrap_or_default();
        let dirty: Vec<String> = status.lines().take(500).map(str::to_string).collect();
        let dirty_count = status.lines().count();
        (
            git(&p.path, &["branch", "--show-current"]),
            json!({ "count": dirty_count, "files": dirty }),
            git(
                &p.path,
                &[
                    "log",
                    "-60",
                    "--format=%h %ad %s",
                    "--date=format:%Y-%m-%d %H:%M",
                ],
            )
            .map(|s| s.lines().map(str::to_string).collect::<Vec<_>>())
            .unwrap_or_default(),
            git(&p.path, &["rev-list", "--count", "@{u}..HEAD"]),
        )
    } else {
        (None, json!(null), vec![], None)
    };
    let web = crate::export::web_dir(&p.slug);
    let mtime = |f: &str| {
        std::fs::metadata(web.join(f))
            .and_then(|m| m.modified())
            .ok()
            .map(|t| {
                chrono::DateTime::<chrono::Local>::from(t)
                    .format("%Y-%m-%d %H:%M:%S")
                    .to_string()
            })
    };
    json!({
        "project": p,
        "git": { "repo": is_git, "branch": branch, "dirty": dirty, "log": last, "unpushed": ahead },
        "export": {
            "dir": web,
            "full_export_at": mtime("index.wasm"),
            "pack_export_at": mtime("index.pck"),
        }
    })
}
