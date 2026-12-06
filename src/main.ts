import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Menu } from "@tauri-apps/api/menu";
import { ask, message, open as openDialog } from "@tauri-apps/plugin-dialog";
import { icons } from "./icons";

type Project = { slug: string; name: string; version?: string; path: string; icon?: string; main_scene?: string; features?: string; category: string };
type LogLine = { seq: number; ts: number; source: string; level: string; project?: string; text: string };
type Status = { phase: string; project?: string; url?: string; detail?: string };
type Shot = { file: string; path: string; bytes?: number; taken: string };

const $ = <T extends HTMLElement = HTMLElement>(sel: string) => document.querySelector(sel) as T;
const esc = (s: unknown) => String(s ?? "").replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]!);
const ls = {
  get: (k: string) => { try { return localStorage.getItem(k); } catch { return null; } },
  set: (k: string, v: string) => { try { localStorage.setItem(k, v); } catch { /* ignore */ } },
};

let port = 47800;
let rootPath = "";
let godotPath = "";
let appVersion = "";
let projects: Project[] = [];
let selected: string | null = ls.get("ae.selected");
let status: Status = { phase: "idle" };
let logs: LogLine[] = [];
let logFloor = 0;
let activeTab = "overview";
let shots: Shot[] = [];
let selectedShot: string | null = null;
// Project status filter (stored per project in config.json, defaults from the workspace README).
const CATEGORIES = ["Prototype", "Production", "Released"];
let category = ls.get("ae.status") ?? "All";
if (category !== "All" && !CATEGORIES.includes(category)) category = "All";

let logSource = "";
// 1 = render the game at 1x on Retina (a quarter of the pixels), 2 = native Retina.
let renderScale = ls.get("ae.scale") === "1" ? 1 : 2;
let aspectValue = "9/20";
// Back/forward through the projects picked in the sidebar.
const navStack: string[] = [];
let navIndex = -1;

// Native menu right under (or above) a control, never over it.
// NSMenu draws its labels about MENU_TEXT_INSET pt in from its left edge (state column + inset);
// pop-ups place the menu so its labels start where the button's label starts, 6 pt under it.
const MENU_TEXT_INSET = 30;
async function popupMenu(el: HTMLElement, items: any[], above = false) {
  const menu = await Menu.new({ items });
  const r = el.getBoundingClientRect();
  const { LogicalPosition } = await import("@tauri-apps/api/dpi");
  const label = el.querySelector<HTMLElement>("span:not(.ic)") ?? el;
  const textLeft = label.getBoundingClientRect().left;
  const x = Math.max(4, Math.min(textLeft - MENU_TEXT_INSET, window.innerWidth - 220));
  if (above) {
    // Height is not known before the menu opens: estimate generously (26 pt rows, 12 pt
    // separators, 12 pt padding) so it never covers the button.
    const h = items.reduce((n, i) => n + (i.item === "Separator" ? 12 : 26), 12);
    await menu.popup(new LogicalPosition(r.left, Math.max(0, r.top - h - 8)));
  } else {
    await menu.popup(new LogicalPosition(x, r.bottom + 6));
  }
}

// Inline separator: a thin vertical rule like the dividers of a segmented control.
// macOS gets the native look (vibrancy, traffic lights); Windows and Linux an opaque sidebar
// under the system title bar, Explorer instead of Finder and Ctrl instead of ⌘ in tooltips.
const IS_MAC = /Mac/.test(navigator.platform);
const FILES = IS_MAC ? "Finder" : "Explorer";
const keys = (s: string) => (IS_MAC ? s : s.replace(/⌃⌘/g, "Ctrl+Alt+").replace(/⇧⌘/g, "Ctrl+Shift+").replace(/⌘/g, "Ctrl+").replace(/⌥/g, "Alt+").replace(/⇧/g, "Shift+"));
function adaptPlatform() {
  if (IS_MAC) return;
  document.body.classList.add("no-mac");
  document.querySelectorAll<HTMLElement>("[title]").forEach((el) => (el.title = keys(el.title.replace("Finder", FILES))));
}

const SEP = "\u0001";
const withSep = (text: string) => text.split(SEP).map((t) => esc(t.trim())).join('<span class="vsep"></span>');

const versionOf = (slug?: string | null) => {
  const v = projects.find((p) => p.slug === slug)?.version;
  return v ? `v${v}` : "";
};
const base = () => `http://127.0.0.1:${port}`;
const iframe = $<HTMLIFrameElement>("#game");
const nameOf = (slug?: string | null) => projects.find((p) => p.slug === slug)?.name ?? slug ?? "";

function emptyState(icon: string, text: string) {
  const fn = (icons as Record<string, (n?: number) => string>)[icon];
  return `<div class="empty">${fn ? fn(32) : ""}<div>${esc(text)}</div></div>`;
}

function hydrateIcons(root: ParentNode = document) {
  root.querySelectorAll<HTMLElement>("[data-icon]").forEach((el) => {
    if (el.classList.contains("empty-tab")) {
      el.innerHTML = emptyState(el.dataset.icon!, el.dataset.text ?? "");
      return;
    }
    const fn = (icons as Record<string, () => string>)[el.dataset.icon!];
    if (fn) el.innerHTML = fn();
  });
}

// ---------------- sidebar ----------------
function visibleProjects() {
  const q = ($("#filter") as HTMLInputElement).value.trim().toLowerCase();
  return projects.filter(
    (p) => (category === "All" || p.category === category) && (!q || p.name.toLowerCase().includes(q) || p.slug.toLowerCase().includes(q)),
  );
}

function setCategory(c: string) {
  category = c;
  ls.set("ae.status", c);
  $("#cat-label").textContent = c;
  $("#cat-btn").classList.toggle("filtered", c !== "All");
  renderProjects();
}

async function categoryMenu() {
  const count = (c: string) => projects.filter((p) => p.category === c).length;
  const items: any[] = [
    { id: "cat:All", text: `All Projects (${projects.length})`, checked: category === "All", action: () => setCategory("All") },
    { item: "Separator" },
    ...CATEGORIES.map((c) => ({ id: `cat:${c}`, text: `${c} (${count(c)})`, checked: category === c, action: () => setCategory(c) })),
  ];
  await popupMenu($("#cat-btn"), items);
}

function renderProjects() {
  const ul = $("#projects");
  const list = visibleProjects();
  if (!list.length) {
    const q = ($("#filter") as HTMLInputElement).value.trim();
    ul.innerHTML = `<li class="sb-empty">${!projects.length ? "No Projects" : q ? "No Results" : `No ${esc(category)} Projects`}</li>`;
    return;
  }
  ul.innerHTML = list
    .map((p) => {
      const live = status.project === p.slug && status.phase !== "idle" && status.phase !== "error";
      return `<li role="option" data-slug="${esc(p.slug)}" class="${p.slug === selected ? "on" : ""} ${live ? "running" : ""}" aria-selected="${p.slug === selected}">
        ${p.icon ? `<img class="appicon" draggable="false" src="${base()}/icon/${encodeURIComponent(p.slug)}" alt="">` : `<span class="ic">${icons.game()}</span>`}<span class="name">${esc(p.name)}</span><span class="run">${icons.play()}</span></li>`;
    })
    .join("");
}

function select(slug: string, focusList = false, fromNav = false) {
  if (!projects.some((p) => p.slug === slug)) return;
  if (!fromNav && navStack[navIndex] !== slug) {
    navStack.splice(navIndex + 1);
    navStack.push(slug);
    navIndex = navStack.length - 1;
  }
  updateNav();
  selected = slug;
  ls.set("ae.selected", slug);
  renderProjects();
  $(`#projects li[data-slug="${CSS.escape(slug)}"]`)?.scrollIntoView({ block: "nearest" });
  if (focusList) $("#projects").focus();
  updateToolbar();
  if (activeTab === "overview") renderOverview();
  if (activeTab === "shots") renderShots();
  if (activeTab === "logs") renderLogs();
  if (activeTab === "cheats") renderCheats();
  if (activeTab === "tests") renderTests();
  if (activeTab === "build") renderBuild();
  if (activeTab === "playtest") { if (ptRecording) setRecording(false); renderPlaytest(); }
}

function updateNav() {
  ($("#btn-back") as HTMLButtonElement).disabled = navIndex <= 0;
  ($("#btn-fwd") as HTMLButtonElement).disabled = navIndex >= navStack.length - 1;
}
function navGo(step: number) {
  const i = navIndex + step;
  if (i < 0 || i >= navStack.length) return;
  navIndex = i;
  select(navStack[i], false, true);
}
function toggleSidebar() {
  const hidden = document.body.classList.toggle("sb-hidden");
  // The nav strip lives in the sidebar; with the sidebar hidden it leads the toolbar.
  const nav = $("#nav");
  if (hidden) $("#toolbar").prepend(nav);
  else $("#sidebar").prepend(nav);
  ls.set("ae.sidebar", hidden ? "0" : "1");
  $("#btn-sidebar").title = keys(hidden ? "Show Sidebar (⌃⌘S)" : "Hide Sidebar (⌃⌘S)");
}

