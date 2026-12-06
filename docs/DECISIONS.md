# Decisions

## 2026-12-06: MVP architecture

**Shell: Tauri v2**. Native WKWebView on macOS, small binary, Rust core.

**Core logic in Rust commands, no Node sidecar.** Everything the app does is spawn processes (Godot,
git), touch files and serve HTTP. Rust (tokio + axum) does all of it in the same process that owns
the window, so there is one thing to build and run, no sidecar packaging, and the HTTP API can talk
to the window directly through Tauri events. The web UI is plain TypeScript + Vite (no framework);
it only renders state and relays messages.

**One local HTTP server on `127.0.0.1:47800`** (override with `AFTERENGINE_PORT`) serves both the
API for scripts and AI agents and the web exports (`/game/<slug>/…`). Safety:
- bound to 127.0.0.1 only;
- requests whose `Host` is not `127.0.0.1:<port>` / `localhost:<port>` are refused (DNS rebinding);
- POST routes need `Content-Type: application/json` and no CORS headers are sent, so a web page in a
  browser cannot drive the API (the JSON content type forces a preflight that fails).

**Play = shadow project + web export** (proven in the CTO spike). Per project:
`~/Library/Caches/afterengine/<slug>/proj` holds a symlink for every top-level entry of the repo
except `.git`, `.godot`, `export_presets.cfg`; a copy of `.godot` (APFS clone, `cp -c`); and our own
`export_presets.cfg` with one single-threaded Web preset. Output goes to `…/<slug>/web`.
First Play runs `--export-debug "Web" index.html` (html + wasm + pck); later Plays only
`--export-pack "Web" index.pck`. "Full rebuild" forces the full export. Symlinks are re-synced on every
Play (new top-level entries are linked, removed ones unlinked).

Known limit: Godot writes through the symlinks if the repo has assets without `.import` files or
scripts without `.uid` files (it creates them next to the source, as the editor would). A repo that
is committed in a consistent state is not touched.

**Inline play = iframe in the right pane** pointing at `http://127.0.0.1:47800/game/<slug>/index.html`.
The server injects `bridge.js` at the top of `<head>` when it serves `index.html` (the export files
on disk are not modified). The bridge:
- forces `preserveDrawingBuffer: true` on the WebGL context so the canvas can be read back any time;
- forwards `console.*`, `error` and `unhandledrejection` to the hub (Logs tab, source `game`);
- reports "ready" when Godot prints its `Godot Engine v…` banner;
- answers `screenshot` (canvas `toDataURL`, exact game pixels), `tap`, `swipe`.

Request path for API actions: HTTP handler → Tauri event `bridge-request {id}` → UI → `postMessage`
into the iframe → bridge answers → UI → command `bridge_response(id)` → the waiting HTTP handler
(oneshot channel, timeout). Same path for the UI's own Screenshot button.

**Input: synthetic touch events.** Godot web reads only `changedTouches[i].{identifier,clientX,clientY}`
in its touch handler, and WebKit on macOS has no `Touch`/`TouchEvent` constructors, so the bridge
dispatches a plain `Event("touchstart"|"touchmove"|"touchend")` carrying those fields on the canvas.
Godot's default `emulate_mouse_from_touch` turns them into mouse events too, so this works for games
that read touch or mouse. `mode: "mouse"` sends `mousedown` / `pointermove` / `mouseup` instead.
Coordinates are game-canvas pixels, the same space as the screenshot PNG.

The **Touch** checkbox reloads the game with `?touch=1`; the bridge then defines `window.ontouchstart`
so `DisplayServer.is_touchscreen_available()` returns true (games that switch to touch
input). Off by default: the mouse in the desktop webview is then real mouse input.

**Screenshots** go to `~/Library/Application Support/afterengine/screenshots/<slug>/<slug>-<time>.png`.
The workspace root choice is saved in `~/Library/Application Support/afterengine/config.json`.

**Godot binary**: `GODOT` env, then `~/.local/bin/godot`, Homebrew, `/Applications/Godot.app` (a
Finder-launched app does not get the shell PATH).

**Out of scope for the MVP** (stub tabs, done in 0.2.0 since): Play-test scripts, Build (APK/AAB),
Tests. Full test suites and Android exports are not the hub's job.

