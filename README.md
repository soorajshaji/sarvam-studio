# Sarvam Studio

An **unofficial** visual builder for teams of AI agents that run on [Sarvam AI](https://www.sarvam.ai/)'s models.
Draw an orchestrator, sub-orchestrators and agents on a canvas, give them MCP servers and skills, link
other teams, then deploy the team as a chat link on your PC or export it as a folder or container image
that runs anywhere.

> **Not affiliated with Sarvam AI.** This project is not made, endorsed or supported by Sarvam AI.
> "Sarvam" and the model names are theirs. It needs your own Sarvam API key, and you pay Sarvam for what
> your teams use.

It comes two ways:

- **The Studio app** (`apps/studio`): a desktop app with the canvas and a Settings panel for the theme
  and your API key. Download the installer from [Releases](https://github.com/soorajshaji/sarvam-studio/releases).
- **A package for other apps**: the canvas as a React component (`sarvam-studio` npm package) and its
  Tauri commands (`sarvam-studio-tauri` crate). [Sarvam Desktop](https://github.com/soorajshaji/sarvam-desktop)
  embeds Studio this way.

## What a team can do

- **Nodes:** one orchestrator per team, plus sub-orchestrators and agents. Any of them can hand work to any
  node except the orchestrator; each node has one caller, and loops are refused.
- **Linked teams:** a node can stand for another Studio project. Without a URL it runs in the same process
  (and is deployed along with this team); with a URL it is called at `POST {url}/invocations`, with an
  optional bearer token.
- **MCP servers:** installed servers from `~/.sarvam/mcp.json`, or remote servers by URL with a bearer token
  and custom headers. Secrets live in the OS keychain; team files only hold `keychain:<name>` references.
- **Skills:** create, edit and delete saved skills (`~/.sarvam/skills/<name>/SKILL.md`) and attach them to agents.
- **UI in chat:** agents can show cards, lists, forms and buttons (A2UI v0.9). The server checks every
  component against the catalog and sends mistakes back to the model to fix.
- **Languages and voice:** the chat page can offer a language picker and read replies aloud with Sarvam text
  to speech (see below).
- **Deploy:** a local chat page at `http://127.0.0.1:<port>/a/<team>/<key>/`, plus `POST .../invocations`
  for other teams and programs.
- **Export:** a folder with the team, the `sarvam-studio` server, run scripts and container images
  (linux/amd64 and linux/arm64) built without Docker. Settings and secrets go in `.env`.

Everything is stored in `~/.sarvam/` (override with `SARVAM_HOME`), shared with any other app on the same SDK.

### Languages and voice
Add a `chat:` block to the team file. Everything in it is optional and off by default.
```yaml
chat:
  languages: [en-IN, hi-IN, ta-IN]   # shows a picker; the model is told to reply in the chosen language
  voice:
    input: true                       # a microphone button: what you say is typed into the box
    output: true                      # a read-aloud button on each reply
    speaker: anushka                  # optional voice name; lowercase
```
Languages are the ones Sarvam's text to speech speaks: `en-IN`, `hi-IN`, `bn-IN`, `gu-IN`, `kn-IN`, `ml-IN`,
`mr-IN`, `od-IN`, `pa-IN`, `ta-IN`, `te-IN`. A reply is spoken in the language chosen in the picker (English
when the team offers none).

- **Cost and privacy:** the text of a reply (for `output`) and the recording (for `input`) are sent to Sarvam and
  billed to the API key the team runs with. Recordings aren't stored or logged. A reply of more than 6,000
  characters isn't spoken, and at most 4 replies are spoken or recordings processed at once.
- **The visitor can't choose the voice.** The speaker comes from the team file; the page only sends text and a
  language.
- **Voice input:** the microphone asks the browser for permission first, records up to 30 seconds (the most Sarvam
  takes), and sends the recording to `POST .../stt`. The language is detected, so someone can speak a language
  other than the one in the picker; the picker switches if the team offers it. The words go into the message box
  to be checked before sending. The browser needs a secure page, which the local link (`127.0.0.1`) is.
- **Exported teams** answer `POST /tts` with `{"text": "...", "language": "hi-IN"}` and `POST /stt` with the
  recording as the body (`Content-Type` of `audio/webm`, `audio/ogg`, `audio/wav`, `audio/mpeg`, `audio/mp4`,
  `audio/aac` or `audio/flac`, up to 1 MB). Both need the same bearer token as `/invocations` when
  `STUDIO_AUTH_TOKEN` is set.
- Not built yet: translating through English. The settings are edited in the team file; the Studio app has no
  form for them yet.


## Layout

| Path | What it is |
| --- | --- |
| `crates/sarvam-studio-core` | Team model and rules, the runtime, linked teams, MCP pool, skills, store, export and images |
| `crates/sarvam-studio-server` | The `sarvam-studio` binary: `serve` (deployed teams), `run` (one exported team), `export` |
| `crates/sarvam-studio-tauri` | The `studio_*` Tauri commands, for the Studio app and apps that embed it |
| `packages/studio-ui` | The `sarvam-studio` npm package: the React canvas, inspector and settings |
| `packages/studio-chat` | The chat page the server embeds (built into `crates/sarvam-studio-server/web`) |
| `apps/studio` | The standalone Studio app (Tauri) |
| `scripts/` | Build, release, upgrade and link scripts (PowerShell 7, any OS) |

The API client comes from [sarvam-sdk](https://github.com/soorajshaji/sarvam-sdk).

## Build and run

Needs Rust 1.88+, Node 22+, pnpm and PowerShell 7 (`pwsh`).

```powershell
pnpm install
./scripts/build-sidecar.ps1 -Debug   # chat page + server, copied next to the app
cd apps/studio
pnpm tauri dev                       # or: pnpm dev, for the UI alone with sample data in a browser
```

Release build of the app: `./scripts/build-sidecar.ps1`, then `pnpm tauri build` in `apps/studio`.
Container images on export need the static Linux servers in `dist-linux/` (`./scripts/build-linux.ps1`);
without them, export skips the images.

### Checks

```powershell
./scripts/build-sidecar.ps1 -Debug
cargo test --workspace
pnpm -r test
pnpm --filter sarvam-studio build    # the npm package, into packages/studio-ui/dist
```

## Versions

One version for everything in this repo: the crates, the npm package, the server and the app always
release together as `vX.Y.Z` ([semantic versioning](https://semver.org/); before 1.0 a minor bump may
break things). It is set in [`Cargo.toml`](Cargo.toml) (`[workspace.package] version`), and
`scripts/release.ps1` copies it into every `package.json` and `tauri.conf.json`. Changes and upgrade notes:
[`CHANGELOG.md`](CHANGELOG.md).

The server reports its version at `/health`, and an app only reuses a running server of its own version.
A newer server takes over from an older one, which then exits by itself.

### The SDK

Pinned in `Cargo.toml` to a [sarvam-sdk](https://github.com/soorajshaji/sarvam-sdk) tag.

```powershell
./scripts/upgrade-sdk.ps1 0.2.0      # move to another SDK release
./scripts/link-local.ps1             # use ../sarvam-sdk while changing both
./scripts/link-local.ps1 -Unlink     # back to the pinned release
```

Linking writes `.cargo/config.toml`, which git ignores, and the release script refuses to run while linked.

### Release

```powershell
./scripts/release.ps1 0.2.0          # versions, checks, commit and tag; never pushes
git push origin main v0.2.0
```

The [release workflow](.github/workflows/release.yml) then attaches to the GitHub Release: the server for
Windows, macOS and Linux (`sarvam-studio-<target-triple>`), the static Linux servers, the npm package
(`sarvam-studio-<version>.tgz`), the Windows installer of the app, and `SHA256SUMS`.

## Use Studio in another app

1. **Rust:** depend on the Tauri commands and register them.

   ```toml
   sarvam-studio-tauri = { git = "https://github.com/soorajshaji/sarvam-studio", tag = "v0.1.0" }
   ```

   ```rust
   app.manage(sarvam_studio_tauri::StudioHost::new(sarvam_home));
   // and every sarvam_studio_tauri::commands::studio_* in tauri::generate_handler![...]
   ```

2. **UI:** install the package from the release, and point Tailwind v4 at it.

   ```json
   "sarvam-studio": "https://github.com/soorajshaji/sarvam-studio/releases/download/v0.1.0/sarvam-studio-0.1.0.tgz"
   ```

   ```css
   @import "tailwindcss";
   @import "sarvam-studio/tokens.css";
   @import "sarvam-studio/styles.css";
   @source "../node_modules/sarvam-studio/dist";
   ```

   ```tsx
   import { Studio, tauriApi } from "sarvam-studio";
   <Studio api={tauriApi(invoke, listen)} />   // add `settings` for Studio's own theme and API key panel
   ```

3. **Server:** bundle `sarvam-studio-<target-triple>` from the release as a Tauri sidecar
   (`bundle.externalBin: ["binaries/sarvam-studio"]`), and the static Linux servers as `linux/` resources
   for container exports.

Keep all three on the same version. Sarvam Desktop does this with one command, `upgrade-studio.ps1`.

## License

MIT or Apache-2.0, at your option.
