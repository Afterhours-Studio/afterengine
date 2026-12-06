# Contributing

Thanks for helping. Afterengine is small on purpose: plain TypeScript UI, Rust core, no framework.

1. `npm ci`, then `npm run app` to develop (the UI reloads on save; Rust changes rebuild).
2. Before a pull request: `npm run lint && npm test && npm run build` (the same checks CI runs).
3. Commits follow [Conventional Commits](https://www.conventionalcommits.org/) (`feat(ui): …`,
   `fix(server): …`, `docs: …`). User-facing changes get a line under `## [Unreleased]` in
   `CHANGELOG.md`.
4. Labels and buttons use Title Case; hints and descriptions use sentence case. On macOS follow the
   Human Interface Guidelines (system colours, native menus, no web-style cards); keep Windows
   working too (`body.no-mac` in the CSS, `platform.rs` in Rust; CI builds both).
5. Decisions that are not obvious from the code go in `docs/DECISIONS.md` with the reason.

Afterengine must never write into the user's Godot projects; work in the shadow project under
`~/Library/Caches/afterengine/` instead.