async function rescan(root?: string) {
  try {
    projects = await invoke<Project[]>("rescan", { root: root ?? null });
    if (root) rootPath = root;
  } catch (e) {
    alert(String(e));
  }
  renderProjects();
  if (selected && projects.some((p) => p.slug === selected)) select(selected);
}

async function projectMenu(slug: string) {
  const p = projects.find((x) => x.slug === slug);
  if (!p) return;
  const busy = status.phase === "exporting";
  const menu = await Menu.new({
    items: [
      { id: "run", text: "Run", enabled: !busy, action: () => { select(slug); play(false); } },
      { id: "rebuild", text: "Clean Build and Run", enabled: !busy, action: () => { select(slug); play(true); } },
      { item: "Separator" },
      {
        text: "Status",
        items: [...CATEGORIES, ""].map((c) => ({
          id: `setcat:${c}`,
          text: c || "None (All only)",
          checked: p.category === c,
          action: async () => {
            projects = await invoke<Project[]>("set_category", { slug, category: c });
            renderProjects();
          },
        })),
      },
      { item: "Separator" },
      { id: "reveal", text: `Show in ${FILES}`, action: () => invoke("reveal", { path: p.path }) },
      { id: "copy", text: "Copy Path", action: () => navigator.clipboard.writeText(p.path) },
    ],
  });
  await menu.popup();
}

// ---------------- toolbar ----------------
function updateToolbar() {
  const busy = status.phase === "exporting" || status.phase === "loading";
  const live = status.phase === "running" || status.phase === "loading";
  // Like Xcode: while the selected game runs, Run dims and Stop lights up.
  const runningThis = live && status.project === selected;
  ($("#btn-run") as HTMLButtonElement).disabled = !selected || busy || runningThis;
  ($("#btn-stop") as HTMLButtonElement).disabled = !live && status.phase !== "exporting";
  ($("#btn-shot") as HTMLButtonElement).disabled = !live;
  const runningOther = status.project && status.project !== selected && status.phase !== "idle";
  $("#t-name").textContent = selected ? nameOf(selected) : "Afterengine";
  let text: string;
  const sub = $("#t-sub");
  sub.classList.toggle("error", status.phase === "error" && status.project === selected);
  if (!selected) text = "No project selected";
  else if (runningOther) text = `${nameOf(status.project)}: ${phaseText()}`;
  else if (status.project === selected) {
    const live = status.phase === "running" || status.phase === "loading";
    const input = $("#btn-touch").classList.contains("on") ? "Touch input" : "Mouse input";
    text = [versionOf(selected), phaseText(), live ? input : "", live && renderScale === 1 ? "1x" : ""].filter(Boolean).join(SEP);
  }
  else text = versionOf(selected) || "Ready";
  $("#t-status").innerHTML = withSep(text);
  $("#spinner").hidden = !busy;
}

function phaseText() {
  switch (status.phase) {
    case "exporting": return "Exporting web build…";
    case "loading": return "Starting…";
    case "running": return "Running"; // export time stays in Logs; the subtitle must not truncate
    case "error": return `Export failed${status.detail ? ": " + status.detail : ""}`;
    default: return "Stopped";
  }
}

async function play(full: boolean) {
  if (!selected || status.phase === "exporting") return;
  try {
    await invoke("play", { slug: selected, full });
  } catch {
    /* status shows the error; details in Logs */
  }
}

async function takeScreenshot(target: "game" | "app") {
  try {
    await invoke("screenshot", { target });
    if (target === "game") showTab("shots");
  } catch (e) {
    alert(String(e));
  }
}

// ---------------- status / game frame ----------------
function applyStatus(s: Status) {
  const prev = status;
  status = s;
  if (s.phase === "loading" && s.url && s.url !== prev.url) loadGame(s.url);
  if (s.phase === "idle" || (s.phase === "error" && !s.url)) {
    iframe.src = "about:blank";
    iframe.classList.remove("live");
    cheatState = null;
  }
  if (activeTab === "cheats" && (s.phase !== prev.phase || s.project !== prev.project)) renderCheats();
  if (s.phase !== prev.phase && ptRecording && s.phase !== "running" && s.phase !== "loading") ptRecording = false;
  if (activeTab === "playtest" && s.phase !== prev.phase) renderSteps();
  renderPlaceholder();
  if (s.phase !== prev.phase && s.phase === "loading" && activeTab === "overview" && s.project === selected) renderOverview();
  updateToolbar();
  renderProjects();
}

function renderPlaceholder() {
  const ph = $("#placeholder");
  const live = iframe.classList.contains("live") && status.phase !== "idle";
  ph.classList.toggle("hidden", live);
  if (!live) {
    const txt = status.phase === "exporting" ? "Exporting web build…" : status.phase === "error" ? "Export failed. See Logs." : "Run a project to play it here.";
    ph.innerHTML = emptyState("game", txt);
  }
  const touch = $("#btn-touch").classList.contains("on");
  $("#stage-caption").innerHTML = live
    ? withSep([nameOf(status.project), versionOf(status.project), touch ? "Touch input" : "Mouse input", renderScale === 1 ? "1x" : ""].filter(Boolean).join(SEP))
    : "";
}

// Same-origin path for the game (the UI origin proxies or serves /game); see vite.config.ts.
function gameSrc(url: string) {
  try {
    const u = new URL(url);
    return location.protocol.startsWith("http") ? u.pathname + u.search : url;
  } catch {
    return url;
  }
}

function loadGame(url: string) {
  cheatState = null;
  gameReadyAt = 0;
  const touch = $("#btn-touch").classList.contains("on");
  iframe.src = gameSrc(url) + (touch ? "&touch=1" : "") + (renderScale === 1 ? "&scale=1" : "");
  iframe.classList.add("live");
  renderPlaceholder();
}

window.addEventListener("message", (ev) => {
  const m = ev.data;
  if (ev.source !== iframe.contentWindow) return;
  if (typeof m === "string") return onCheatMessage(m);
  if (!m || m.__ae !== 1) return;
  const slug = status.project ?? null;
  if (m.type === "log") invoke("game_log", { slug, level: m.level, text: m.text });
  else if (m.type === "logs") invoke("game_logs", { slug, lines: m.lines });
  else if (m.type === "rec" && ptRecording && m.step) addStep(m.step);
  else if (m.type === "ready" && slug) {
    invoke("bridge_ready", { slug });
    gameReadyAt = Date.now();
    askCheatState();
    setTimeout(() => activeTab === "cheats" && renderCheats(), 5500);
  }
  else if (m.type === "resp") invoke("bridge_response", { id: m.id, payload: { result: m.result ?? null, error: m.error ?? null } });
});

// ---------------- cheats (game's data/cheats.csv through its hub bridge) ----------------
type CheatRow = { id: string; kind: string; section: string; section_label: string; label: string; hint?: string; value: number; where: string; danger: boolean; closes: boolean };
type CheatState = { in_game: boolean; status: string; level: number; flags: Record<string, boolean> };
let cheatData: { slug: string; available: boolean; rows: CheatRow[] } | null = null;
let cheatState: CheatState | null = null;
let cheatLast = "";
let gameReadyAt = 0;
let cheatKey = "";

const gameLiveFor = (slug: string | null) =>
  !!slug && status.project === slug && (status.phase === "running" || status.phase === "loading") && iframe.classList.contains("live");

function askCheatState() {
  iframe.contentWindow?.postMessage(JSON.stringify({ afterengine: "get_state" }), "*");
}
function sendCheat(id: string, value: number) {
  iframe.contentWindow?.postMessage(JSON.stringify({ afterengine: "cheat", id, value }), "*");
}
function onCheatMessage(text: string) {
  let m: any;
  try { m = JSON.parse(text); } catch { return; }
  if (!m || typeof m !== "object" || !("afterengine" in m)) return;
  if (m.afterengine === "state") {
    const first = !cheatState;
    cheatState = { in_game: !!m.in_game, status: String(m.status ?? ""), level: +m.level || 0, flags: m.flags ?? {} };
    if (activeTab === "cheats") first ? renderCheats() : updateCheats();
  } else if (m.afterengine === "result") {
    const row = cheatData?.rows.find((r) => r.id === m.id);
    cheatLast = `${row?.label ?? m.id}: ${m.ok ? "done" : "not available here"}`;
    if (activeTab === "cheats") updateCheats();
  }
}

