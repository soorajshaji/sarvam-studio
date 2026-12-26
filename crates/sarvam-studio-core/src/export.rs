//! Export a team as a folder that runs without Studio: the team file, the
//! `sarvam-studio` binary, the MCP servers and skills it uses, run scripts,
//! and container images (amd64 and arm64) written without any container engine.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde_json::{json, Map, Value};

use crate::image::{self, Arch};
use crate::mcp::token_env;
use crate::store::Store;
use crate::team::{Kind, Team};

pub const EXE: &str = if cfg!(windows) { "sarvam-studio.exe" } else { "sarvam-studio" };
const PORT: u16 = 8080;

/// One stage of an export, for showing progress.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Step {
    pub id: String,
    pub label: String,
    /// `running`, `done`, `skipped` or `failed`.
    pub status: &'static str,
    pub detail: Option<String>,
}

fn step(p: &dyn Fn(&Step), id: &str, label: &str, status: &'static str, detail: Option<String>) {
    p(&Step { id: id.into(), label: label.into(), status, detail });
}

pub struct Exported {
    pub dir: PathBuf,
    /// Things the user should know before running the export.
    pub notes: Vec<String>,
}

/// Image name for a team id.
pub fn image_name(id: &str) -> String {
    format!("sarvam-team-{id}")
}

/// File name of the image for `arch`, under `images/`.
pub fn image_file(id: &str, arch: Arch) -> String {
    format!("{id}-linux-{}.tar", arch.name())
}

