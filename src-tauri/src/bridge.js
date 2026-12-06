// Afterengine bridge: injected at the top of the exported game's index.html.
// Talks to the hub UI (parent window) with postMessage: forwards console output,
// reports when the engine has started, and answers screenshot / tap / swipe requests.
(function () {
  "use strict";
  const params = new URLSearchParams(location.search);
  const send = (msg) => {
    try { parent.postMessage(Object.assign({ __ae: 1 }, msg), "*"); } catch (_) { /* ignore */ }
  };

  // "Touch mode": make Godot's DisplayServer.is_touchscreen_available() return true.
  if (params.get("touch") === "1") window.ontouchstart = null;

  // ?scale=1 renders at 1x on Retina screens: a quarter of the pixels for GPU-heavy scenes.
  // Godot sizes its canvas from devicePixelRatio, so it has to be pinned before the engine starts.
  if (params.get("scale") === "1") {
    try { Object.defineProperty(window, "devicePixelRatio", { configurable: true, get: () => 1 }); } catch (_) { /* ignore */ }
  }

  // ?pdb=1 keeps the WebGL drawing buffer (old behaviour, costs a copy every frame).
  const keepBuffer = params.get("pdb") === "1";
  if (keepBuffer) {
    const origGetContext = HTMLCanvasElement.prototype.getContext;
    HTMLCanvasElement.prototype.getContext = function (type, attrs) {
      if (type === "webgl2" || type === "webgl" || type === "experimental-webgl") {
        attrs = Object.assign({}, attrs || {}, { preserveDrawingBuffer: true });
      }
      return origGetContext.call(this, type, attrs);
    };
  }

  // Wrap requestAnimationFrame (Godot's main loop runs on it) to
  //  - read the canvas right after Godot draws a frame (no preserveDrawingBuffer needed),
  //  - measure frame intervals and frame work time for /perf.
  const origRAF = window.requestAnimationFrame.bind(window);
  const captures = [];
  const perf = { last: 0, gaps: [], work: [] };
  const RING = 1200;
  window.requestAnimationFrame = function (cb) {
    return origRAF(function (t) {
      const t0 = performance.now();
      cb(t);
      const t1 = performance.now();
      if (perf.last) {
        perf.gaps.push(t0 - perf.last);
        perf.work.push(t1 - t0);
        if (perf.gaps.length > RING) { perf.gaps.shift(); perf.work.shift(); }
      }
      perf.last = t0;
      if (captures.length) {
        const c = document.getElementById("canvas");
        while (captures.length) {
          const done = captures.shift();
          try { done(c ? c.toDataURL("image/png") : null); } catch (e) { done(null); }
        }
      }
    });
  };

  // Console → hub Logs tab, batched (one message every 200 ms, not one per line).
  let ready = false;
  let queue = [];
  let flushTimer = 0;
  const pushLog = (level, text) => {
    queue.push({ level, text });
    if (queue.length > 500) queue.splice(0, queue.length - 500);
    if (!flushTimer) flushTimer = setTimeout(() => { flushTimer = 0; const lines = queue; queue = []; send({ type: "logs", lines }); }, 200);
  };
  const fmt = (a) => {
    if (typeof a === "string") return a;
    if (a instanceof Error) return a.stack || String(a);
    try { return JSON.stringify(a); } catch (_) { return String(a); }
  };
  ["log", "info", "warn", "error", "debug"].forEach((level) => {
    const orig = console[level].bind(console);
    console[level] = (...args) => {
      const text = args.map(fmt).join(" ");
      pushLog(level, text);
      if (!ready && /^Godot Engine v/.test(text)) {
        ready = true;
        setTimeout(() => send({ type: "ready" }), 300);
      }
      orig(...args);
    };
  });
  window.addEventListener("error", (e) => pushLog("error", `${e.message} (${e.filename}:${e.lineno})`));
  window.addEventListener("unhandledrejection", (e) => pushLog("error", `Unhandled rejection: ${fmt(e.reason)}`));

  const canvas = () => {
    const c = document.getElementById("canvas") || document.querySelector("canvas");
    if (!c) throw new Error("game canvas not found");
    return c;
  };
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  // Game-canvas pixel coordinates → client (CSS) coordinates.
  function toClient(c, x, y) {
    const r = c.getBoundingClientRect();
    return { clientX: r.left + (x * r.width) / c.width, clientY: r.top + (y * r.height) / c.height };
  }

  let touchId = 100;
  function touch(type, c, pt, id) {
    // Godot only reads changedTouches[i].{identifier, clientX, clientY}; WebKit on macOS has
    // no Touch constructor, so build a plain Event carrying those fields.
    const t = { identifier: id, target: c, clientX: pt.clientX, clientY: pt.clientY, pageX: pt.clientX, pageY: pt.clientY, screenX: pt.clientX, screenY: pt.clientY, force: 1 };
    const ev = new Event(type, { bubbles: true, cancelable: true });
    const list = [t];
    Object.defineProperty(ev, "changedTouches", { value: list });
    Object.defineProperty(ev, "touches", { value: type === "touchend" ? [] : list });
    Object.defineProperty(ev, "targetTouches", { value: type === "touchend" ? [] : list });
    c.dispatchEvent(ev);
  }
  function mouse(type, c, pt) {
    const init = { bubbles: true, cancelable: true, clientX: pt.clientX, clientY: pt.clientY, button: 0, buttons: type === "mouseup" ? 0 : 1, pointerId: 1, pointerType: "mouse", isPrimary: true, pressure: type === "mouseup" ? 0 : 0.5 };
    if (type === "pointermove") c.dispatchEvent(new PointerEvent("pointermove", init));
    else c.dispatchEvent(new MouseEvent(type, init));
  }
  function pointer(mode, phase, c, pt, id) {
    if (mode === "mouse") mouse(phase === "down" ? "mousedown" : phase === "up" ? "mouseup" : "pointermove", c, pt);
    else touch(phase === "down" ? "touchstart" : phase === "up" ? "touchend" : "touchmove", c, pt, id);
  }

  async function handle(cmd, a) {
    a = a || {};
    const mode = a.mode === "mouse" ? "mouse" : "touch";
    if (cmd === "screenshot") {
      const c = canvas();
      if (!keepBuffer) {
        // Taken right after Godot's next frame; fall back to a direct read after 1 s.
        const url = await Promise.race([new Promise((r) => captures.push(r)), sleep(1000).then(() => null)]);
        if (url) return { dataUrl: url, width: c.width, height: c.height };
      }
      return { dataUrl: c.toDataURL("image/png"), width: c.width, height: c.height };
    }
    if (cmd === "perf") {
      const secs = Math.min(20, Math.max(1, +a.seconds || 0));
      if (secs > 0 && a.seconds) { perf.gaps.length = 0; perf.work.length = 0; perf.last = 0; await sleep(secs * 1000); }
      const g = perf.gaps.slice().sort((x, y) => x - y);
      const w = perf.work.slice().sort((x, y) => x - y);
      const q = (arr, p) => (arr.length ? arr[Math.min(arr.length - 1, Math.floor(arr.length * p))] : 0);
      const sum = perf.gaps.reduce((x, y) => x + y, 0);
      const r1 = (x) => Math.round(x * 10) / 10;
      return {
        frames: g.length,
        seconds: r1(sum / 1000),
        fps: sum ? r1((g.length * 1000) / sum) : 0,
        frame_ms: { p50: r1(q(g, 0.5)), p95: r1(q(g, 0.95)), p99: r1(q(g, 0.99)), max: r1(g[g.length - 1] || 0) },
        work_ms: { p50: r1(q(w, 0.5)), p95: r1(q(w, 0.95)), max: r1(w[w.length - 1] || 0) },
        hitches_over_33ms: g.filter((x) => x > 33.4).length,
        hitches_over_50ms: g.filter((x) => x > 50).length,
        preserve_drawing_buffer: keepBuffer,
      };
    }
    if (cmd === "cheat") {
      // The game's hub bridge defines window.afterengine in debug web builds (README: Cheats protocol).
      const api = window.afterengine;
      if (!api || typeof api.cheat !== "function") throw new Error("this build has no cheat bridge (hub bridge, debug web export)");
      if (a.value === undefined || a.value === null) api.cheat(String(a.id));
      else api.cheat(String(a.id), Number(a.value));
      await sleep(300);
      let state = null;
      try { state = JSON.parse(api.lastState || "null"); } catch { /* keep null */ }
      return { id: a.id, state };
    }
    if (cmd === "info") {
      const c = canvas();
      return { width: c.width, height: c.height, touchscreen: "ontouchstart" in window, ready };
    }
    if (cmd === "tap") {
      const c = canvas();
      const pt = toClient(c, +a.x, +a.y);
      const id = ++touchId;
      if (mode === "mouse") pointer(mode, "move", c, pt, id);
      pointer(mode, "down", c, pt, id);
      await sleep(+a.ms || 60);
      pointer(mode, "up", c, pt, id);
      return { mode, x: +a.x, y: +a.y, canvas: [c.width, c.height] };
    }
    if (cmd === "swipe") {
      const c = canvas();
      const ms = Math.max(16, +a.ms || 300);
      const steps = Math.max(2, Math.round(ms / 16));
      const id = ++touchId;
      const at = (t) => toClient(c, +a.x1 + (a.x2 - a.x1) * t, +a.y1 + (a.y2 - a.y1) * t);
      if (mode === "mouse") pointer(mode, "move", c, at(0), id);
      pointer(mode, "down", c, at(0), id);
      for (let i = 1; i <= steps; i++) {
        await sleep(ms / steps);
        pointer(mode, "move", c, at(i / steps), id);
      }
      pointer(mode, "up", c, at(1), id);
      return { mode, from: [+a.x1, +a.y1], to: [+a.x2, +a.y2], ms, steps, canvas: [c.width, c.height] };
    }
    throw new Error(`unknown command '${cmd}'`);
  }

  // Play-test recorder: the user's own clicks/touches on the canvas become tap and swipe steps
  // in game-canvas pixels (the same space the replay uses). Only trusted (real) events count.
  let rec = null;
  const toCanvas = (c, e) => {
    const r = c.getBoundingClientRect();
    const p = e.changedTouches ? e.changedTouches[0] : e;
    return { x: Math.round(((p.clientX - r.left) * c.width) / r.width), y: Math.round(((p.clientY - r.top) * c.height) / r.height) };
  };
  const recDown = (e) => {
    if (!rec || rec.down || !e.isTrusted) return;
    let c; try { c = canvas(); } catch (_) { return; }
    rec.down = Object.assign(toCanvas(c, e), { t: performance.now() });
  };
  const recUp = (e) => {
    if (!rec || !rec.down || !e.isTrusted) return;
    const c = canvas();
    const up = toCanvas(c, e);
    const d = rec.down;
    rec.down = null;
    const now = performance.now();
    const wait = Math.round(d.t - rec.lastEnd);
    rec.lastEnd = now;
    const ms = Math.max(16, Math.round(now - d.t));
    if (wait > 50) send({ type: "rec", step: { kind: "wait", ms: Math.min(wait, 30000) } });
    const moved = Math.hypot(up.x - d.x, up.y - d.y) > 12 * (c.width / c.getBoundingClientRect().width);
    send({ type: "rec", step: moved ? { kind: "swipe", x1: d.x, y1: d.y, x2: up.x, y2: up.y, ms } : { kind: "tap", x: d.x, y: d.y, ms: Math.min(ms, 1000) } });
  };
  ["pointerdown", "touchstart"].forEach((t) => window.addEventListener(t, recDown, true));
  ["pointerup", "touchend"].forEach((t) => window.addEventListener(t, recUp, true));

  window.addEventListener("message", async (ev) => {
    const m = ev.data;
    if (m && m.__aeRec !== undefined) {
      rec = m.__aeRec ? { down: null, lastEnd: performance.now() } : null;
      return;
    }
    if (!m || !m.__aeReq) return;
    try {
      send({ type: "resp", id: m.id, result: await handle(m.cmd, m.args) });
    } catch (e) {
      send({ type: "resp", id: m.id, error: String((e && e.message) || e) });
    }
  });
})();