async function renderCheats() {
  const el = $("#tab-cheats");
  if (!selected) {
    el.innerHTML = emptyState("sidebarEmpty", "Select a project in the sidebar.");
    cheatKey = "";
    return;
  }
  if (cheatData?.slug !== selected) {
    const slug = selected;
    const r = await invoke<{ available: boolean; rows: CheatRow[] }>("cheats", { slug }).catch(() => ({ available: false, rows: [] }));
    cheatData = { slug, ...r };
    if (selected !== slug) return;
  }
  const live = gameLiveFor(selected);
  const key = `${selected}|${live}|${!!cheatState}|${cheatState?.in_game}|${cheatData.rows.length}`;
  if (!cheatData.available || !cheatData.rows.length) {
    el.innerHTML = emptyState("wand", "This game has no cheats.csv yet.");
    cheatKey = key;
    return;
  }
  // Keep the DOM (and a half-typed number) while only the state text or switches change.
  if (key === cheatKey && el.querySelector(".cheats")) return updateCheats();
  cheatKey = key;
  const sections: { label: string; rows: CheatRow[] }[] = [];
  for (const r of cheatData.rows) {
    const last = sections[sections.length - 1];
    if (last && last.label === r.section_label) last.rows.push(r);
    else sections.push({ label: r.section_label, rows: [r] });
  }
  // Switches and number fields are form rows; plain actions are a tidy grid of buttons under them.
  const row = (r: CheatRow) => {
    const k = `<span class="k">${esc(r.kind === "field" && r.hint ? r.hint : r.label)}</span>`;
    if (r.kind === "toggle") return `<label class="row" data-row="${esc(r.id)}">${k}<input type="checkbox" class="switch" data-toggle="${esc(r.id)}"></label>`;
    return `<div class="row" data-row="${esc(r.id)}">${k}<div class="combo"><input type="number" class="field num" data-field="${esc(r.id)}" placeholder="${r.value || ""}"><button class="push small" data-apply="${esc(r.id)}">${esc(r.hint ? r.label : "Apply")}</button></div></div>`;
  };
  const button = (r: CheatRow) =>
    `<button class="cbtn${r.danger ? " danger" : ""}" data-row="${esc(r.id)}" data-run="${esc(r.id)}" title="${r.where === "game" ? "Works inside a level" : ""}">${esc(r.label)}${r.danger ? "…" : ""}</button>`;
  el.innerHTML = `<div class="form-page cheats-page">
      <div class="cheat-bar"><span class="dot" id="cheat-dot"></span><div id="cheat-status" class="chips"></div><span class="grow"></span><span class="hint" id="cheat-last"></span></div>
      <div class="cheats">${sections
        .map((sec) => {
          const rows = sec.rows.filter((r) => r.kind === "toggle" || r.kind === "field");
          const btns = sec.rows.filter((r) => r.kind !== "toggle" && r.kind !== "field");
          const gameOnly = btns.some((r) => r.where === "game");
          return `<section class="cheat-sec">
            <div class="sec-head">${sec.label ? `<span class="group-title">${esc(sec.label)}</span>` : ""}${gameOnly ? `<span class="sec-note" data-note>Dimmed actions work inside a level</span>` : ""}</div>
            <div class="group">${rows.map(row).join("")}${btns.length ? `<div class="cbtns">${btns.map(button).join("")}</div>` : ""}</div>
          </section>`;
        })
        .join("")}</div>
    </div>`;
  updateCheats();
}

function updateCheats() {
  const el = $("#tab-cheats");
  if (!cheatData || !el.querySelector(".cheats")) return;
  const live = gameLiveFor(selected);
  const st = cheatState;
  const noBridge = live && !st && gameReadyAt > 0 && Date.now() - gameReadyAt > 5000;
  const ready = live && !!st;
  const text = !live
    ? status.phase === "exporting" && status.project === selected ? "Exporting web build…" : "Run the game to use its cheats."
    : !st
      ? noBridge ? "No answer from the game: it needs the hub bridge (see the Cheats protocol)." : "Waiting for the game…"
      : [st.status, st.level ? `Level ${st.level}` : "", st.in_game ? "In a level" : "Not in a level"].filter(Boolean).join(SEP);
  const chips = ready
    ? [...st!.status.split("|").map((x) => x.trim()).filter(Boolean), st!.in_game ? "In a level" : "Not in a level"]
    : [];
  $("#cheat-status").innerHTML = chips.length ? chips.map((c) => `<span class="chip">${esc(c)}</span>`).join("") : `<span class="plain">${withSep(text)}</span>`;
  el.querySelectorAll<HTMLElement>("[data-note]").forEach((n) => (n.hidden = !ready || st!.in_game));
  $("#cheat-dot").className = `dot ${ready ? "" : noBridge ? "warn" : "off"}`;
  $("#cheat-last").textContent = ready ? cheatLast : "";
  for (const r of cheatData.rows) {
    const off = !ready || (r.where === "game" && !st!.in_game);
    const host = el.querySelector<HTMLElement>(`[data-row="${CSS.escape(r.id)}"]`);
    host?.classList.toggle("disabled", off);
    if (host instanceof HTMLButtonElement) host.disabled = off;
    host?.querySelectorAll<HTMLInputElement | HTMLButtonElement>("input, button").forEach((c) => (c.disabled = off));
    if (r.kind === "toggle") {
      const cb = el.querySelector<HTMLInputElement>(`[data-toggle="${CSS.escape(r.id)}"]`);
      if (cb) cb.checked = !!st?.flags[r.id];
    }
    if (r.id === "go_level" && st?.level) {
      const f = el.querySelector<HTMLInputElement>(`[data-field="go_level"]`);
      if (f && document.activeElement !== f) f.placeholder = String(st.level);
    }
  }
}

async function runCheat(id: string, value?: number) {
  const r = cheatData?.rows.find((x) => x.id === id);
  if (!r) return;
  if (r.danger && !(await ask(`${r.label} in ${nameOf(selected)}?`, { title: r.label, kind: "warning", okLabel: "Run" }))) return;
  sendCheat(id, value ?? r.value);
}

function wireCheats() {
  const el = $("#tab-cheats");
  el.addEventListener("click", (e) => {
    const t = e.target as HTMLElement;
    const run = t.closest<HTMLElement>("[data-run]");
    if (run) return void runCheat(run.dataset.run!);
    const apply = t.closest<HTMLElement>("[data-apply]");
    if (apply) {
      const f = el.querySelector<HTMLInputElement>(`[data-field="${CSS.escape(apply.dataset.apply!)}"]`);
      const text = f ? f.value.trim() || f.placeholder.trim() : "";
      const v = text !== "" ? Math.trunc(+text) : NaN;
      if (Number.isFinite(v)) { runCheat(apply.dataset.apply!, v); f!.value = ""; } else f?.focus();
    }
  });
  el.addEventListener("keydown", (e) => {
    const f = (e.target as HTMLElement).closest<HTMLInputElement>("[data-field]");
    if (f && e.key === "Enter") el.querySelector<HTMLElement>(`[data-apply="${CSS.escape(f.dataset.field!)}"]`)?.click();
  });
  el.addEventListener("change", (e) => {
    const cb = (e.target as HTMLElement).closest<HTMLInputElement>("[data-toggle]");
    if (cb) sendCheat(cb.dataset.toggle!, cb.checked ? 1 : 0);
  });
}

// ---------------- tests (one GUT file at a time, in the shadow project) ----------------
type TestFile = { path: string; group: string; name: string };
type TestResult = { file: string; passed: boolean; exit_code?: number; seconds: number; totals: Record<string, number | null>; output: string[] };
let testFiles: { slug: string; gut: boolean; files: TestFile[] } | null = null;
let testSel: string | null = null;
let testRunning: string | null = null;
const testResults = new Map<string, TestResult>();
const testLive: string[] = [];

async function renderTests() {
  if (!selected) {
    $("#t-list").innerHTML = emptyState("sidebarEmpty", "Select a project.");
    return;
  }
  if (testFiles?.slug !== selected) {
    const slug = selected;
    const r = await invoke<{ gut: boolean; files: TestFile[] }>("tests_list", { slug }).catch(() => ({ gut: false, files: [] }));
    testFiles = { slug, ...r };
    testSel = null;
  }
  const { gut, files } = testFiles;
  const list = $("#t-list");
  if (!gut || !files.length) {
    list.innerHTML = emptyState("flask", gut ? "No test_*.gd files under tests/." : "This project has no test runner (GUT or tests/run_tests.gd).");
  } else {
    let group = "";
    list.innerHTML = files
      .map((f) => {
        const key = `${testFiles!.slug}|${f.path}`;
        const r = testResults.get(key);
        const head = f.group !== group ? `<div class="side-group">${esc(title(f.group || "tests"))}</div>` : "";
        group = f.group;
        const state = testRunning === f.path ? `<span id="spin-${esc(f.name)}" class="mini-spin"></span>` : r ? `<span class="dot ${r.passed ? "" : "bad"}"></span>` : `<span class="dot off"></span>`;
        return `${head}<div class="side-row${testSel === f.path ? " on" : ""}" data-test="${esc(f.path)}">${state}<span class="name">${esc(f.name.replace(/^test_/, ""))}</span>${r ? `<span class="meta">${r.seconds}s</span>` : ""}</div>`;
      })
      .join("");
  }
  $("#t-count").textContent = files.length ? `${files.length} files` : "";
  renderTestDetail();
}
const title = (s: string) => s.replace(/[_-]/g, " ").replace(/\b\w/g, (c) => c.toUpperCase());