## 2026-12-06: Native macOS look

The first web-dashboard look was dropped for a native one. Rules:
- **Window**: `titleBarStyle: Overlay`, hidden title, traffic lights at (18, 20) over the sidebar;
  `transparent` + `windowEffects: sidebar` (needs `macOSPrivateApi` / the `macos-private-api` feature);
  the sidebar is transparent so the NSVisualEffectView shows through, the rest paints opaque.
- **Look**: system font at macOS sizes (13 px body, 11 px secondary), system colours per
  `prefers-color-scheme` with `-apple-system-control-accent` for the accent, 0.5 px separators, no
  shadows/gradients/cards except where AppKit draws them (segmented thumb, push buttons, sheet).
  Line icons are hand-drawn SVG in the SF Symbols style (`src/icons.ts`); SF Symbols themselves
  cannot be used in a web view.
- **Layout**: the window never scrolls; each pane fills its space and only inner lists scroll.
- **Native pieces**: the menu bar and all context menus are real NSMenus through Tauri's menu API;
  the folder chooser is NSOpenPanel through `tauri-plugin-dialog`.
- **Checking both appearances**: `POST /appearance {mode: light|dark|system}` calls
  `WebviewWindow::set_theme`, so light and dark can be screenshotted without touching the system
  setting.
- **Window screenshots**: `CGWindowListCreateImage` on our own window (no Screen Recording permission
  needed for one's own windows; the API is marked obsolete since macOS 15 but still returns images on
  this Mac). If it ever returns nothing, we fall back to a WebKit snapshot with an opaque sidebar
  (vibrancy and traffic lights are then missing from the image).
- **Status filter**: All / Prototype / Production / Released, default All. Every project starts as
  Prototype; "None" hides a project (a template, say) from every filter but All. Changes from the right-click menu are saved under `statuses` in
  `~/Library/Application Support/afterengine/config.json`.

## 2026-12-06: Same origin for the game, cheats, pop-ups

**Game and UI share one origin.** WebKit throttles `requestAnimationFrame` in a cross-origin iframe:
the game measured 19–28 fps (p50 frame 40 ms) when the UI came from `tauri://` and the game from
`http://127.0.0.1:47800`, and 56–58 fps (p50 17 ms) same-origin. Dev: Vite proxies `/game`,
`/bridge.js`, `/icon`, `/shots` to the app server. Release: the window is created in code and loads
`http://127.0.0.1:47800/`, where axum serves the bundled UI from Tauri's asset resolver; the
capability's `remote.urls` lets that origin use IPC. The release web template gained only ~1 fps, so
Play keeps the debug template (readable script errors, and debug builds are what start the cheat
bridge). Remaining hitches measured with `POST /perf` are the game's own frames (level loads).

**No `preserveDrawingBuffer`.** It costs a copy every frame. The bridge wraps `requestAnimationFrame`
and reads the canvas right after Godot's frame instead (`?pdb=1` turns the old way back on).

**Cheats come from the game, not from Afterengine.** The tab is drawn from `data/cheats.csv` +
`ui.csv` (English) read from the repo, so a game only needs its rows in the CSV. Commands go to the
game's hub bridge as JSON strings over `postMessage`; the game posts its state
(status line, level, in a level or not, switches) back whenever it changes. `POST /cheat` uses
`window.afterengine.cheat()` through the bridge script and returns the state after it. Rows with
`style=danger` ask before running. The CSV columns differ between games, so rows are read by header:
some games use `arg` (a value or a `data/config.csv` key such as `cheat_gold`) and `scope` (`run` =
inside a level), some have no section/value; without a `style` column `reset_save`, `debug_off`
and `empty_*` count as destructive. A game without `cheats.csv` shows "This game has no cheats.csv
yet"; no state message 5 s after the game starts means the build lacks the bridge.

**Pop-up buttons are native menus placed by us.** A `<select>` in WKWebView opens an NSPopUpButton
menu centred on the current item, so it covers the button. All pop-ups now build a Tauri `Menu` and
open it at the button's bottom-left (the sidebar footer's menu opens above the button, its height
estimated from the item count).

