//! Build tab: read-only view of a project's export presets (no signing fields), the APK/AAB
//! files in the studio's shared builds folder and its rows of the shared build log.
//! Afterengine never exports Android builds itself.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde_json::{json, Value};

/// Preset fields that are safe and useful to show (never keystore or password fields).
const SHOWN: &[&str] = &[
    "version/code",
    "version/name",
    "package/unique_name",
    "application/bundle_identifier",
    "application/short_version",
    "application/version",
];

pub fn presets(repo: &Path) -> Vec<Value> {
    let Ok(text) = std::fs::read_to_string(repo.join("export_presets.cfg")) else {
        return vec![];
    };
    let mut out: BTreeMap<String, serde_json::Map<String, Value>> = BTreeMap::new();
    let mut section = String::new();
    for line in text.lines() {
        let l = line.trim();
        if let Some(s) = l.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
            section = s.to_string();
            continue;
        }
        let Some((k, v)) = l.split_once('=') else {
            continue;
        };
        let v = v.trim().trim_matches('"').to_string();
        let Some(rest) = section.strip_prefix("preset.") else {
            continue;
        };
        let (idx, opts) = match rest.split_once('.') {
            Some((i, "options")) => (i.to_string(), true),
            None => (rest.to_string(), false),
            _ => continue,
        };
        let entry = out.entry(idx).or_default();
        if !opts && matches!(k, "name" | "platform" | "export_path" | "runnable") {
            entry.insert(k.to_string(), json!(v));
        } else if opts && SHOWN.contains(&k) {
            entry.insert(k.replace('/', "_"), json!(v));
        }
    }
    out.into_values().map(Value::Object).collect()
}

/// Builds live in `<root>/__shared/<game>/builds/`, where `<game>` is the folder name without
/// `godot-` or the display name in kebab case (the two may differ).
pub fn shared_name(root: &Path, slug: &str, display: &str) -> Option<String> {
    let short = slug.trim_start_matches("godot-").to_string();
    let from_name: String = display
        .split(':')
        .next()
        .unwrap_or("")
        .trim()
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    [short, from_name]
        .into_iter()
        .find(|n| !n.is_empty() && root.join("__shared").join(n).is_dir())
}

fn artifacts(dir: &Path) -> Vec<Value> {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut v: Vec<(std::time::SystemTime, Value)> = rd
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "apk" || x == "aab"))
        .filter_map(|e| {
            let m = e.metadata().ok()?;
            let t = m.modified().ok()?;
            let name = e.file_name().to_string_lossy().to_string();
            let kind = if name.ends_with(".aab") { "AAB" } else if name.contains("release") { "APK release" } else { "APK debug" };
            Some((
                t,
                json!({
                    "file": name, "path": e.path(), "bytes": m.len(), "kind": kind,
                    "modified": chrono::DateTime::<chrono::Local>::from(t).format("%Y-%m-%d %H:%M").to_string(),
                }),
            ))
        })
        .collect();
    v.sort_by_key(|f| std::cmp::Reverse(f.0));
    v.into_iter().map(|(_, x)| x).take(200).collect()
}

/// Rows of `__shared/_builds/LOG.md` whose Game cell names this game, newest first.
fn log_rows(root: &Path, names: &[String]) -> Vec<Value> {
    let Ok(text) = std::fs::read_to_string(root.join("__shared/_builds/LOG.md")) else {
        return vec![];
    };
    let mut rows: Vec<Value> = text
        .lines()
        .filter(|l| l.starts_with('|') && !l.starts_with("|---") && !l.starts_with("| Date"))
        .filter_map(|l| {
            let c: Vec<&str> = l.trim_matches('|').split('|').map(str::trim).collect();
            if c.len() < 5 {
                return None;
            }
            let game = c[1].to_lowercase();
            // "Orbit Blocks" in the cell matches the folder name orbit-blocks too.
            let kebab = game
                .split(|ch: char| !ch.is_ascii_alphanumeric())
                .filter(|w| !w.is_empty())
                .collect::<Vec<_>>()
                .join("-");
            let hit = names.iter().any(|n| {
                kebab == *n
                    || game
                        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-')
                        .any(|w| w == n)
            });
            hit.then(|| {
                json!({ "date": c[0], "game": c[1], "commit": c[2], "what": c[3], "result": c[4..].join(" | ") })
            })
        })
        .collect();
    rows.reverse();
    rows.truncate(60);
    rows
}

pub fn info(root: &Path, repo: &Path, slug: &str, display: &str) -> Value {
    let shared = shared_name(root, slug, display);
    let builds_dir: Option<PathBuf> = shared
        .as_ref()
        .map(|n| root.join("__shared").join(n).join("builds"));
    let mut names = vec![
        slug.to_string(),
        slug.trim_start_matches("godot-").to_string(),
    ];
    if let Some(n) = &shared {
        names.push(n.clone());
    }
    json!({
        "presets": presets(repo),
        "builds_dir": builds_dir,
        "artifacts": builds_dir.as_deref().map(artifacts).unwrap_or_default(),
        "log": log_rows(root, &names),
    })
}

#[cfg(test)]
mod t {
    use super::*;

    #[test]
    fn presets_hide_signing_fields() {
        let dir = std::env::temp_dir().join(format!("ae-presets-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("export_presets.cfg"),
            "[preset.0]\nname=\"Android\"\nplatform=\"Android\"\n[preset.0.options]\nversion/code=4\nkeystore/release_password=\"secret\"\n",
        )
        .unwrap();
        let p = presets(&dir);
        assert_eq!(p[0]["name"], "Android");
        assert_eq!(p[0]["version_code"], "4");
        assert!(!serde_json::to_string(&p).unwrap().contains("secret"));
        std::fs::remove_dir_all(&dir).ok();
    }
}