function renderTestDetail() {
  const run = $("#t-run") as HTMLButtonElement;
  const out = $("#t-out");
  if (!testSel || !testFiles) {
    $("#t-file").textContent = "No test selected";
    $("#t-summary").textContent = "Pick a test file. Afterengine runs one file at a time; run full suites in CI.";
    run.disabled = true;
    out.innerHTML = emptyState("flask", "Select a test file, then Run Test. Double-click a file runs it.");
    return;
  }
  const f = testFiles.files.find((x) => x.path === testSel);
  $("#t-file").textContent = f ? f.name : testSel;
  run.disabled = !!testRunning;
  run.textContent = testRunning === testSel ? "Running…" : "Run Test";
  const r = testResults.get(`${testFiles.slug}|${testSel}`);
  const lines = testRunning === testSel ? testLive : r?.output ?? [];
  if (r && testRunning !== testSel) {
    const t = r.totals;
    $("#t-summary").innerHTML = withSep(
      [r.passed ? "Passed" : "Failed", t.tests != null ? `${t.passing ?? 0}/${t.tests} tests` : "", t.asserts != null ? `${t.asserts} asserts` : "", `${r.seconds} s`].filter(Boolean).join(SEP),
    );
    $("#t-summary").className = `hint ${r.passed ? "ok" : "bad"}`;
  } else {
    $("#t-summary").textContent = testRunning === testSel ? "Running in the shadow project…" : testSel;
    $("#t-summary").className = "hint";
  }
  out.innerHTML = lines.length
    ? lines.map((l) => `<div class="r ${/\[Failed\]|ERROR|failed/i.test(l) ? "error" : /\[Pending\]|WARNING/.test(l) ? "warn" : ""}"><div class="c-msg">${esc(l)}</div></div>`).join("")
    : emptyState("console", "No output yet.");
  out.scrollTop = out.scrollHeight;
}

async function runSelectedTest() {
  if (!testSel || !testFiles || testRunning) return;
  const slug = testFiles.slug;
  testRunning = testSel;
  testLive.length = 0;
  renderTests();
  try {
    const r = await invoke<TestResult>("run_test", { slug, file: testSel });
    testResults.set(`${slug}|${r.file}`, r);
  } catch (e) {
    testResults.set(`${slug}|${testRunning}`, { file: testRunning!, passed: false, seconds: 0, totals: {}, output: [String(e)] });
  }
  testRunning = null;
  if (activeTab === "tests") renderTests();
}

// ---------------- build (read-only: presets, shared builds folder, QA build log) ----------------
type BuildInfo = {
  presets: Record<string, string>[];
  builds_dir?: string;
  artifacts: { file: string; path: string; bytes: number; kind: string; modified: string }[];
  log: { date: string; commit: string; what: string; result: string }[];
};
async function renderBuild() {
  const el = $("#tab-build");
  if (!selected) {
    el.innerHTML = emptyState("sidebarEmpty", "Select a project in the sidebar.");
    return;
  }
  const slug = selected;
  const b = await invoke<BuildInfo>("build_info", { slug }).catch(() => null);
  if (selected !== slug || activeTab !== "build") return;
  if (!b) {
    el.innerHTML = emptyState("hammer", "Could not read the build info.");
    return;
  }
  const preset = (p: Record<string, string>) => {
    const facts = [p.version_name && `v${p.version_name}`, p.version_code && `code ${p.version_code}`, p.package_unique_name || p.application_bundle_identifier].filter(Boolean).join(SEP);
    return `<div class="row"><span class="k">${esc(p.name ?? "Preset")}<div class="sub">${esc(p.platform ?? "")}</div></span><span class="v">${withSep(facts || "No version set")}</span></div>`;
  };
  const art = (a: BuildInfo["artifacts"][number]) =>
    `<div class="row list" data-path="${esc(a.path)}" title="Double-click to show in ${FILES}"><span class="tag ${a.kind.startsWith("AAB") ? "aab" : a.kind.includes("release") ? "rel" : ""}">${esc(a.kind)}</span><span class="msg mono">${esc(a.file)}</span><span class="date">${esc(fmtBytes(a.bytes))}</span><span class="date">${esc(a.modified)}</span></div>`;
  const logRow = (l: BuildInfo["log"][number]) => {
    const cls = /^(FAIL|ERROR)/i.test(l.result) ? "bad" : /^(PASS|OK)/i.test(l.result) ? "good" : "";
    return `<div class="row list log-row"><span class="date">${esc(l.date)}</span><span class="hash">${esc(l.commit.slice(0, 7))}</span><span class="msg" title="${esc(l.result)}">${esc(l.what)}<div class="sub ${cls}">${esc(l.result)}</div></span></div>`;
  };
  el.innerHTML = `<div class="form-page">
    <div class="cols">
      <div class="col">
        <div class="group-title">Export Presets</div>
        <div class="group">${b.presets.length ? b.presets.map(preset).join("") : `<div class="row"><span class="k">No export_presets.cfg</span></div>`}</div>
        <div class="group-title">Builds <span class="aside">${b.artifacts.length}</span>${b.builds_dir ? `<button class="push small right" id="b-open">Show Folder</button>` : ""}</div>
        <div class="group fill" id="b-arts">${b.artifacts.length ? b.artifacts.map(art).join("") : emptyState("hammer", b.builds_dir ? "No APK or AAB yet." : "No shared builds folder for this game.")}</div>
        <div class="hint pad">Afterengine does not export Android builds; this tab shows the presets, the builds in the shared folder and the build log.</div>
      </div>
      <div class="col">
        <div class="group-title">Build Log <span class="aside">${b.log.length}</span></div>
        <div class="group fill">${b.log.length ? b.log.map(logRow).join("") : emptyState("checklist", "No entries for this game in the build log.")}</div>
      </div>
    </div>
  </div>`;
  $("#b-open")?.addEventListener("click", () => invoke("open_path", { path: b.builds_dir }));
  $("#b-arts").addEventListener("dblclick", (e) => {
    const r = (e.target as HTMLElement).closest<HTMLElement>("[data-path]");
    if (r) invoke("reveal", { path: r.dataset.path });
  });
}

// ---------------- play-test (record, edit, replay input) ----------------
type Step = { kind: string; x?: number; y?: number; x1?: number; y1?: number; x2?: number; y2?: number; ms?: number; id?: string; value?: number };
let ptSaved: { name: string; steps: Step[]; modified: string }[] = [];
let ptName = "";
let ptSteps: Step[] = [];
let ptDirty = false;
let ptRecording = false;
let ptPlaying = -1;
let ptFor: string | null = null;

const stepText = (s: Step) => {
  switch (s.kind) {
    case "tap": return `at ${s.x}, ${s.y}`;
    case "swipe": return `${s.x1}, ${s.y1} → ${s.x2}, ${s.y2} in ${s.ms} ms`;
    case "wait": return `${((s.ms ?? 0) / 1000).toFixed(1)} s`;
    case "shot": return "Game screenshot";
    case "cheat": return `${s.id}${s.value ? ` = ${s.value}` : ""}`;
    default: return JSON.stringify(s);
  }
};
const stepName: Record<string, string> = { tap: "Tap", swipe: "Swipe", wait: "Wait", shot: "Screenshot", cheat: "Cheat" };

async function renderPlaytest() {
  if (!selected) {
    $("#pt-list").innerHTML = emptyState("sidebarEmpty", "Select a project.");
    return;
  }
  if (ptFor !== selected) {
    ptFor = selected;
    ptSaved = await invoke<typeof ptSaved>("playtests", { slug: selected });
    ptName = "";
    ptSteps = [];
    ptDirty = false;
  }
  $("#pt-list").innerHTML = ptSaved.length
    ? ptSaved.map((t) => `<div class="side-row${t.name === ptName ? " on" : ""}" data-pt="${esc(t.name)}"><span class="name">${esc(t.name)}</span><span class="meta">${t.steps.length}</span></div>`).join("")
    : emptyState("checklist", "No play-tests yet. Record one.");
  renderSteps();
}

function renderSteps() {
  ($("#pt-name") as HTMLInputElement).value = ptName;
  const live = gameLiveFor(selected);
  $("#pt-rec").classList.toggle("on", ptRecording);
  ($("#pt-rec") as HTMLButtonElement).disabled = !live || ptPlaying >= 0;
  ($("#pt-play") as HTMLButtonElement).disabled = !live || !ptSteps.length || ptPlaying >= 0 || ptRecording;
  ($("#pt-stop") as HTMLButtonElement).disabled = ptPlaying < 0;
  ($("#pt-save") as HTMLButtonElement).disabled = !ptSteps.length;
  $("#pt-steps").innerHTML = ptSteps.length
    ? ptSteps
        .map((s, i) => `<div class="r step${i === ptPlaying ? " current" : ""}" data-step="${i}"><div class="c-n">${i + 1}</div><div class="c-kind">${esc(stepName[s.kind] ?? s.kind)}</div><div class="c-msg">${esc(stepText(s))}</div><button class="bar-btn del" data-del="${i}" title="Remove"><span class="ic">${icons.minus()}</span></button></div>`)
        .join("")
    : emptyState("checklist", live ? "Press Record, then play the game: taps and swipes are added here." : "Run the game, then record your taps and swipes.");
  if (ptRecording) $("#pt-steps").scrollTop = $("#pt-steps").scrollHeight;
  if (!$("#pt-status").dataset.sticky) $("#pt-status").textContent = ptRecording ? "Recording…" : ptDirty ? "Not saved" : "";
}

