//! Tests tab: lists a project's GUT test files and runs one file at a time in the shadow
//! project (never in the repo). Full suites belong in CI.

use std::path::Path;
use std::process::Stdio;
use std::time::Instant;

use serde_json::{json, Value};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::Command;

use crate::export::{godot_bin, repo_status, shadow_dir, strip_ansi, sync_shadow};
use crate::state::Shared;

fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<_> = rd.flatten().collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let p = e.path();
        let name = e.file_name().to_string_lossy().to_string();
        if p.is_dir() {
            if !name.starts_with('.') {
                walk(&p, root, out);
            }
        } else if name.starts_with("test_") && name.ends_with(".gd") {
            if let Ok(rel) = p.strip_prefix(root) {
                out.push(format!("res://{}", rel.to_string_lossy()));
            }
        }
    }
}

/// Which runner a project uses: GUT, or a project's own `tests/run_tests.gd` runner.
pub fn runner(repo: &Path) -> Option<&'static str> {
    if repo.join("addons/gut/gut_cmdln.gd").is_file() {
        Some("gut")
    } else if repo.join("tests/run_tests.gd").is_file() {
        Some("run_tests")
    } else {
        None
    }
}

/// `{gut, runner, files: [{path, group, name}]}`; `gut` is true when any runner exists.
pub fn list(repo: &Path) -> Value {
    let runner = runner(repo);
    let gut = runner.is_some();
    let mut files = Vec::new();
    walk(&repo.join("tests"), repo, &mut files);
    let files: Vec<Value> = files
        .into_iter()
        .map(|p| {
            let rel = p.trim_start_matches("res://tests/");
            let (group, name) = rel.rsplit_once('/').unwrap_or(("", rel));
            json!({ "path": p, "group": group, "name": name.trim_end_matches(".gd") })
        })
        .collect();
    json!({ "gut": gut, "runner": runner, "files": files })
}

/// GUT summary numbers from its "Totals" block (`Tests 12`, `Passing Tests 12`, ...).
pub fn parse_totals(lines: &[String]) -> Value {
    let mut tests = None;
    let mut passing = None;
    let mut failing = None;
    let mut pending = None;
    let mut asserts = None;
    for l in lines {
        let t = l.trim();
        let num = |prefix: &str| -> Option<u64> {
            let rest = t.strip_prefix(prefix)?;
            rest.split_whitespace().next()?.parse().ok()
        };
        tests = tests.or_else(|| num("Tests"));
        passing = passing.or_else(|| num("Passing Tests"));
        failing = failing.or_else(|| num("Failing Tests"));
        pending = pending.or_else(|| num("Pending"));
        asserts = asserts.or_else(|| num("Asserts"));
        // run_tests.gd: "Tests: 12 passed, 1 failed"
        if let Some(rest) = t.strip_prefix("Tests:") {
            let nums: Vec<u64> = rest
                .split(|c: char| !c.is_ascii_digit())
                .filter_map(|x| x.parse().ok())
                .collect();
            if nums.len() >= 2 {
                passing = Some(nums[0]);
                failing = Some(nums[1]);
                tests = Some(nums[0] + nums[1]);
            }
        }
    }
    json!({ "tests": tests, "passing": passing, "failing": failing, "pending": pending, "asserts": asserts })
}

