# Changelog

All notable changes. Versions follow [semantic versioning](https://semver.org/); before 1.0 a minor
version may break things. Each release has an **Upgrading** section when apps that embed Studio need to
change anything.

## [Unreleased]
### Added
- Spoken replies: a team can turn on `chat.voice.output`, and each reply on the chat page gets a read-aloud
  button. The page asks the server at `POST .../tts`, which cuts long replies into pieces, speaks them with
  Sarvam text to speech and returns WAV audio. Exported teams have `POST /tts` behind the same bearer token.
- Voice input: a team can turn on `chat.voice.input`, and the chat page's message box gets a microphone. A
  recording of up to 30 seconds goes to `POST .../stt`, which turns it into text with Sarvam speech to text and
  detects the language. The text is added to the message box for the person to check. Exported teams have
  `POST /stt` behind the same bearer token.
- Language picker: a team lists `chat.languages` (such as `hi-IN`) and the chat page shows a picker. The choice
  is sent with each message, and the model is told to reply in that language.
- `chat:` settings in the team file (`languages`, `voice.input`, `voice.output`, `voice.speaker`), checked when the team is
  saved. The chat page's `/info` reports the languages and whether voice is on, never the speaker.
- The chat page has a header with an avatar, a new-chat button and a theme toggle, a stop-speaking button, a
  banner when the team can't be loaded, and a flat look without borders.
### Changed
- The chat page's Content-Security-Policy allows `blob:` audio (`media-src 'self' blob:`), so spoken replies play.
- The CopilotKit inspector button is off on the chat page.
### Upgrading
- Nothing to do. Teams without a `chat:` block behave as before.
- Apps that embed Studio and read or write team files themselves must keep the `chat:` block when saving.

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