function setRecording(on: boolean) {
  ptRecording = on;
  iframe.contentWindow?.postMessage({ __aeRec: on }, "*");
  renderSteps();
}

function addStep(s: Step) {
  ptSteps.push(s);
  ptDirty = true;
  if (activeTab === "playtest") renderSteps();
}

async function playSteps() {
  if (!ptSteps.length || ptPlaying >= 0) return;
  if (ptRecording) setRecording(false);
  ptPlaying = 0;
  delete $("#pt-status").dataset.sticky;
  renderSteps();
  try {
    const r = await invoke<{ ok: boolean; error?: string; shots: string[]; seconds: number }>("playtest_run", { steps: ptSteps });
    $("#pt-status").textContent = r.ok ? `Done in ${r.seconds} s${r.shots.length ? `, ${r.shots.length} screenshots` : ""}` : `Stopped: ${r.error}`;
  } catch (e) {
    $("#pt-status").textContent = String(e);
  }
  $("#pt-status").dataset.sticky = "1";
  ptPlaying = -1;
  renderSteps();
}

async function savePlaytest() {
  if (!selected || !ptSteps.length) return;
  const name = ($("#pt-name") as HTMLInputElement).value.trim() || `Play-test ${ptSaved.length + 1}`;
  try {
    ptName = await invoke<string>("playtest_save", { slug: selected, name, steps: ptSteps });
    ptDirty = false;
    ptSaved = await invoke<typeof ptSaved>("playtests", { slug: selected });
    $("#pt-status").textContent = `Saved “${ptName}”`;
    $("#pt-status").dataset.sticky = "1";
  } catch (e) {
    $("#pt-status").textContent = String(e);
  }
  renderPlaytest();
}

function wirePlaytest() {
  $("#pt-list").addEventListener("mousedown", (e) => {
    const r = (e.target as HTMLElement).closest<HTMLElement>("[data-pt]");
    if (!r) return;
    const t = ptSaved.find((x) => x.name === r.dataset.pt);
    if (!t) return;
    ptName = t.name;
    ptSteps = t.steps.map((x) => ({ ...x }));
    ptDirty = false;
    delete $("#pt-status").dataset.sticky;
    renderPlaytest();
  });
  $("#pt-new").addEventListener("click", () => {
    ptName = "";
    ptSteps = [];
    ptDirty = false;
    delete $("#pt-status").dataset.sticky;
    renderPlaytest();
    ($("#pt-name") as HTMLInputElement).focus();
  });
  $("#pt-del").addEventListener("click", async () => {
    if (!selected || !ptName || !ptSaved.some((t) => t.name === ptName)) return;
    if (!(await ask(`Delete the play-test “${ptName}”?`, { title: "Delete Play-test", kind: "warning", okLabel: "Delete" }))) return;
    await invoke("playtest_delete", { slug: selected, name: ptName });
    ptSaved = await invoke<typeof ptSaved>("playtests", { slug: selected });
    ptName = "";
    ptSteps = [];
    renderPlaytest();
  });
  $("#pt-name").addEventListener("input", () => { ptDirty = true; });
  $("#pt-rec").addEventListener("click", () => setRecording(!ptRecording));
  $("#pt-play").addEventListener("click", playSteps);
  $("#pt-stop").addEventListener("click", () => invoke("playtest_cancel"));
  $("#pt-save").addEventListener("click", savePlaytest);
  $("#pt-add").addEventListener("click", () =>
    popupMenu($("#pt-add"), [
      { id: "add-wait", text: "Wait 1 Second", action: () => addStep({ kind: "wait", ms: 1000 }) },
      { id: "add-wait3", text: "Wait 3 Seconds", action: () => addStep({ kind: "wait", ms: 3000 }) },
      { id: "add-shot", text: "Game Screenshot", action: () => addStep({ kind: "shot" }) },
      { item: "Separator" },
      { text: "Cheat", enabled: !!cheatData?.rows.length && cheatData.slug === selected, items: (cheatData?.slug === selected ? cheatData.rows : []).filter((r) => r.kind === "button").map((r) => ({ id: `add-cheat-${r.id}`, text: r.label, action: () => addStep({ kind: "cheat", id: r.id, value: r.value }) })) },
    ]),
  );
  $("#pt-steps").addEventListener("click", (e) => {
    const d = (e.target as HTMLElement).closest<HTMLElement>("[data-del]");
    if (!d) return;
    ptSteps.splice(+d.dataset.del!, 1);
    ptDirty = true;
    renderSteps();
  });
}

