# Plan

Afterengine: Godot Hub for macOS and Windows. Phases in order; each ends with a clean build, a
commit and a CHANGELOG entry.

## Phase 1: Foundation (0.1.0, done)
- [x] Tauri v2 shell, Rust core, local HTTP API on 127.0.0.1
- [x] Project scan, Overview, Logs, Screenshots
- [x] Play: shadow project + web export, inline game pane, bridge (logs, screenshot, tap, swipe)

## Phase 2: Native macOS UI and cheats (0.2.0, in review)
- [x] Native look: vibrancy sidebar, toolbar, system colours light/dark, menu bar, context menus
- [x] Window never scrolls; inner lists scroll
- [x] Categories, search, game icons, footer menu, sidebar strip (hide sidebar, back, forward)
- [x] Same-origin game for full frame rate; `POST /perf`
- [x] Cheats tab from `data/cheats.csv` through the game's hub bridge; `GET /cheats`, `POST /cheat`
- [x] Settings window (General, Play, Local API, Storage)
- [x] Play-test (record/replay), Tests (one file), Build (read-only) tabs
- [x] Open-source setup: MIT, CI, release workflow and asset naming
- [x] In-app updates (Tauri updater, signed files from the Release workflow)
- [ ] UI review done, then tag `v0.2.0`
- [x] Public GitHub repository
- [x] Release build check: UI from the local server, IPC, cheats, tests, build tabs (fps not measured: screen was locked)

## Phase 3: Performance and polish (0.3.0)
- [ ] Native run: launch the game in Godot's own window (Metal) for CPU-heavy scenes, logs captured
- [ ] Play-test assertions (compare a screenshot region, wait for a log line)
- [ ] Signed and notarised releases once a Developer ID is available