/// Write team `id` from `home` (the Sarvam folder) into the empty or new folder
/// `out`. `exe` is the `sarvam-studio` binary to copy next to it. `linux` lists the
/// static Linux binaries to build images from; an architecture without one is skipped.
pub fn export(home: &Path, id: &str, exe: &Path, out: &Path, linux: &[(Arch, PathBuf)], progress: &dyn Fn(&Step)) -> Result<Exported, String> {
    let yaml = Store::new(home).load(id)?;
    let team = Team::load(&yaml).map_err(|p| p.iter().map(|p| p.to_string()).collect::<Vec<_>>().join("; "))?;
    check_links(&team)?;
    if out.exists() && std::fs::read_dir(out).map_err(|e| e.to_string())?.next().is_some() {
        return Err(format!("{} is not empty; pick a new folder", out.display()));
    }
    let mut notes = Vec::new();
    // Files that go into the images, as (path under /app, source).
    let mut app_files: Vec<(String, PathBuf)> = Vec::new();

    step(progress, "files", "Write team files", "running", None);
    let files = (|| -> Result<(), String> {
        std::fs::create_dir_all(out).map_err(|e| format!("can't create {}: {e}", out.display()))?;
        write(&out.join("team.yml"), &yaml)?;
        app_files.push(("team.yml".into(), out.join("team.yml")));
        std::fs::copy(exe, out.join(EXE)).map_err(|e| format!("can't copy {}: {e}", exe.display()))?;

        // Servers named in mcp.json (refs with neither `command` nor `url`).
        let wanted: BTreeSet<&str> = team.agents.iter().flat_map(|a| &a.mcp).filter(|r| r.command.is_none() && r.url.is_none()).map(|r| r.server.as_str()).collect();
        let mut stdio = team.agents.iter().flat_map(|a| &a.mcp).any(|r| r.command.is_some());
        if !wanted.is_empty() {
            let known: Map<String, Value> = std::fs::read_to_string(home.join("mcp.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok())
                .and_then(|v| v.get("mcpServers").and_then(|s| s.as_object().cloned()))
                .unwrap_or_default();
            let mut picked = Map::new();
            for name in wanted {
                match known.get(name) {
                    Some(v) => {
                        stdio |= v.get("command").is_some();
                        if v.get("env").and_then(|e| e.as_object()).is_some_and(|e| !e.is_empty()) {
                            notes.push(format!("mcp.json: server '{name}' has env values; they were copied as is and are inside the images. Keep these files private."));
                        }
                        picked.insert(name.to_string(), v.clone());
                    }
                    None => notes.push(format!("MCP server '{name}' is not in ~/.sarvam/mcp.json; add it to mcp.json in the export")),
                }
            }
            write(&out.join("mcp.json"), &serde_json::to_string_pretty(&json!({ "mcpServers": picked })).unwrap_or_default())?;
            app_files.push(("mcp.json".into(), out.join("mcp.json")));
        }
        if stdio {
            notes.push("This team starts MCP servers as programs (command). The images contain no other programs, so those servers only work with run.ps1 or run.sh. Use remote (url) MCP servers for containers.".into());
        }

        // Skills the agents name.
        let skills: BTreeSet<&str> = team.agents.iter().flat_map(|a| a.skills.iter().map(String::as_str)).collect();
        for s in skills {
            let from = home.join("skills").join(s);
            if !crate::team::valid_id(s) || !from.is_dir() {
                notes.push(format!("skill '{s}' was not found in ~/.sarvam/skills"));
                continue;
            }
            let to = out.join("skills").join(s);
            copy_dir(&from, &to)?;
            collect(&to, &format!("skills/{s}"), &mut app_files)?;
        }

        // Settings the team needs as environment variables.
        let mut env = vec!["# Settings for the server. No quotes. Edit this file, then run it again; no rebuild needed.".to_string(), "# Required".to_string(), "SARVAM_API_KEY=".to_string()];
        let tokens = secrets(&team);
        for t in &tokens {
            env.push(format!("{}=", token_env(t)));
        }
        env.extend(["# Optional: when set, every request except /ping needs `Authorization: Bearer <value>`".to_string(), "STUDIO_AUTH_TOKEN=".to_string()]);
        write(&out.join(".env.example"), &(env.join("\n") + "\n"))?;

        write(&out.join("run.ps1"), RUN_PS1)?;
        write(&out.join("run.sh"), RUN_SH)?;
        write(&out.join("run-container.ps1"), &run_container_ps1(&image_name(id), id))?;
        write(&out.join("run-container.sh"), &run_container_sh(&image_name(id), id))?;
        write(&out.join("README.md"), &readme(&team, &tokens, &image_name(id), id))?;
        Ok(())
    })();
    if let Err(e) = files {
        step(progress, "files", "Write team files", "failed", Some(e.clone()));
        return Err(e);
    }
    step(progress, "files", "Write team files", "done", None);

    // Container images, one per CPU type.
    std::fs::create_dir_all(out.join("images")).map_err(|e| e.to_string())?;
    let tag = format!("{}:latest", image_name(id));
    for arch in Arch::ALL {
        let sid = format!("image-{}", arch.name());
        let label = format!("Build image for linux/{}", arch.name());
        let Some((_, binary)) = linux.iter().find(|(a, _)| *a == arch) else {
            step(progress, &sid, &label, "skipped", Some("no Linux runtime for this CPU in this app".into()));
            notes.push(format!("No image for linux/{}: the Linux runtime is not bundled.", arch.name()));
            continue;
        };
        step(progress, &sid, &label, "running", None);
        let spec = image::Spec { tag: &tag, arch, binary, app_files: &app_files, port: PORT };
        match image::write(&spec, &out.join("images").join(image_file(id, arch))) {
            Ok(()) => step(progress, &sid, &label, "done", Some(format!("images/{}", image_file(id, arch)))),
            Err(e) => {
                step(progress, &sid, &label, "failed", Some(e.clone()));
                notes.push(format!("Image for linux/{} failed: {e}", arch.name()));
            }
        }
    }
    Ok(Exported { dir: out.to_path_buf(), notes })
}

/// An exported team calls linked teams over HTTP only, so each needs a URL.
pub fn check_links(team: &Team) -> Result<(), String> {
    match team.agents.iter().find(|a| a.kind == Kind::Team && a.link.as_ref().is_none_or(|l| l.url.is_none())) {
        Some(a) => Err(format!("Linked team '{}' needs a URL to export. Deploy or export that team, then set its URL.", a.name.as_deref().unwrap_or(&a.id))),
        None => Ok(()),
    }
}

/// Every `keychain:<name>` the team uses: MCP tokens and headers, and link tokens.
pub fn secrets(team: &Team) -> BTreeSet<&str> {
    let mut out = BTreeSet::new();
    for a in &team.agents {
        for r in &a.mcp {
            out.extend(r.token_name());
            out.extend(r.header_tokens().map(|(_, n)| n));
        }
        out.extend(a.link.as_ref().and_then(|l| l.token_name()));
    }
    out
}

fn write(path: &Path, text: &str) -> Result<(), String> {
    std::fs::write(path, text).map_err(|e| format!("can't write {}: {e}", path.display()))
}

fn copy_dir(from: &Path, to: &Path) -> Result<(), String> {
    std::fs::create_dir_all(to).map_err(|e| e.to_string())?;
    for entry in std::fs::read_dir(from).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        let target = to.join(entry.file_name());
        if kind.is_dir() {
            copy_dir(&entry.path(), &target)?;
        } else if kind.is_file() {
            std::fs::copy(entry.path(), &target).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

/// Every file under `dir` as `(<prefix>/<relative path>, source)`.
fn collect(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) -> Result<(), String> {
    for entry in std::fs::read_dir(dir).map_err(|e| e.to_string())? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        let kind = entry.file_type().map_err(|e| e.to_string())?;
        if kind.is_dir() {
            collect(&entry.path(), &name, out)?;
        } else if kind.is_file() {
            out.push((name, entry.path()));
        }
    }
    Ok(())
}

const RUN_PS1: &str = r#"# Loads .env, then starts the team on http://127.0.0.1:8080. Extra arguments go to `sarvam-studio run`.
$here = Split-Path -Parent $MyInvocation.MyCommand.Path
$envFile = Join-Path $here '.env'
if (Test-Path $envFile) {
    Get-Content $envFile | ForEach-Object {
        if ($_ -match '^\s*([^#=\s]+)\s*=\s*(.*?)\s*$') { [Environment]::SetEnvironmentVariable($Matches[1], $Matches[2].Trim('"')) }
    }
}
& (Join-Path $here 'sarvam-studio.exe') run --team (Join-Path $here 'team.yml') @args
"#;

const RUN_SH: &str = r#"#!/bin/sh
# Loads .env, then starts the team on http://127.0.0.1:8080. Extra arguments go to `sarvam-studio run`.
cd "$(dirname "$0")" || exit 1
if [ -f .env ]; then set -a; . ./.env; set +a; fi
exec ./sarvam-studio run --team team.yml "$@"
"#;

fn run_container_ps1(image: &str, id: &str) -> String {
    format!(
        r#"# Loads the image from images/ and runs it on http://127.0.0.1:8080. Settings come from .env, not from the image.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot
$cmd = Get-Command podman -ErrorAction SilentlyContinue
if (-not $cmd) {{ $cmd = Get-Command docker -ErrorAction SilentlyContinue }}
$engine = if ($cmd) {{ $cmd.Source }} elseif (Test-Path "$env:LOCALAPPDATA\Programs\Podman\podman.exe") {{ "$env:LOCALAPPDATA\Programs\Podman\podman.exe" }} else {{ throw 'Install Podman or Docker first.' }}
if (-not (Test-Path .env)) {{ throw 'Copy .env.example to .env and fill it in first.' }}
$arch = if ([System.Runtime.InteropServices.RuntimeInformation]::OSArchitecture -eq 'Arm64') {{ 'arm64' }} else {{ 'amd64' }}
& $engine load -i "images/{id}-linux-$arch.tar"
if ($LASTEXITCODE) {{ throw 'could not load the image' }}
& $engine run --rm -p 127.0.0.1:8080:8080 --env-file .env {image}:latest @args
"#
    )
}

fn run_container_sh(image: &str, id: &str) -> String {
    format!(
        r#"#!/bin/sh
# Loads the image from images/ and runs it on http://127.0.0.1:8080. Settings come from .env, not from the image.
cd "$(dirname "$0")" || exit 1
engine=$(command -v podman || command -v docker) || {{ echo "Install Podman or Docker first." >&2; exit 1; }}
[ -f .env ] || {{ echo "Copy .env.example to .env and fill it in first." >&2; exit 1; }}
case "$(uname -m)" in aarch64|arm64) arch=arm64 ;; *) arch=amd64 ;; esac
"$engine" load -i "images/{id}-linux-$arch.tar" || exit 1
exec "$engine" run --rm -p 127.0.0.1:8080:8080 --env-file .env {image}:latest "$@"
"#
    )
}

fn readme(team: &Team, tokens: &BTreeSet<&str>, image: &str, id: &str) -> String {
    let token_lines: String = tokens.iter().map(|t| format!("- `{}` (secret `{t}`)\n", token_env(t))).collect();
    let links: Vec<String> = team
        .agents
        .iter()
        .filter_map(|a| Some((a, a.link.as_ref()?)))
        .map(|(a, l)| format!("- {} (`{}`) at `{}/invocations`", a.name.as_deref().unwrap_or(&a.id), l.team, l.url.as_deref().unwrap_or_default().trim_end_matches('/')))
        .collect();
    let link_section = if links.is_empty() {
        String::new()
    } else {
        format!("\n## Linked teams\n\nThis team calls other teams over HTTP. Each must be running and reachable from here:\n\n{}\n\nTheir tokens, if any, are in `.env` as above.\n", links.join("\n"))
    };
    format!(
        r#"# {name}

A Sarvam Studio team, exported to run on any system.

| File | What it is |
| --- | --- |
| `team.yml` | The agents and threads. |
| `images/{id}-linux-amd64.tar` | Container image for normal servers, PCs and VMs (x86-64). |
| `images/{id}-linux-arm64.tar` | Container image for AgentCore Runtime and Arm servers. |
| `run-container.ps1`, `run-container.sh` | Load the image and run it (needs Podman or Docker). |
| `sarvam-studio`, `run.ps1`, `run.sh` | Run the team directly on this PC, with no container. |
| `mcp.json`, `skills/` | MCP servers and skills the team uses, if any. |
| `.env.example` | Copy to `.env` and fill in. This is where settings and secrets live. |

## Settings (`.env`)

1. Copy `.env.example` to `.env` and set `SARVAM_API_KEY`.
{token_lines}
Settings are read when the server starts. They are never inside the images.
To change one, edit `.env` and start again. You do not rebuild or re-export.
Re-export only when the team itself changes.
{link_section}
## Run as a container (any PC or server with Podman or Docker)

```
./run-container.ps1      # Windows
./run-container.sh       # Linux, macOS
```

By hand: `podman load -i images/{id}-linux-amd64.tar`, then
`podman run --rm -p 127.0.0.1:8080:8080 --env-file .env {image}:latest`.
To set one value without a file: add `-e SARVAM_API_KEY=...`. `docker` works the same way.

## Run on a normal server

Copy the folder (or just the amd64 image and `.env`) to the server, load the image, and run it with `-p 8080:8080`.
Put a reverse proxy with HTTPS in front, and set `STUDIO_AUTH_TOKEN` so only callers with the token can use it.

## AgentCore Runtime

AgentCore Runtime expects a linux/arm64 container that listens on `0.0.0.0:8080` and answers `POST /invocations` and `GET /ping`.
The arm64 image does that.

1. Load it on any machine with Podman or Docker: `podman load -i images/{id}-linux-arm64.tar`.
2. Tag and push it to your registry (for AWS, ECR): `podman tag {image}:latest <registry>/{image}:latest`, then `podman push <registry>/{image}:latest`.
   Tools like `skopeo` or `crane` can push the `.tar` directly, with no engine.
3. Create the runtime from that image. Set `SARVAM_API_KEY` and the other settings as environment variables of the runtime.

## Run on this PC without a container

`./run.ps1` or `./run.sh`. It listens on `127.0.0.1:8080`. Options after the script name: `--host`, `--port`, `--home`.
The `sarvam-studio` file here only runs on the OS and CPU that exported it.

## Call it

```
curl -X POST http://127.0.0.1:8080/invocations -H "content-type: application/json" -d '{{"prompt": "Hello"}}'
```

Response: `{{"answer": "..."}}`. For a chat, send `{{"messages": [{{"role": "user", "content": "Hi"}}, ...]}}`.
`POST /agui` streams the same run as AG-UI events (server-sent events). `GET /ping` is a health check.
If `STUDIO_AUTH_TOKEN` is set, send `Authorization: Bearer <value>` on every call except `/ping`.

If `mcp.json` contains secrets, they are inside the images. Keep these files private.
"#,
        name = team.name,
        token_lines = token_lines,
        link_section = link_section,
        image = image,
        id = id,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINKED: &str = "version: 1
name: Front
agents:
- id: lead
  kind: orchestrator
  model: m
  calls:
  - to: booking
  mcp:
  - server: crm
    url: https://crm.example/mcp
    headers:
      X-Api-Key: keychain:crm-x-api-key
- id: booking
  kind: team
  name: Booking
  link:
    team: booking
";

    #[test]
    fn links_need_a_url_and_their_secrets_go_in_env() {
        let t = Team::load(LINKED).unwrap();
        assert!(check_links(&t).unwrap_err().contains("Linked team 'Booking' needs a URL"));
        let t = Team::load(&LINKED.replace("    team: booking\n", "    team: booking\n    url: https://b.example\n    token: keychain:booking\n")).unwrap();
        assert!(check_links(&t).is_ok());
        assert_eq!(secrets(&t).into_iter().collect::<Vec<_>>(), vec!["booking", "crm-x-api-key"]);
        let r = readme(&t, &secrets(&t), "img", "front");
        assert!(r.contains("SARVAM_TOKEN_CRM_X_API_KEY") && r.contains("https://b.example/invocations"), "{r}");
    }
}