// ---------------- overview ----------------
async function renderOverview() {
  const el = $("#tab-overview");
  if (!selected) {
    el.innerHTML = emptyState("sidebarEmpty", "Select a project in the sidebar.");
    return;
  }
  const slug = selected;
  let info: any;
  try {
    info = await invoke("project_info", { slug });
  } catch (e) {
    el.innerHTML = emptyState("warn", String(e));
    return;
  }
  if (slug !== selected) return;
  const p: Project = info.project;
  const g = info.git;
  const x = info.export;
  const dirty: string[] = g.dirty?.files ?? [];
  const dirtyCount = g.dirty?.count ?? 0;
  const icon = p.icon ? `<img src="${base()}/icon/${encodeURIComponent(p.slug)}" alt="">` : `<div class="noicon">${icons.game()}</div>`;
  const row = (k: string, v: string, extra = "") => `<div class="row"><span class="k">${esc(k)}</span><span class="v ${extra}" title="${esc(v)}">${esc(v)}</span></div>`;
  const features = (p.features ?? "").replace(/^PackedStringArray\(|\)$/g, "").replace(/"/g, "");
  el.innerHTML = `<div class="form-page">
    <div class="head">${icon}<div><h1>${esc(p.name)}</h1><div class="sub">${esc(p.slug)}</div></div></div>

    <div class="cols"><div class="col">
    <div class="group-title">General</div>
    <div class="group">
      ${row("Version", p.version ?? "—")}
      ${row("Main Scene", p.main_scene ?? "—", "mono")}
      ${row("Features", features || "—")}
      <div class="row"><span class="k">Location</span><span class="v" title="${esc(p.path)}">${esc(p.path)}</span><button class="push small" data-reveal="${esc(p.path)}">Show in ${FILES}</button></div>
    </div>

    <div class="group-title">Source Control</div>
    <div class="group">
      ${g.repo ? `${row("Branch", g.branch ?? "Detached HEAD")}
      ${row("Unpushed Commits", g.unpushed ?? "—")}` : row("Repository", "Not a Git repository")}
    </div>

    <div class="group-title">Web Export</div>
    <div class="group">
      ${row("Last Full Export", x.full_export_at ?? "Never")}
      ${row("Last Pack Export", x.pack_export_at ?? "Never")}
      <div class="row"><span class="k">Cache</span><span class="v" title="${esc(x.dir)}">${esc(x.dir)}</span><button class="push small" data-reveal="${esc(x.dir)}">Show in ${FILES}</button></div>
    </div>

    <div class="group-title">Uncommitted Changes <span class="aside">${g.repo ? dirtyCount : ""}</span></div>
    <div class="group fill">${dirty.length ? dirty
      .map((f) => {
        const code = f.slice(0, 2).trim();
        const cls = code.includes("?") || code.includes("A") ? "status-a" : "status-m";
        return `<div class="row list"><span class="hash mono ${cls}">${esc(code)}</span><span class="msg mono" title="${esc(f.slice(3))}">${esc(f.slice(3))}</span></div>`;
      })
      .join("") : emptyState("checklist", g.repo ? "Working tree clean." : "Not a Git repository.")}</div>
    </div>

    <div class="col">
    <div class="group-title">Recent Commits</div>
    <div class="group fill">${g.log?.length ? g.log
      .map((l: string) => {
        const m = l.match(/^(\S+) (\S+ \S+) (.*)$/);
        return m
          ? `<div class="row list"><span class="hash mono">${esc(m[1])}</span><span class="msg" title="${esc(m[3])}">${esc(m[3])}</span><span class="date">${esc(m[2])}</span></div>`
          : `<div class="row list"><span class="msg">${esc(l)}</span></div>`;
      })
      .join("") : emptyState("console", "No commits.")}</div>
    </div></div>
  </div>`;
  el.querySelectorAll<HTMLElement>("[data-reveal]").forEach((b) => b.addEventListener("click", () => invoke("reveal", { path: b.dataset.reveal })));
}

// ---------------- logs ----------------
function logRow(l: LogLine, count = 1) {
  const t = new Date(l.ts).toTimeString().slice(0, 8);
  const src = l.source === "export" ? "Export" : l.source === "game" ? "Game" : "App";
  return `<div class="r ${l.level}"><div class="c-time">${t}</div><div class="c-src">${src}</div><div class="c-msg">${esc(l.text)}<span class="rep">${count > 1 ? ` ×${count}` : ""}</span></div></div>`;
}
function logVisible(l: LogLine) {
  const src = logSource;
  const errOnly = $("#log-errors").classList.contains("on");
  const q = ($("#log-search") as HTMLInputElement).value.trim().toLowerCase();
  return (
    l.seq > logFloor &&
    (!src || l.source === src) &&
    (!errOnly || l.level !== "info") &&
    (!l.project || !selected || l.project === selected) &&
    (!q || l.text.toLowerCase().includes(q))
  );
}
// Consecutive identical lines collapse into one row with a repeat count.
const sameLine = (a?: LogLine, b?: LogLine) => !!a && !!b && a.text === b.text && a.source === b.source && a.level === b.level;
let logShown = 0;
let lastShown: LogLine | undefined;
let lastCount = 0;
function renderLogs() {
  const el = $("#log");
  const rows = logs.filter(logVisible).slice(-5000);
  const groups: { l: LogLine; n: number }[] = [];
  for (const l of rows) {
    const g = groups[groups.length - 1];
    if (g && sameLine(g.l, l)) g.n++;
    else groups.push({ l, n: 1 });
  }
  logShown = rows.length;
  lastShown = groups.length ? groups[groups.length - 1].l : undefined;
  lastCount = groups.length ? groups[groups.length - 1].n : 0;
  el.innerHTML = groups.length ? groups.map((g) => logRow(g.l, g.n)).join("") : emptyState("console", "No log output.");
  $("#log-count").textContent = `${rows.length} ${rows.length === 1 ? "line" : "lines"}`;
  el.scrollTop = el.scrollHeight;
}
function addLog(l: LogLine) {
  logs.push(l);
  if (logs.length > 6000) logs.splice(0, logs.length - 5000);
  if (activeTab !== "logs" || !logVisible(l)) return;
  const el = $("#log");
  const atBottom = el.scrollHeight - el.scrollTop - el.clientHeight < 24;
  if (!logShown) el.innerHTML = "";
  if (sameLine(lastShown, l) && el.lastElementChild) {
    lastCount++;
    const rep = el.lastElementChild.querySelector(".rep");
    if (rep) rep.textContent = ` ×${lastCount}`;
  } else {
    el.insertAdjacentHTML("beforeend", logRow(l));
    lastShown = l;
    lastCount = 1;
  }
  logShown++;
  $("#log-count").textContent = `${logShown} ${logShown === 1 ? "line" : "lines"}`;
  if (atBottom) el.scrollTop = el.scrollHeight;
}
function clearLogs() {
  logFloor = logs.length ? logs[logs.length - 1].seq : 0;
  renderLogs();
}

// ---------------- screenshots ----------------
let shotKind = ls.get("ae.shotKind") === "app" ? "app" : "game";
async function renderShots() {
  const el = $("#shots");
  document.querySelectorAll<HTMLElement>("#shot-kind button").forEach((b) => b.classList.toggle("on", b.dataset.kind === shotKind));
  el.classList.toggle("wide", shotKind === "app");
  if (!selected) {
    el.classList.add("is-empty");
    el.innerHTML = emptyState("sidebarEmpty", "Select a project in the sidebar.");
    $("#shots-count").textContent = "";
    return;
  }
  const r = await invoke<{ dir: string; shots: Shot[] }>("list_shots", { slug: selected });
  shots = r.shots.filter((s) => (shotKind === "app") === s.file.startsWith("app-"));
  $("#shots-open").dataset.path = r.dir;
  $("#shots-count").textContent = `${shots.length} ${shots.length === 1 ? "item" : "items"}`;
  el.classList.toggle("is-empty", !shots.length);
  const today = new Date().toISOString().slice(0, 10);
  el.innerHTML = shots.length
    ? shots
        .map((s) => {
          const [d, t] = s.taken.split(" ");
          return `<figure data-path="${esc(s.path)}" class="${s.path === selectedShot ? "on" : ""}" title="${esc(s.file)}">
            <div class="thumb"><img loading="lazy" draggable="false" src="${base()}/shots/${encodeURIComponent(selected!)}/${encodeURIComponent(s.file)}"></div>
            <figcaption><span class="cap">${esc(t ?? s.file)}</span><span class="cap2">${esc(d === today ? "Today" : d)}</span></figcaption></figure>`;
        })
        .join("")
    : emptyState("photo", shotKind === "app" ? "No window screenshots yet." : "No game screenshots yet.");
}
function selectShot(path: string | null) {
  selectedShot = path;
  document.querySelectorAll<HTMLElement>("#shots figure").forEach((f) => f.classList.toggle("on", f.dataset.path === path));
}
async function shotMenu(path: string) {
  selectShot(path);
  const menu = await Menu.new({
    items: [
      { id: "open", text: "Open", action: () => invoke("open_path", { path }) },
      { id: "reveal", text: `Show in ${FILES}`, action: () => invoke("reveal", { path }) },
      { item: "Separator" },
      { id: "copy", text: "Copy Path", action: () => navigator.clipboard.writeText(path) },
    ],
  });
  await menu.popup();
}

// ---------------- app menu (sidebar footer) ----------------
async function appMenu() {
  const menu = null;
  await popupMenu($("#app-btn"), [
      { id: "info", text: `Afterengine ${appVersion}`, enabled: false },
      { id: "api", text: `Local API: 127.0.0.1:${port}`, enabled: false },
      { item: "Separator" },
      { id: "check-updates", text: "Check for Updates…", action: () => checkUpdates(true) },
      { id: "settings", text: "Settings…", accelerator: "Cmd+,", action: openSettings },
      { id: "rescan", text: "Rescan Projects", accelerator: "Cmd+Shift+R", action: () => rescan() },
      { id: "workspace", text: `Show Workspace in ${FILES}`, action: () => invoke("reveal", { path: rootPath }) },
      { item: "Separator" },
      { id: "copy-api", text: "Copy API Address", action: () => navigator.clipboard.writeText(`http://127.0.0.1:${port}`) },
      { item: "Separator" },
      { item: { About: { name: "Afterengine", version: appVersion, comments: "Godot Hub: play, cheat, test and check Godot projects" } } },
    ], true);
  void menu;
}

// ---------------- updates ----------------
type UpdateInfo = { version: string; current: string; notes?: string | null; date?: string | null } | null;
let updating = false;
function updateStatus(text: string) {
  $("#set-update-status").textContent = text;
}
// Release notes come from CHANGELOG.md: keep the first lines, without Markdown marks.
function plainNotes(md: string | null | undefined) {
  return (md ?? "")
    .split("\n")
    .map((l) => l.replace(/^#+\s*/, "").replace(/\*\*|`/g, "").trim())
    .filter(Boolean)
    .slice(0, 10)
    .join("\n");
}
async function checkUpdates(manual: boolean) {
  if (updating) return;
  updateStatus("Checking…");
  let u: UpdateInfo;
  try {
    u = await invoke<UpdateInfo>("update_check");
  } catch (e) {
    // No published release yet (or GitHub unreachable): say so plainly.
    if (/valid release JSON/i.test(String(e))) e = "no published release found";
    updateStatus(`Could not check: ${e}`);
    if (manual) await message(String(e), { title: "Could not check for updates", kind: "error" });
    return;
  }
  const at = new Date().toLocaleTimeString([], { hour: "2-digit", minute: "2-digit" });
  if (!u) {
    updateStatus(`Up to date, checked at ${at}`);
    if (manual) await message(`Afterengine ${appVersion} is the newest version.`, { title: "You’re up to date" });
    return;
  }
  updateStatus(`Version ${u.version} is available`);
  const notes = plainNotes(u.notes);
  const ok = await ask(`You have ${u.current}. Afterengine restarts after the update.${notes ? `\n\n${notes}` : ""}`, {
    title: `Afterengine ${u.version} is available`,
    okLabel: "Install and Restart",
    cancelLabel: "Later",
  });
  if (!ok) return;
  updating = true;
  $("#app-sub").textContent = "Downloading update…";
  try {
    await invoke("update_install");
  } catch (e) {
    updating = false;
    $("#app-sub").textContent = `Version ${appVersion}`;
    updateStatus(`Update failed: ${e}`);
    await message(String(e), { title: "Update failed", kind: "error" });
  }
}

// ---------------- tabs ----------------
function showTab(name: string) {
  activeTab = name;
  document.querySelectorAll<HTMLElement>("#tabs button").forEach((b) => b.classList.toggle("on", b.dataset.tab === name));
  document.querySelectorAll<HTMLElement>(".tab").forEach((t) => t.classList.toggle("on", t.id === `tab-${name}`));
  if (name === "logs") renderLogs();
  if (name === "shots") renderShots();
  if (name === "overview") renderOverview();
  if (name === "cheats") renderCheats();
  if (name === "tests") renderTests();
  if (name === "build") renderBuild();
  if (name === "playtest") renderPlaytest();
}

// ---------------- frame ratios ----------------
const DEFAULT_ASPECTS = "9:20, 9:18, 9:16";
function parseAspects(text: string): string[] {
  const out = text
    .split(/[,\s]+/)
    .map((t) => t.trim().match(/^(\d+(?:\.\d+)?)\s*[:/x]\s*(\d+(?:\.\d+)?)$/))
    .filter((m): m is RegExpMatchArray => !!m && +m[1] > 0 && +m[2] > 0)
    .map((m) => `${m[1]}:${m[2]}`);
  return [...new Set(out)];
}
function aspectList() {
  const list = parseAspects(ls.get("ae.aspects") ?? DEFAULT_ASPECTS);
  return list.length ? list : parseAspects(DEFAULT_ASPECTS);
}
function fillAspects() {
  const items = aspectList();
  const saved = (ls.get("ae.aspect") ?? "").replace("/", ":");
  setAspect(items.includes(saved) ? saved : items[0]);
}
function setAspect(a: string) {
  aspectValue = a.replace(":", "/");
  const [w, h] = aspectValue.split("/").map(Number);
  document.documentElement.style.setProperty("--ar", String(w / h));
  ls.set("ae.aspect", aspectValue);
  $("#aspect-label").textContent = a.replace("/", ":");
}
function aspectMenu() {
  const cur = aspectValue.replace("/", ":");
  popupMenu($("#aspect-btn"), [
    ...aspectList().map((a) => ({ id: `ar:${a}`, text: a, checked: a === cur, action: () => setAspect(a) })),
    { item: "Separator" },
    { id: "rs-2", text: "Render at Retina (Sharp)", checked: renderScale === 2, action: () => setRenderScale(2) },
    { id: "rs-1", text: "Render at 1x (Faster)", checked: renderScale === 1, action: () => setRenderScale(1) },
    { item: "Separator" },
    { id: "ar-edit", text: "Edit Ratios…", action: () => openSettings("play") },
  ]);
}
function setRenderScale(n: number) {
  renderScale = n;
  ls.set("ae.scale", String(n));
  if (status.url && (status.phase === "running" || status.phase === "loading")) loadGame(status.url);
  renderPlaceholder();
  updateToolbar();
}
function logSourceMenu() {
  const opts: [string, string][] = [["", "All Sources"], ["export", "Export"], ["game", "Game"], ["test", "Test"], ["app", "App"]];
  popupMenu($("#log-source-btn"), opts.map(([v, t]) => ({
    id: `src:${v}`, text: t, checked: logSource === v,
    action: () => { logSource = v; $("#log-source-label").textContent = t; renderLogs(); },
  })));
}

// ---------------- settings window ----------------
type SettingsInfo = { godot: string; godot_version?: string; cache_dir: string; cache_bytes: number; shots_dir: string; shots_bytes: number; data_dir: string; api: string; api_on: boolean; appearance: string };
let settingsInfo: SettingsInfo | null = null;
const fmtBytes = (n: number) => (n < 1e6 ? `${Math.round(n / 1e3)} KB` : n < 1e9 ? `${(n / 1e6).toFixed(1)} MB` : `${(n / 1e9).toFixed(2)} GB`);
const ENDPOINTS = [
  "GET  /projects", "GET  /status", "POST /play {project, full?}", "POST /stop", "POST /screenshot {target?}",
  "POST /tap {x, y}", "POST /swipe {x1, y1, x2, y2, ms}", "GET  /cheats/{slug}", "POST /cheat {id, value?}",
  "POST /perf {seconds?}", "GET  /logs?since&limit&source", "POST /appearance {mode}", "POST /tab {tab}", "POST /menu {id}",
];
function settingsPane(name: string) {
  document.querySelectorAll<HTMLElement>(".settings-tabs button").forEach((b) => b.classList.toggle("on", b.dataset.pane === name));
  document.querySelectorAll<HTMLElement>(".settings-body section").forEach((x) => x.classList.toggle("on", x.dataset.pane === name));
  $("#settings-title").textContent = $(`.settings-tabs button[data-pane="${name}"] span:last-child`)?.textContent ?? "";
}
function setAppearanceUI(mode: string) {
  document.querySelectorAll<HTMLElement>("#set-appearance button").forEach((b) => b.classList.toggle("on", b.dataset.mode === mode));
}
async function refreshSettingsInfo() {
  settingsInfo = await invoke<SettingsInfo>("settings_info");
  const i = settingsInfo;
  $("#set-godot").textContent = i.godot;
  $("#set-godot").title = i.godot;
  $("#set-godot-version").textContent = i.godot_version ?? "Not found";
  $("#set-api").textContent = i.api;
  $("#set-api-status").innerHTML = i.api_on ? `<span class="dot"></span>Running` : `<span class="dot off"></span>Off (port busy)`;
  $("#set-cache").innerHTML = withSep(`${fmtBytes(i.cache_bytes)}${SEP}${i.cache_dir}`);
  $("#set-shots").innerHTML = withSep(`${fmtBytes(i.shots_bytes)}${SEP}${i.shots_dir}`);
  $("#set-data").textContent = i.data_dir;
  setAppearanceUI(i.appearance);
}
function openSettings(pane = "general") {
  ($("#aspects") as HTMLInputElement).value = aspectList().join(", ");
  ($("#root") as HTMLInputElement).value = rootPath;
  ($("#set-restore") as HTMLInputElement).checked = ls.get("ae.restore") !== "0";
  ($("#set-touch") as HTMLInputElement).checked = ls.get("ae.touch") === "1";
  ($("#set-autoupdate") as HTMLInputElement).checked = ls.get("ae.autoupdate") !== "0";
  $("#set-version").textContent = `Version ${appVersion}`;
  $("#set-count").textContent = String(projects.length);
  $("#set-endpoints").innerHTML = ENDPOINTS.map((e) => `<div class="ep">${esc(e)}</div>`).join("");
  $("#settings-msg").textContent = "";
  settingsPane(pane);
  $("#sheet-backdrop").hidden = false;
  refreshSettingsInfo();
}
function closeSettings(apply = true) {
  $("#sheet-backdrop").hidden = true;
  if (!apply) return;
  const aspects = parseAspects(($("#aspects") as HTMLInputElement).value);
  if (aspects.length && aspects.join(", ") !== aspectList().join(", ")) {
    ls.set("ae.aspects", aspects.join(", "));
    fillAspects();
  }
  const v = ($("#root") as HTMLInputElement).value.trim();
  if (v && v !== rootPath) rescan(v);
}

function toggleTouch() {
  const b = $("#btn-touch");
  b.classList.toggle("on");
  ls.set("ae.touch", b.classList.contains("on") ? "1" : "0");
  if (status.url && (status.phase === "running" || status.phase === "loading")) loadGame(status.url);
  renderPlaceholder();
  updateToolbar();
}

function onMenu(id: string) {
  if (id.startsWith("tab:")) return showTab(id.slice(4));
  switch (id) {
    case "settings": return openSettings();
    case "check-updates": return checkUpdates(true);
    case "close-sheet": return closeSettings(false);
    case "sidebar": return toggleSidebar();
    case "app-menu": return appMenu();
    case "scale-1": return setRenderScale(1);
    case "scale-2": return setRenderScale(2);
    case "aspect-menu": return aspectMenu();
    case "back": return navGo(-1);
    case "forward": return navGo(1);
    case "run": return play(false);
    case "rebuild": return play(true);
    case "stop": return invoke("stop");
    case "shot": return status.phase === "running" || status.phase === "loading" ? takeScreenshot("game") : undefined;
    case "shot-app": return takeScreenshot("app");
    case "clear-logs": return clearLogs();
    case "touch": return toggleTouch();
    case "rescan": return rescan();
    case "reveal": {
      const p = projects.find((x) => x.slug === selected);
      if (p) invoke("reveal", { path: p.path });
    }
  }
}

// ---------------- wiring ----------------
async function main() {
  hydrateIcons();
  adaptPlatform();
  const info = await invoke<{ port: number; root: string; godot: string; version: string; status: Status }>("app_info");
  port = info.port;
  appVersion = info.version;
  $("#app-sub").textContent = `Version ${appVersion}`;
  if (ls.get("ae.sidebar") === "0") toggleSidebar();
  rootPath = info.root;
  godotPath = info.godot;
  projects = await invoke<Project[]>("list_projects");
  logs = await invoke<LogLine[]>("get_logs", { since: 0 });
  if (ls.get("ae.touch") === "1") $("#btn-touch").classList.add("on");
  renderProjects();
  if (ls.get("ae.restore") !== "0" && selected && projects.some((p) => p.slug === selected)) select(selected);
  else { selected = null; renderOverview(); }
  applyStatus(info.status);
  if (info.status.url && (info.status.phase === "running" || info.status.phase === "loading")) loadGame(info.status.url);

  // Sidebar: click, keyboard, context menu, filter.
  const list = $("#projects");
  list.addEventListener("mousedown", (e) => {
    const li = (e.target as HTMLElement).closest<HTMLElement>("li[data-slug]");
    if (li) select(li.dataset.slug!, true);
  });
  list.addEventListener("contextmenu", (e) => {
    const li = (e.target as HTMLElement).closest<HTMLElement>("li[data-slug]");
    e.preventDefault();
    if (li) projectMenu(li.dataset.slug!);
  });
  list.addEventListener("keydown", (e) => {
    const vis = visibleProjects();
    if (!vis.length) return;
    const i = Math.max(0, vis.findIndex((p) => p.slug === selected));
    let n = i;
    if (e.key === "ArrowDown") n = Math.min(vis.length - 1, i + 1);
    else if (e.key === "ArrowUp") n = Math.max(0, i - 1);
    else if (e.key === "Home") n = 0;
    else if (e.key === "End") n = vis.length - 1;
    else return;
    e.preventDefault();
    select(vis[n].slug, true);
  });
  $("#cat-btn").addEventListener("click", categoryMenu);
  $("#app-btn").addEventListener("click", appMenu);
  $("#filter").addEventListener("input", renderProjects);
  $("#filter").addEventListener("keydown", (e) => {
    if (e.key === "ArrowDown") { e.preventDefault(); const v = visibleProjects(); if (v.length) select(v[0].slug, true); }
    if (e.key === "Escape") { ($("#filter") as HTMLInputElement).value = ""; renderProjects(); }
  });
  setCategory(category);

  document.querySelectorAll<HTMLElement>("#tabs button").forEach((b) => b.addEventListener("click", () => showTab(b.dataset.tab!)));
  $("#btn-run").addEventListener("click", () => play(false));
  $("#btn-stop").addEventListener("click", () => invoke("stop"));
  $("#btn-shot").addEventListener("click", () => takeScreenshot("game"));
  $("#btn-touch").addEventListener("click", toggleTouch);

  fillAspects();
  $("#aspect-btn").addEventListener("click", aspectMenu);
  wireCheats();
  wirePlaytest();
  $("#t-list").addEventListener("mousedown", (e) => {
    const r = (e.target as HTMLElement).closest<HTMLElement>("[data-test]");
    if (!r) return;
    testSel = r.dataset.test!;
    renderTests();
  });
  $("#t-list").addEventListener("dblclick", (e) => {
    if ((e.target as HTMLElement).closest("[data-test]")) runSelectedTest();
  });
  $("#t-run").addEventListener("click", runSelectedTest);
  $("#btn-sidebar").addEventListener("click", toggleSidebar);
  $("#btn-back").addEventListener("click", () => navGo(-1));
  $("#btn-fwd").addEventListener("click", () => navGo(1));

  // Logs
  $("#log-source-btn").addEventListener("click", logSourceMenu);
  $("#log-search").addEventListener("input", renderLogs);
  $("#log-errors").addEventListener("click", (e) => {
    (e.currentTarget as HTMLElement).classList.toggle("on");
    renderLogs();
  });
  $("#log-clear").addEventListener("click", clearLogs);

  // Screenshots
  const sv = $("#shots");
  sv.addEventListener("mousedown", (e) => {
    const f = (e.target as HTMLElement).closest<HTMLElement>("figure");
    selectShot(f?.dataset.path ?? null);
  });
  sv.addEventListener("dblclick", (e) => {
    const f = (e.target as HTMLElement).closest<HTMLElement>("figure");
    if (f) invoke("open_path", { path: f.dataset.path });
  });
  sv.addEventListener("contextmenu", (e) => {
    e.preventDefault();
    const f = (e.target as HTMLElement).closest<HTMLElement>("figure");
    if (f) shotMenu(f.dataset.path!);
  });
  document.querySelectorAll<HTMLElement>("#shot-kind button").forEach((b) =>
    b.addEventListener("click", () => {
      shotKind = b.dataset.kind === "app" ? "app" : "game";
      ls.set("ae.shotKind", shotKind);
      renderShots();
    }),
  );
  $("#shots-open").addEventListener("click", (e) => invoke("reveal", { path: (e.currentTarget as HTMLElement).dataset.path }));

  // Settings window
  $("#sheet-done").addEventListener("click", () => closeSettings(true));
  $("#sheet-backdrop").addEventListener("mousedown", (e) => { if (e.target === e.currentTarget) closeSettings(true); });
  document.querySelectorAll<HTMLElement>(".settings-tabs button").forEach((b) => b.addEventListener("click", () => settingsPane(b.dataset.pane!)));
  document.querySelectorAll<HTMLElement>("#set-appearance button").forEach((b) =>
    b.addEventListener("click", async () => {
      setAppearanceUI(b.dataset.mode!);
      await invoke("appearance", { mode: b.dataset.mode });
    }),
  );
  $("#set-restore").addEventListener("change", (e) => ls.set("ae.restore", (e.target as HTMLInputElement).checked ? "1" : "0"));
  $("#set-autoupdate").addEventListener("change", (e) => ls.set("ae.autoupdate", (e.target as HTMLInputElement).checked ? "1" : "0"));
  $("#set-update-check").addEventListener("click", () => checkUpdates(true));
  $("#set-touch").addEventListener("change", (e) => {
    const on = (e.target as HTMLInputElement).checked;
    if (on !== $("#btn-touch").classList.contains("on")) toggleTouch();
  });
  $("#root-choose").addEventListener("click", async () => {
    const dir = await openDialog({ directory: true, defaultPath: ($("#root") as HTMLInputElement).value || undefined });
    if (typeof dir === "string") ($("#root") as HTMLInputElement).value = dir;
  });
  $("#root-reveal").addEventListener("click", () => invoke("reveal", { path: ($("#root") as HTMLInputElement).value }));
  $("#set-api-copy").addEventListener("click", () => {
    navigator.clipboard.writeText(`http://127.0.0.1:${port}`);
    $("#settings-msg").textContent = "Address copied.";
  });
  document.querySelectorAll<HTMLElement>("[data-reveal]").forEach((b) =>
    b.addEventListener("click", () => {
      const i = settingsInfo;
      if (!i) return;
      const path = { cache: i.cache_dir, shots: i.shots_dir, data: i.data_dir }[b.dataset.reveal as "cache" | "shots" | "data"];
      invoke("open_path", { path });
    }),
  );
  $("#set-clear-cache").addEventListener("click", async () => {
    const ok = await ask("The next Play of each project runs a full export again.", { title: "Clear the export cache?", kind: "warning", okLabel: "Clear Cache" });
    if (!ok) return;
    try {
      await invoke("clear_cache");
      $("#settings-msg").textContent = "Cache cleared.";
    } catch (e) {
      $("#settings-msg").textContent = String(e);
    }
    refreshSettingsInfo();
  });
  document.addEventListener("keydown", (e) => {
    if ($("#sheet-backdrop").hidden) return;
    if (e.key === "Escape" || (e.key === "Enter" && !(e.target as HTMLElement).matches("input"))) closeSettings(true);
  });

  // No browser context menu on app chrome (log text keeps it for Copy).
  document.addEventListener("contextmenu", (e) => {
    const t = e.target as HTMLElement;
    if (!t.closest("#log .c-msg, input, .sel")) e.preventDefault();
  });
  // Inactive-window look for selections.
  window.addEventListener("blur", () => document.body.classList.add("inactive"));
  window.addEventListener("focus", () => document.body.classList.remove("inactive"));

  await listen<LogLine>("log", (e) => {
    addLog(e.payload);
    if (e.payload.source === "test" && testRunning) {
      testLive.push(e.payload.text);
      if (activeTab === "tests") renderTestDetail();
    }
  });
  await listen<{ phase: string; index?: number; slug?: string; name?: string }>("playtest", async (e) => {
    // A saved play-test started over the HTTP API: show it, so the run is visible.
    if (e.payload.phase === "open" && e.payload.slug === selected) {
      ptSaved = await invoke<typeof ptSaved>("playtests", { slug: selected });
      ptFor = selected;
      const t = ptSaved.find((x) => x.name === e.payload.name);
      if (t) {
        ptName = t.name;
        ptSteps = t.steps.map((x) => ({ ...x }));
        ptDirty = false;
      }
      if (activeTab === "playtest") renderPlaytest();
    }
    if (e.payload.phase === "step" && e.payload.index != null) {
      ptPlaying = e.payload.index;
      if (activeTab === "playtest") renderSteps();
    }
  });
  await listen<{ phase: string; got?: number; total?: number | null }>("update", (e) => {
    const { phase, got = 0, total } = e.payload;
    $("#app-sub").textContent =
      phase === "restart" ? "Installing update…" : total ? `Downloading update ${Math.round((got / total) * 100)}%` : "Downloading update…";
  });
  await listen<Status>("status", (e) => applyStatus(e.payload));
  await listen<string>("select-project", (e) => select(e.payload));
  await listen<string>("menu", (e) => onMenu(e.payload));
  await listen<boolean>("capture-mode", (e) => document.body.classList.toggle("capture", e.payload));
  await listen("screenshot", () => activeTab === "shots" && renderShots());
  await listen<{ id: number; cmd: string; args: unknown }>("bridge-request", (e) => {
    const w = iframe.contentWindow;
    if (!w || !status.url || !iframe.classList.contains("live")) {
      invoke("bridge_response", { id: e.payload.id, payload: { error: "no game loaded in the play pane" } });
      return;
    }
    w.postMessage({ __aeReq: 1, id: e.payload.id, cmd: e.payload.cmd, args: e.payload.args }, "*");
  });

  list.focus();
  if (ls.get("ae.autoupdate") !== "0") setTimeout(() => checkUpdates(false), 4000);
}

main();