/// Runs one test file. Waits for any export first (one Godot job at a time).
pub async fn run(state: &Shared, slug: &str, file: &str) -> Result<Value, String> {
    let project = state
        .project(slug)
        .ok_or_else(|| format!("unknown project '{slug}'"))?;
    if !file.starts_with("res://tests/") || !file.ends_with(".gd") || file.contains("..") {
        return Err("file must be a res://tests/…/test_*.gd path".into());
    }
    let Some(kind) = runner(&project.path) else {
        return Err("this project has no test runner (addons/gut or tests/run_tests.gd)".into());
    };
    let _guard = state.play_lock.lock().await;
    let proj = shadow_dir(slug);
    sync_shadow(&project.path, &proj).map_err(|e| format!("shadow project: {e}"))?;
    let mut args = vec![
        "--headless".to_string(),
        "--path".into(),
        proj.to_string_lossy().into(),
        "-s".into(),
    ];
    if kind == "gut" {
        args.extend([
            "res://addons/gut/gut_cmdln.gd".into(),
            "-gconfig=".into(),
            format!("-gtest={file}"),
            "-glog=1".into(),
            "-gexit".into(),
        ]);
    } else {
        // run_tests.gd filters by a substring of the path.
        args.extend([
            "res://tests/run_tests.gd".into(),
            "--".into(),
            file.to_string(),
        ]);
    }
    let bin = godot_bin();
    state.log(
        "test",
        "info",
        Some(slug),
        format!("$ godot {}", args[3..].join(" ")),
    );
    state.emit(
        "test-run",
        json!({ "slug": slug, "file": file, "phase": "running" }),
    );
    let before = repo_status(&project.path);
    let t0 = Instant::now();
    let mut child = Command::new(&bin)
        .args(&args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|e| format!("cannot start Godot ({}): {e}", bin.display()))?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let collected = std::sync::Arc::new(std::sync::Mutex::new(Vec::<String>::new()));
    let pump = |stream: Box<dyn tokio::io::AsyncRead + Unpin + Send>| {
        let collected = collected.clone();
        let st = state.clone();
        let slug = slug.to_string();
        async move {
            let mut lines = BufReader::new(stream).lines();
            while let Ok(Some(line)) = lines.next_line().await {
                let t = strip_ansi(&line).trim_end().to_string();
                if t.is_empty() {
                    continue;
                }
                let lvl = if t.contains("[Failed]")
                    || t.contains("ERROR")
                    || t.starts_with("FAIL")
                    || t.starts_with("LOAD FAIL")
                {
                    "error"
                } else if t.contains("WARNING") || t.contains("[Pending]") {
                    "warn"
                } else {
                    "info"
                };
                st.log("test", lvl, Some(&slug), &t);
                collected.lock().unwrap().push(t);
            }
        }
    };
    let (status, _, _) = tokio::join!(child.wait(), pump(Box::new(out)), pump(Box::new(err)));
    let status = status.map_err(|e| e.to_string())?;
    let secs = (t0.elapsed().as_secs_f64() * 10.0).round() / 10.0;
    if let (Some(b), Some(a)) = (before, repo_status(&project.path)) {
        if a != b {
            state.log(
                "test",
                "warn",
                Some(slug),
                "git status of the game repo changed during the test run",
            );
        }
    }
    let lines = collected.lock().unwrap().clone();
    let totals = parse_totals(&lines);
    let passed = status.success() && totals["failing"].as_u64().unwrap_or(0) == 0;
    let result = json!({
        "slug": slug, "file": file, "passed": passed, "exit_code": status.code(), "seconds": secs,
        "totals": totals, "output": lines,
    });
    state.emit(
        "test-run",
        json!({ "slug": slug, "file": file, "phase": "done", "result": result }),
    );
    Ok(result)
}

#[cfg(test)]
mod t {
    use super::*;

    #[test]
    fn totals_from_gut_output() {
        let lines: Vec<String> = [
            "---- Totals ----",
            "Scripts               1",
            "Tests                12",
            "Passing Tests        11",
            "Failing Tests         1",
            "Asserts              40",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();
        let v = parse_totals(&lines);
        assert_eq!(v["tests"], 12);
        assert_eq!(v["passing"], 11);
        assert_eq!(v["failing"], 1);
        assert_eq!(v["asserts"], 40);
    }

    #[test]
    fn totals_from_run_tests() {
        let v = parse_totals(&[
            "RUN a.gd::test_x".to_string(),
            "Tests: 12 passed, 1 failed".to_string(),
        ]);
        assert_eq!(v["tests"], 13);
        assert_eq!(v["failing"], 1);
    }
}
