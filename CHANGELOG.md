# Changelog

All notable changes to this project are documented here. Format: [Keep a Changelog](https://keepachangelog.com/).

## [0.2.0] - 2026-12-06

### Changed
- Named "Afterengine: Godot Hub" (window title, About, package descriptions).
- Every project starts as Prototype; statuses come only from your own choices (no built-in list).
- The toolbar subtitle no longer shows the export time (it is in Logs), so it stops truncating.
- UI redone as a native-looking macOS app: hidden title bar with traffic lights over a full-height
  sidebar on window vibrancy, unified 52 pt toolbar (Run/Stop like Xcode, centred segmented control for
  the tabs), system font sizes, system colours for light and dark (accent follows the user's accent
  colour), hairline separators, SF Symbols-style line icons, no emoji.
- Overview is a two-column grouped form that fills the window; only the long lists (uncommitted
  changes, last 60 commits) scroll inside their own box. The whole window never scrolls.
- Logs is a table (SF Mono) with a bottom filter bar (search, source, errors only, clear); repeated
  lines collapse into one row with a count.
- Screenshots is a Finder-style icon view split into Game and Window shots; double-click opens,
  right-click for Open / Show in Finder / Copy Path.

### Added
- In-app updates: Check for Updates… (app menu, footer menu, Settings > General), an optional check
  at launch, then download, install and restart in place. Releases carry signed update files and a
  `latest.json`.
- Windows support (10/11, x64): system title bar, opaque sidebar, Explorer, Ctrl shortcuts; the
  shadow project falls back to junctions and hard links without symlink rights. CI builds macOS and
  Windows; releases add `Afterengine-vX.Y.Z-windows-x64-setup.exe`.
- A play-test started over the HTTP API opens in the Play-test tab and shows its progress.
- Menu bar: About, Settings (⌘,), Rescan (⇧⌘R), tabs (⌘1–⌘6), Touch input (⌘T), Run (⌘R), Clean Build
  and Run (⌥⇧⌘R), Stop (⌘.), game screenshot (⇧⌘S), window screenshot (⌥⇧⌘S), Clear Logs (⌘K).
- Sidebar: per-game icons, search field under "Projects", status filter (All, Prototype, Production,
  Released; remembers the last choice) with per-project Status from the right-click menu, keyboard
  navigation. The projects folder moved to Settings.
- Settings sheet: projects folder (with a folder chooser) and editable frame ratios (default
  9:20, 9:18, 9:16).
- Window screenshots capture the real window (traffic lights, vibrancy) through CoreGraphics; falls
  back to a WebKit snapshot.
- API: `POST /appearance {mode}`, `POST /tab {tab}`, `POST /menu {id}`, `POST /perf {seconds}`,
  `GET /api` (route list).
- Cheats tab: the running game's `data/cheats.csv` (labels from `ui.csv`) as native buttons, switches
  and number fields, live state from the game's hub bridge; `GET /cheats/{slug}`, `POST /cheat`.
- Sidebar title strip with Hide Sidebar (⌃⌘S), Back (⌘[) and Forward (⌘]).
- Settings window, centred, with General / Play / Local API / Storage panes: appearance (saved),
  open last project at launch, touch input by default, Godot version, API status and endpoints,
  export cache size and Clear Cache.
- Sidebar footer: app icon, name and version; its menu opens above it (Settings, Rescan, Show
  Workspace, Copy API Address, About).

- Play-test tab: record taps and swipes on the running game, add waits, screenshots and cheats,
  save per project and replay; `GET /playtests/{slug}`, `POST /playtest`.
- Tests tab: lists `tests/**/test_*.gd` and runs one file headless in the shadow project (GUT or a
  `tests/run_tests.gd` runner) with live output and totals; `GET /tests/{slug}`, `POST /test`.
- Build tab: export presets (no signing fields), APK/AAB files of the shared builds folder, build log
  rows; `GET /builds/{slug}`.
- Render scale (Retina or 1x) in the frame ratio menu; `POST /menu {id: "scale-1"|"scale-2"}`.
- Open-source setup: MIT license, CI (typecheck, UI build, rustfmt, clippy, unit tests, app bundle),
  release workflow on `vX.Y.Z` tags producing `Afterengine-vX.Y.Z-macos-universal.dmg`, version
  consistency check, release notes from this changelog.

### Fixed
- Build log rows naming the game by its display name ("Orbit Blocks") were not shown.
- Game ran at ~25 fps: WebKit throttles `requestAnimationFrame` in cross-origin iframes. The UI and the
  game now share one origin (Vite proxies `/game` in dev; release loads the UI from the app's own
  server), ~57–58 fps.
- Pop-up buttons (frame ratio, log source, category, footer) are native menus that open under the
  button (the footer's above it) instead of `<select>` menus drawn over the button.
- Font sizes raised one step; the segmented control separators are visible again.
- Run dims and Stop lights up while the selected game runs.
- Layout broke when the sidebar was hidden; traffic lights now sit on the toolbar's centre line.
- Play pane has the same 14 pt margin on every side (the caption under the game moved to the
  toolbar subtitle, with the version).
- Inline separators are thin vertical rules.
- Release builds could not call the app's commands (empty project list); commands are now
  granted to the local-server origin.
- First-run projects folder comes from `AFTERENGINE_ROOT` or `~/Projects`, not a fixed path.

## [0.1.0] - 2026-12-06

### Added
- Tauri v2 desktop app: project sidebar (scan a folder for `project.godot`, name, version, icon),
  tool tabs (Overview, Logs, Screenshots; Play-test, Build, Tests as placeholders), inline play pane.
- Play through a shadow project in `~/Library/Caches/afterengine/<slug>/`: full web export the first
  time, `.pck` only afterwards; the game repo is never edited. Warns in Logs if `git status` of the
  repo changes during an export.
- Bridge script injected into the served game page: game console to Logs, ready signal, canvas
  screenshots, synthetic touch/mouse tap and swipe, optional touchscreen mode.
- Local HTTP API on `127.0.0.1:47800`: `/projects`, `/status`, `/play`, `/stop`, `/screenshot`
  (game or whole app window), `/tap`, `/swipe`, `/logs`, `/shots`. Host and content-type checks.
- WKWebView keeps rendering when the window is covered by other windows.
