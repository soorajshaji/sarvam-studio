# Changelog

All notable changes. Versions follow [semantic versioning](https://semver.org/); before 1.0 a minor
version may break things. Each release has an **Upgrading** section when apps that embed Studio need to
change anything.

## [0.1.1] - unreleased
Fixes the release build. The `v0.1.0` release workflow failed, so no `v0.1.0` binaries or npm package were published.
### Fixed
- CI and release builds: the repository now pins pnpm with `packageManager` (and records it in `pnpm-lock.yaml`), so `pnpm/action-setup` runs.
- The Linux static build uses `mlugg/setup-zig@v2`; `v1` could no longer download Zig.
- Clippy warnings fixed in the previous commit now ship in a tagged release.

## [0.1.0] - 2026-12-26

First release as its own repository.

### Added
- Linked teams: a node that stands for another Studio project, run in process or called at `{url}/invocations`.
- Every node kind can hand work on (agents too); one caller per node and no loops still hold.
- `POST /a/<team>/<key>/invocations` on the local deploy server.
- MCP servers by URL take a bearer token and custom headers in the Add server form; values stay in the keychain.
- Saved skills can be edited and deleted (deleting takes them off every saved team).
- The standalone app has a Settings panel: theme (system, light, dark) and the Sarvam API key.
  Embedding apps opt in with `<Studio settings />`.
- The server reports its version at `/health`; apps only reuse a server of their own version.
- `render_ui` checks every component's props against the A2UI v0.9 basic catalog, so mistakes go back to
  the model instead of failing in the chat page.
- An in-app form for naming a new team, instead of the browser prompt.
- The npm package builds to `dist/` with types, `styles.css` and `tokens.css`, and is attached to releases.

### Changed
- Crates renamed: `studio-core`, `studio-server`, `studio-tauri` are now `sarvam-studio-core`,
  `sarvam-studio-server`, `sarvam-studio-tauri`. The binary is still `sarvam-studio`.
- The npm package is `sarvam-studio` (was `@sarvam/studio`, a scope owned by someone else).
- Uses `sarvam-sdk` v0.1.0 (was `sarvam-rs`).
- The standalone app's identifier is `io.github.soorajshaji.sarvamstudio`.

### Upgrading
- Rust: depend on `sarvam-studio-tauri` and replace `studio_tauri::` with `sarvam_studio_tauri::`.
- UI: import from `sarvam-studio` instead of `@sarvam/studio`. Add `@import "sarvam-studio/styles.css"` and
  replace the Tailwind `@source` that pointed at Studio's source with `@source "../node_modules/sarvam-studio/dist"`.
