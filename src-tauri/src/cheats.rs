//! Reads a game's cheat list (`data/cheats.csv`) and its English labels (`ui.csv`), the same
//! rows the in-game debug popup draws. Read-only.

use std::collections::HashMap;
use std::path::Path;

use serde_json::{json, Value};

/// Minimal CSV: commas, double-quoted fields with `""` escapes, newlines inside quotes.
fn parse_csv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' => quoted = true,
            ',' => row.push(std::mem::take(&mut field)),
            '\r' => {}
            '\n' => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows.retain(|r| !(r.len() == 1 && r[0].trim().is_empty()));
    rows
}

/// Rows as maps keyed by the header line.
fn table(path: &Path) -> Vec<HashMap<String, String>> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return vec![];
    };
    let mut rows = parse_csv(text.trim_start_matches('\u{feff}')).into_iter();
    let Some(head) = rows.next() else {
        return vec![];
    };
    rows.map(|r| {
        head.iter()
            .cloned()
            .zip(r.into_iter().chain(std::iter::repeat(String::new())))
            .collect()
    })
    .collect()
}

fn labels(dir: &Path) -> HashMap<String, String> {
    let file = ["data/localization/ui.csv", "data/ui.csv"]
        .iter()
        .map(|f| dir.join(f))
        .find(|p| p.is_file());
    let Some(file) = file else {
        return HashMap::new();
    };
    table(&file)
        .into_iter()
        .filter_map(|r| {
            Some((
                r.get("keys").or_else(|| r.get("key"))?.clone(),
                r.get("en")?.clone(),
            ))
        })
        .collect()
}

/// `{available, rows: [{id, kind, section, section_label, label, hint, value, where, danger, closes}]}`.
pub fn load(dir: &Path) -> Value {
    let file = dir.join("data/cheats.csv");
    if !file.is_file() {
        return json!({ "available": false, "rows": [] });
    }
    let tr = labels(dir);
    let config: HashMap<String, String> = table(&dir.join("data/config.csv"))
        .into_iter()
        .filter_map(|r| Some((r.get("key")?.clone(), r.get("value")?.clone())))
        .collect();
    let get = |k: &str| tr.get(k).cloned();
    let rows: Vec<Value> = table(&file)
        .into_iter()
        .filter(|r| !r.get("id").is_none_or(|s| s.trim().is_empty()))
        .map(|r| {
            let f = |k: &str| r.get(k).cloned().unwrap_or_default();
            // Column names differ between games: some use `arg` for the amount and `scope` for the place.
            let mut raw_value = if r.contains_key("value") { f("value") } else { f("arg") };
            // `arg` may name a data/config.csv key that holds the amount (cheat_gold → 100000).
            if raw_value.trim().parse::<i64>().is_err() {
                if let Some(v) = config.get(raw_value.trim()) {
                    raw_value = v.clone();
                }
            }
            let value: i64 = raw_value.trim().parse().unwrap_or(0);
            let place = if r.contains_key("where") { f("where") } else { f("scope") };
            let place = match place.trim() {
                "" => "any".to_string(),
                "run" => "game".to_string(),
                p => p.to_string(),
            };
            let id = f("id");
            let danger = if r.contains_key("style") {
                f("style") == "danger"
            } else {
                id == "reset_save" || id == "debug_off" || id.starts_with("empty_")
            };
            let key = f("label_key");
            let label = get(&key).unwrap_or_else(|| f("id")).replace("{n}", &value.to_string());
            let section = f("section");
            json!({
                "id": f("id"),
                "kind": f("kind"),
                "section": section,
                "section_label": if section.is_empty() { String::new() } else { get(&format!("ui.debug.sec_{section}")).unwrap_or_else(|| title_case(&section)) },
                "label": label,
                "hint": get(&format!("{key}_hint")),
                "value": value,
                "where": place,
                "danger": danger,
                "closes": f("closes") == "1",
            })
        })
        .collect();
    json!({ "available": true, "rows": rows })
}

fn title_case(s: &str) -> String {
    s.split(['_', ' '])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}

#[cfg(test)]
mod t {
    use super::*;

    #[test]
    fn csv_quotes_and_commas() {
        let rows = parse_csv("id,notes\na,\"x, \"\"y\"\"\"\nb,plain\n");
        assert_eq!(rows.len(), 3);
        assert_eq!(rows[1][1], "x, \"y\"");
        assert_eq!(rows[2], vec!["b", "plain"]);
    }

    #[test]
    fn titles() {
        assert_eq!(title_case("in_game"), "In Game");
    }
}
