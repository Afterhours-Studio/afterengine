# Afterengine: Godot Hub

[![CI](https://github.com/Afterhours-Studio/afterengine/actions/workflows/ci.yml/badge.svg)](https://github.com/Afterhours-Studio/afterengine/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)
![macOS 13+ | Windows 10+](https://img.shields.io/badge/platform-macOS%2013%2B%20%7C%20Windows%2010%2B-lightgrey)

A desktop hub for Godot projects, for macOS and Windows (Rust + Tauri). Keep it open all day instead of the editor: pick a project,
play its web build **inside the window**, flip cheats with real switches, record and replay
play-tests, run one test file, read logs and take screenshots. Everything is also scriptable through a
local HTTP API, so tools and AI agents can play and check your game too.

Afterengine never writes into your project. Each game is exported from a *shadow project* in
the app's cache folder (links to the repo plus its own export preset).

![Play-test tab: a recorded play-test replaying into the running game](docs/img/playtest.png)

| Cheats | Tests | Build |
|---|---|---|
| ![Cheats](docs/img/cheats.png) | ![Tests](docs/img/tests.png) | ![Build](docs/img/build.png) |

*Screenshots use sample projects.*

## Features

- **Projects**: every folder holding a `project.godot` in your projects folder, with its icon,
  version, a status filter (All, Prototype, Production, Released) and search.
- **Play inline**: ▶ exports a debug web build (full the first time, `.pck` only afterwards, a few
  seconds) and runs it in the right pane at a phone aspect ratio. Mouse or touch input, Retina or 1x
  rendering, screenshots of exact game pixels.
- **Cheats**: drawn from the game's own `data/cheats.csv`, sent to the running game over
  `postMessage` (see [Cheats protocol](#cheats-protocol)).
- **Play-tests**: record your taps and swipes on the game, add waits, screenshots and cheats, save and
  replay them.
- **Tests**: list `tests/**/test_*.gd` and run one file headless (GUT, or a `tests/run_tests.gd`
  runner), with the output streamed in.
- **Build**: export presets (version, code, package; never signing fields), the APK/AAB files in a
  shared builds folder and the matching rows of a build log.
- **Logs**: export output, game console, tests and app events in one filterable table.
- **Feels at home**: on macOS a vibrancy sidebar, unified toolbar and traffic lights; on Windows the
  system title bar and Explorer. Light and dark, real menus and keyboard shortcuts on both.

## Install

From [Releases](https://github.com/Afterhours-Studio/afterengine/releases):

| Platform | File | Notes |
|---|---|---|
| macOS 13+ (Apple silicon and Intel) | `Afterengine-vX.Y.Z-macos-universal.dmg` | Not notarised yet: the first time, right-click the app and choose **Open** |
| Windows 10/11 (x64) | `Afterengine-vX.Y.Z-windows-x64-setup.exe` | Not signed yet: SmartScreen asks once (**More info**, **Run anyway**) |

You also need **Godot 4.x with the Web export templates**. Afterengine uses the `GODOT` environment
variable if set; otherwise `godot` on the `PATH` and the usual install spots (macOS:
`~/.local/bin/godot`, Homebrew, `/Applications/Godot.app`; Windows: Scoop, `C:\Program Files\Godot`).

On Windows the shadow project uses symbolic links when Developer Mode is on, otherwise junctions for
folders and hard links for files (copies when the project is on another drive).

Once installed, Afterengine updates itself: it checks at launch (Settings > General can turn
that off) and from **Check for Updates…** in the app menu, then downloads, installs and restarts.

## Build from source

Needs Node 22+ and Rust (stable), plus the Xcode command line tools on macOS or the
[Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) on Windows (MSVC build tools, WebView2).

```bash
npm ci
```

```bash
npm run app
```

`npm run tauri build` makes the app for the current platform (macOS: `.app` and DMG; Windows: the
setup `.exe`) under `src-tauri/target/release/bundle/`.
Checks that CI runs:

```bash
npm run lint && npm test && npm run build
```

## Use

Shortcuts below are macOS; on Windows ⌘ is Ctrl and ⌃⌘ is Ctrl+Alt.

| Area | What it does |
|---|---|
| Sidebar | Hide (⌃⌘S), Back (⌘[) and Forward (⌘]) at the top of the sidebar; status filter; search; right-click a project for Run, Clean Build and Run, Status, Show in Finder/Explorer |
| Toolbar | Run (⌘R), Stop (⌘.), tabs (⌘1 to ⌘7), Touch input (⌘T), game screenshot (⇧⌘S), frame ratio and render scale |
| Settings (⌘,) | Appearance, projects folder, frame ratios, touch by default, Godot version, local API, cache size and Clear Cache |

Screenshots are saved to `<data>/afterengine/screenshots/<project>/` and play-tests to
`<data>/afterengine/playtests/<project>/*.json`, where `<data>` is `~/Library/Application Support`
on macOS and `%APPDATA%` on Windows.

### Cheats protocol

The Cheats tab reads `data/cheats.csv` (columns by header: `id, kind, section, label_key, value,
where, style, closes`; `kind` is `button`, `toggle` or `field`) and English labels from
`data/localization/ui.csv` (`keys,en`; section titles are `ui.debug.sec_<section>`, `{n}` is the row's
value). The game answers JSON strings over `window.postMessage`:

- app → game: `{"afterengine":"cheat","id":"coins_small","value":1000}`, `{"afterengine":"get_state"}`
- game → app: `{"afterengine":"state","in_game":true,"status":"Level 3 | 1500 Coins","level":3,"flags":{"show_fps":false}}`
  whenever it changes, and `{"afterengine":"result","id":"…","ok":true}` after each cheat.

Rows with `where=game` are enabled only while `in_game`; `style=danger` rows ask first. The game
should only listen in debug web builds (`OS.has_feature("web") and OS.is_debug_build()`).

### Build tab conventions

APK/AAB files are read from `<projects folder>/__shared/<game>/builds/` and log rows from
`<projects folder>/__shared/_builds/LOG.md` (a Markdown table `Date | Game | Commit | What | Result`).
Both are optional.

## HTTP API

`http://127.0.0.1:47800` (set `AFTERENGINE_PORT` to change). It listens on 127.0.0.1 only, refuses
other `Host` headers, and POST bodies must be `application/json` (so web pages cannot call it). The
app must be open. `GET /api` lists the routes.

| Route | Body | Returns |
|---|---|---|
| `GET /projects` | | `{root, projects:[{slug,name,version,path,icon,category}]}` |
| `GET /projects/{slug}` | | project, git and export cache info |
| `GET /status` | | `{phase: idle\|exporting\|loading\|running\|error, project, url, detail}` |
| `POST /play` | `{"project":"my-game","full":false}` | waits for export and game start: `{export, export_seconds, ready, url, script_errors}` |
| `POST /stop` | `{}` | |
| `POST /screenshot` | `{}` or `{"target":"app"}` | `{path, width, height}`: game canvas PNG, or the app window |
| `POST /tap` | `{"x":540,"y":1200,"mode":"touch"}` | tap in game-canvas pixels (`mode`: `touch` or `mouse`) |
| `POST /swipe` | `{"x1":120,"y1":600,"x2":580,"y2":600,"ms":400}` | swipe in game-canvas pixels |
| `GET /cheats/{slug}` | | cheat rows as the tab shows them |
| `POST /cheat` | `{"id":"coins_small"}` or `{"id":"go_level","value":12}` | `{id, state}` after the cheat |
| `GET /playtests/{slug}` | | saved play-tests |
| `POST /playtest` | `{"project":"my-game","name":"Level 1"}` or `{"steps":[…]}` | `{ok, steps, shots, seconds}` |
| `GET /tests/{slug}` | | `{runner, files}` |
| `POST /test` | `{"project":"my-game","file":"res://tests/unit/test_x.gd"}` | `{passed, totals, seconds, output}` |
| `GET /builds/{slug}` | | presets, artifacts, build log rows |
| `POST /perf` | `{"seconds":5}` | fps, frame and work time percentiles, hitches |
| `GET /logs` | `?since=<seq>&limit=500&source=export\|game\|test\|app` | `{last, lines}` |
| `GET /shots/{slug}` | | saved screenshots |
| `POST /appearance` | `{"mode":"dark"}` | `light`, `dark` or `system` |
| `POST /tab` | `{"tab":"cheats"}` | `overview`, `cheats`, `logs`, `shots`, `playtest`, `build`, `tests` |
| `POST /menu` | `{"id":"settings"}` | runs a menu command (`settings`, `run`, `stop`, `shot`, `touch`, `sidebar`, `scale-1`, `scale-2`, `tab:<name>`…) |

`project` accepts the folder name, the name without `godot-`, the display name or the full path.
Coordinates are in the pixel space of the `/screenshot` PNG: screenshot, read positions off the
image, tap.

```bash
curl -s -X POST -H 'Content-Type: application/json' -d '{"project":"my-game"}' http://127.0.0.1:47800/play
```

## Releases

Versions follow [SemVer](https://semver.org/); every release has a section in
[CHANGELOG.md](CHANGELOG.md). Pushing a tag `vX.Y.Z` runs the
[Release workflow](.github/workflows/release.yml), which checks that the tag matches
`package.json`, `tauri.conf.json` and `Cargo.toml`, opens a draft release with the notes from the
changelog, runs the tests on each platform and attaches (plus signed update files and the
`latest.json` the in-app updater reads; publishing the draft is what offers the update):

| Asset | Contents |
|---|---|
| `Afterengine-vX.Y.Z-macos-universal.dmg` | macOS disk image, Apple silicon and Intel in one app |
| `Afterengine-vX.Y.Z-windows-x64-setup.exe` | Windows installer (per-user, installs WebView2 if missing) |

Pre-releases use a SemVer suffix (`v0.3.0-beta.1`) and are marked as such. CI builds every push to
`main` on both platforms; their artifacts are named `Afterengine-<commit>-<macos|windows>-debug`.

## Project layout

```
src/                 web UI (TypeScript, no framework): main.ts, style.css, icons.ts
index.html
src-tauri/src/
  lib.rs             Tauri setup, window, menus, commands for the UI
  server.rs          HTTP API and same-origin hosting of the UI and game exports
  export.rs          shadow project and Godot web export
  bridge.js          runs inside the game page: console, screenshot, input, recorder, cheats
  cheats.rs          cheats.csv + ui.csv reader
  playtest.rs        play-test storage and replay
  tests.rs           test file discovery and single-file runs
  builds.rs          export presets, builds folder, build log
  projects.rs        project scan and git info (read-only)
  actions.rs         screenshot, input, stop (shared by UI and API)
  native.rs          macOS: keep rendering when covered, window capture
  platform.rs        macOS / Windows differences: links, reveal in Finder or Explorer
  state.rs           shared state, logs, config
  updater.rs         in-app updates from GitHub Releases
docs/                DECISIONS.md (why things are the way they are), PLAN.md
```

## License

[MIT](LICENSE) © 2026 Afterhours Studio
