// The release window loads the UI from the local server (a remote origin for Tauri), so the app's
// own commands need generated `allow-*` permissions, granted in capabilities/default.json.
const COMMANDS: &[&str] = &[
    "app_info",
    "list_projects",
    "rescan",
    "project_info",
    "play",
    "stop",
    "screenshot",
    "list_shots",
    "get_logs",
    "bridge_response",
    "bridge_ready",
    "game_log",
    "game_logs",
    "reveal",
    "cheats",
    "tests_list",
    "run_test",
    "build_info",
    "playtests",
    "playtest_save",
    "playtest_delete",
    "playtest_run",
    "playtest_cancel",
    "settings_info",
    "clear_cache",
    "open_path",
    "set_category",
    "appearance",
    "update_check",
    "update_install",
];

fn main() {
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("failed to run tauri-build");
}
