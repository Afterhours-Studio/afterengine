import { defineConfig } from "vite";

// The game iframe must be same-origin with the UI: WebKit throttles requestAnimationFrame in
// cross-origin frames the user has not interacted with (measured: 25 fps instead of 60).
// In dev the Rust server is proxied under the Vite origin; see docs/DECISIONS.md.
const api = "http://127.0.0.1:47800";
const proxied = ["/game", "/bridge.js", "/icon", "/shots"];

export default defineConfig({
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
    proxy: Object.fromEntries(proxied.map((p) => [p, { target: api, changeOrigin: true }])),
  },
  build: { target: "safari16", outDir: "dist" },
});