**Settings is a centred window-style panel** with panes (General, Play, Local API, Storage) instead
of a top-anchored sheet; changes apply at once, Done closes. Appearance is saved in config.json and
applied at launch.

**Version 0.2.0 is not tagged yet**: tag it once the UI review is done.

## 2026-12-06: Workflow tabs, open source

**Play-tests are recordings, not code.** The bridge records trusted pointer/touch events on the
canvas as `tap` / `swipe` steps in game-canvas pixels (the replay's coordinate space), with `wait`
steps for the gaps; screenshots and cheats are added by hand. Files are JSON in the app's data folder
(not in the game repo). Replay runs in Rust so the HTTP API can run the same files.

**Tests run one file in the shadow project**, behind the same lock as exports (one Godot job at a
time). GUT gets `-gconfig=` so the project's `.gutconfig.json` does not pull in every test dir;
`tests/run_tests.gd` runners get the file path as their filter. Full suites are
CI's job.

**Build tab is read-only.** Signing data never leaves `export_presets.cfg`: only name, platform,
export path, version name/code and package id are read.

**Render scale.** `?scale=1` pins `devicePixelRatio` to 1 before Godot starts, so the canvas has a
quarter of the pixels on Retina. Measured on a puzzle game's home screen it changed nothing (60 fps
both); the hitches seen earlier are CPU time inside the game frame (WebAssembly), which neither the
app nor the render scale can remove. For those scenes the planned answer is a native run (Godot's own
window next to the hub) in 0.3.

**Public repository.** MIT. CI on every push and PR (macOS runner): version consistency, typecheck +
UI build, rustfmt, clippy `-D warnings`, unit tests, debug app bundle as an artifact. Releases come
only from `vX.Y.Z` tags; the tag must match the three version fields and have a CHANGELOG section,
and assets are named `Afterengine-vX.Y.Z-macos-<arch>.<ext>`. Builds are not signed or notarised yet
(no Apple Developer ID in CI); the README says how to open them. No fixed personal paths in code: the
first-run folder is `AFTERENGINE_ROOT` or `~/Projects`. The IPC capability allows
`http://127.0.0.1:*` so a second instance on another `AFTERENGINE_PORT` works.

**Release IPC needs an app manifest.** The release window's origin (`http://127.0.0.1:<port>`) is a
remote URL to Tauri, and remote origins may not call the app's own commands by default ("Command
app_info not allowed by ACL"; debug builds load the bundled UI and never hit this). `build.rs` lists
every command in `AppManifest`, which generates `allow-<command>` permissions, and the capability
grants them. A new command must be added to `build.rs`, `generate_handler!` and the capability.

**macOS and Windows, one codebase.** The core is Rust and the UI web, so nothing ties it to macOS
except the window chrome. macOS keeps the native look (vibrancy, traffic lights, hidden title bar);
Windows gets the system title bar and an opaque sidebar (`body.no-mac`), Explorer and Ctrl shortcuts
(menu accelerators are written for macOS and translated). Platform differences in Rust live in
`platform.rs`. Windows symlinks need Developer Mode, so the shadow project falls back to junctions
(folders) and hard links or copies (files). The Windows code is compile-checked on the Mac
(`cargo clippy --target x86_64-pc-windows-msvc`) and built by CI; it has not been run on a Windows
machine yet.

**Public screenshots use sample projects.** README images are taken with `AFTERENGINE_ROOT` pointing
at a folder of sample projects (made-up names, a mock build log and play-tests), never at the
studio's real projects folder. The game pane shows only a splash screen, no gameplay.


**In-app updates through the Tauri updater.** The app reads `latest.json` from the newest
*published* GitHub release (`releases/latest/download/latest.json`; drafts and pre-releases are not
offered), so publishing the draft is what ships an update. Update files are signed with an updater
key (minisign, no password): the public key is in `tauri.conf.json`, the private key is the
`TAURI_SIGNING_PRIVATE_KEY` repository secret, with the owner's copy in the studio's keystore folder
(outside git). Losing it means users must install the next version by hand. Updater files are made
only by the Release workflow (`--config src-tauri/tauri.release.conf.json`), so CI and local builds
need no key. Check and install run in Rust (`update_check`, `update_install`), not the plugin's JS API.
On Windows the installer runs in passive mode.
