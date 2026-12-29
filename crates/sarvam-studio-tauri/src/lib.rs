//! Sarvam Studio's Tauri commands, shared by any app that embeds Studio and the
//! standalone Sarvam Studio app. Register with `.manage(StudioHost::new(..))`
//! and every `studio_*` command in `generate_handler!`.

use std::collections::BTreeMap;
use std::path::PathBuf;

use sarvam_agent_kit::keyring::{resolve_key, KeyringStore, SecretStore};
use sarvam_agent_kit::mcp::config;
use sarvam_agent_kit::skills::{self, SkillInfo};
use sarvam_sdk::SarvamClient;
use serde::Serialize;
use sarvam_studio_core::skillfile::{self, SkillFile};
use sarvam_studio_core::store::{self, Store, TeamSummary};
use sarvam_studio_core::{Agent, Kind, Problem, Team};
use tauri::State;

type R<T> = Result<T, String>;

pub struct StudioHost {
    home: PathBuf,
    store: Store,
}

impl StudioHost {
    /// `sarvam_home` is `~/.sarvam`.
    pub fn new(sarvam_home: PathBuf) -> Self {
        StudioHost { store: Store::new(&sarvam_home), home: sarvam_home }
    }

    fn api_key(&self) -> Option<String> {
        resolve_key(&KeyringStore::default(), std::env::var(sarvam_sdk::client::API_KEY_ENV).ok()).0
    }

    fn client(&self) -> R<SarvamClient> {
        let key = self.api_key().ok_or("Add your Sarvam API key first.")?;
        SarvamClient::builder().api_key(key).build().map_err(|e| e.to_string())
    }

    fn known_servers(&self) -> BTreeMap<String, config::ServerConfig> {
        std::fs::read_to_string(self.home.join("mcp.json"))
            .ok()
            .and_then(|t| config::parse_config(&t).ok())
            .map(|c| c.mcp_servers)
            .unwrap_or_default()
    }

    fn skills(&self) -> Vec<SkillInfo> {
        skills::discover(&self.home.join("skills"), &[], &[])
    }

}

pub(crate) fn server_exe() -> R<PathBuf> {
    let name = if cfg!(windows) { "sarvam-studio.exe" } else { "sarvam-studio" };
    let p = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name(name);
    if p.is_file() { Ok(p) } else { Err(format!("{} is missing; reinstall the app", p.display())) }
}

pub(crate) fn problems_text(p: &[Problem]) -> String {
    p.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n")
}

/// The `studio_*` commands, for `generate_handler!`.
pub mod commands {
use super::*;

#[tauri::command]
pub fn studio_list(host: State<'_, StudioHost>) -> Vec<TeamSummary> {
    host.store.list()
}

#[tauri::command]
pub fn studio_load(host: State<'_, StudioHost>, id: String) -> R<String> {
    host.store.load(&id)
}

#[tauri::command]
pub fn studio_save(host: State<'_, StudioHost>, id: String, yaml: String) -> R<Vec<Problem>> {
    host.store.save(&id, &yaml)
}

#[tauri::command]
pub fn studio_create(host: State<'_, StudioHost>, name: String) -> R<String> {
    let name = name.trim();
    let name = if name.is_empty() { "New team" } else { name };
    let id = host.store.new_id(name);
    let team = Team {
        version: sarvam_studio_core::team::VERSION,
        name: name.to_string(),
        description: None,
        chat: None,
        agents: vec![Agent {
            id: "lead".into(),
            kind: Kind::Orchestrator,
            name: None,
            model: "sarvam-105b".into(),
            prompt: "Understand what the user needs, hand parts of the work to your agents, and reply briefly.".into(),
            calls: vec![],
            mcp: vec![],
            skills: vec![],
            link: None,
            at: Some([0, 0]),
        }],
    };
    host.store.save(&id, &team.to_yaml())?;
    Ok(id)
}

#[tauri::command]
pub fn studio_delete(host: State<'_, StudioHost>, id: String) -> R<()> {
    host.store.delete(&id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SkillView {
    id: String,
    name: String,
    description: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Resources {
    mcp_servers: Vec<String>,
    skills: Vec<SkillView>,
    models: Vec<String>,
}

#[tauri::command]
pub async fn studio_resources(host: State<'_, StudioHost>) -> R<Resources> {
    let models = match host.client() {
        Ok(c) => c.list_models().await.map(|m| m.into_iter().filter(|m| m.is_chat() && m.supports_tools).map(|m| m.id).collect()).unwrap_or_default(),
        Err(_) => Vec::new(),
    };
    Ok(Resources {
        mcp_servers: host.known_servers().into_keys().collect(),
        skills: host.skills().into_iter().filter(|s| s.enabled).map(|s| SkillView { id: s.id, name: s.name, description: s.description }).collect(),
        models,
    })
}

pub(crate) fn check_token_name(name: &str) -> R<()> {
    if sarvam_studio_core::team::valid_id(name) { Ok(()) } else { Err("token names use a-z, 0-9, _ or -".into()) }
}

#[tauri::command]
pub fn studio_set_token(name: String, value: String) -> R<()> {
    check_token_name(&name)?;
    sarvam_studio_core::mcp::set_token(&name, value.trim())
}

#[tauri::command]
pub fn studio_has_token(name: String) -> R<bool> {
    check_token_name(&name)?;
    Ok(KeyringStore::named(sarvam_studio_core::mcp::TOKEN_SERVICE, &name).get().map_err(|e| e.to_string())?.is_some())
}

#[tauri::command]
pub fn studio_has_api_key(host: State<'_, StudioHost>) -> bool {
    host.api_key().is_some()
}

/// Check the key against the API, then keep it in the keychain (shared with every app on sarvam-sdk).
#[tauri::command]
pub async fn studio_set_api_key(key: String) -> R<()> {
    let client = SarvamClient::builder().api_key(key.trim()).max_retries(0).build().map_err(|e| e.to_string())?;
    client.list_models().await.map_err(|e| format!("Sarvam didn't accept the key: {e}"))?;
    KeyringStore::default().set(key.trim()).map_err(|e| e.to_string())
}

/// Write `~/.sarvam/skills/<name>/SKILL.md`. Existing skills are not replaced.
#[tauri::command]
pub fn studio_create_skill(host: State<'_, StudioHost>, name: String, description: String, instructions: String) -> R<SkillView> {
    let s = skillfile::create(&host.home, &name, &description, &instructions)?;
    Ok(SkillView { id: s.id.clone(), name: s.id, description: s.description })
}

#[tauri::command]
pub fn studio_get_skill(host: State<'_, StudioHost>, id: String) -> R<SkillFile> {
    skillfile::read(&host.home, &id)
}

#[tauri::command]
pub fn studio_update_skill(host: State<'_, StudioHost>, id: String, description: String, instructions: String) -> R<SkillView> {
    let s = skillfile::update(&host.home, &id, &description, &instructions)?;
    Ok(SkillView { id: s.id.clone(), name: s.id, description: s.description })
}

/// Names of the saved teams that use skill `id`.
#[tauri::command]
pub fn studio_skill_usage(host: State<'_, StudioHost>, id: String) -> Vec<String> {
    skillfile::usage(&host.store, &id)
}

/// Delete skill `id` from disk and from every saved team. Returns the teams that changed.
#[tauri::command]
pub fn studio_delete_skill(host: State<'_, StudioHost>, id: String) -> R<Vec<String>> {
    skillfile::delete(&host.home, &host.store, &id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Deployed {
    id: String,
    url: String,
    /// Linked teams deployed along with this one (their ids).
    #[serde(skip_serializing_if = "Vec::is_empty")]
    linked: Vec<String>,
}

/// Deploy the team and the teams it links to without a URL.
#[tauri::command]
pub async fn studio_deploy(host: State<'_, StudioHost>, id: String) -> R<Deployed> {
    let (key, linked) = host.store.deploy_with_links(&id).map_err(|p| problems_text(&p))?;
    let port = store::ensure_server(&host.store, &server_exe()?, &host.home, host.api_key().as_deref()).await?;
    Ok(Deployed { url: store::team_url(port, &id, &key), id, linked })
}

#[derive(Serialize)]
pub struct Exported {
    path: String,
    notes: Vec<String>,
}

/// Static Linux runtimes bundled with the app (or in `$SARVAM_LINUX_DIR`), one per CPU type.
fn linux_bins(app: &tauri::AppHandle) -> Vec<(sarvam_studio_core::image::Arch, PathBuf)> {
    use tauri::Manager;
    let mut dirs: Vec<PathBuf> = std::env::var_os("SARVAM_LINUX_DIR").map(PathBuf::from).into_iter().collect();
    if let Ok(r) = app.path().resource_dir() {
        dirs.push(r.join("linux"));
    }
    if let Some(p) = std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.join("linux"))) {
        dirs.push(p);
    }
    sarvam_studio_core::image::Arch::ALL
        .iter()
        .filter_map(|a| dirs.iter().map(|d| d.join(format!("sarvam-studio-linux-{}", a.name()))).find(|p| p.is_file()).map(|p| (*a, p)))
        .collect()
}

/// Ask for a folder, then write the team to `<folder>/<id>` (or `<id>-2`, ...): the team files and a
/// container image per CPU type. Progress goes out as `studio-export-step` events. Returns nothing
/// when the picker is cancelled.
#[tauri::command]
pub async fn studio_export_runnable(host: State<'_, StudioHost>, app: tauri::AppHandle, id: String) -> R<Option<Exported>> {
    use tauri::Emitter;
    use tauri_plugin_dialog::DialogExt;
    // Fail on a broken team before asking where to put it.
    let team = sarvam_studio_core::team::Team::load(&host.store.load(&id)?).map_err(|p| problems_text(&p))?;
    sarvam_studio_core::export::check_links(&team)?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().set_title("Export into which folder?").pick_folder(move |f| {
        let _ = tx.send(f);
    });
    let Some(root) = rx.await.ok().flatten().and_then(|f| f.into_path().ok()) else { return Ok(None) };
    let out = (1..100)
        .map(|n| root.join(if n == 1 { id.clone() } else { format!("{id}-{n}") }))
        .find(|p| !p.exists())
        .ok_or("too many exports of this team in that folder; pick another")?;
    let (home, exe, linux) = (host.home.clone(), server_exe()?, linux_bins(&app));
    let done = tauri::async_runtime::spawn_blocking(move || {
        sarvam_studio_core::export::export(&home, &id, &exe, &out, &linux, &|s| {
            let _ = app.emit("studio-export-step", s);
        })
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(Some(Exported { path: done.dir.display().to_string(), notes: done.notes }))
}

#[tauri::command]
pub fn studio_undeploy(host: State<'_, StudioHost>, id: String) -> R<()> {
    host.store.undeploy(&id)
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    running: bool,
    port: Option<u16>,
    deployed: Vec<Deployed>,
}

#[tauri::command]
pub async fn studio_status(host: State<'_, StudioHost>) -> R<Status> {
    let port = match host.store.read_server() {
        Some(s) if store::alive(s.port).await => Some(s.port),
        _ => None,
    };
    let deployed = host
        .store
        .deployed_ids()
        .into_iter()
        .filter_map(|id| {
            let (_, key) = host.store.deployed(&id)?;
            Some(Deployed { url: port.map(|p| store::team_url(p, &id, &key)).unwrap_or_default(), id, linked: vec![] })
        })
        .collect();
    Ok(Status { running: port.is_some(), port, deployed })
}

/// Open a deployed team's page in the default browser.
#[tauri::command]
pub fn studio_open_url(url: String) -> R<()> {
    let safe = url.starts_with("http://127.0.0.1:") && url.chars().all(|c| c.is_ascii_alphanumeric() || ":/.-_".contains(c));
    if !safe {
        return Err("only local Studio links can be opened".into());
    }
    let mut cmd = if cfg!(windows) {
        std::process::Command::new("explorer")
    } else if cfg!(target_os = "macos") {
        std::process::Command::new("open")
    } else {
        std::process::Command::new("xdg-open")
    };
    cmd.arg(&url).spawn().map(|_| ()).map_err(|e| e.to_string())
}

/// Copy a `.yml` file in as a new team. Returns its id.
#[tauri::command]
pub async fn studio_import(host: State<'_, StudioHost>, app: tauri::AppHandle) -> R<Option<String>> {
    use tauri_plugin_dialog::DialogExt;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().add_filter("Team", &["yml", "yaml"]).pick_file(move |f| {
        let _ = tx.send(f);
    });
    let Some(path) = rx.await.ok().flatten().and_then(|f| f.into_path().ok()) else { return Ok(None) };
    if std::fs::metadata(&path).map_err(|e| e.to_string())?.len() > sarvam_studio_core::team::MAX_BYTES as u64 {
        return Err("team file is larger than 1 MB".into());
    }
    let yaml = std::fs::read_to_string(&path).map_err(|e| e.to_string())?;
    let team = Team::parse(&yaml).map_err(|p| p.to_string())?;
    let id = host.store.new_id(&team.name);
    host.store.save(&id, &yaml)?;
    Ok(Some(id))
}

#[tauri::command]
pub async fn studio_export(host: State<'_, StudioHost>, app: tauri::AppHandle, id: String) -> R<bool> {
    use tauri_plugin_dialog::DialogExt;
    let yaml = host.store.load(&id)?;
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.dialog().file().add_filter("Team", &["yml"]).set_file_name(format!("{id}.yml")).save_file(move |f| {
        let _ = tx.send(f);
    });
    let Some(path) = rx.await.ok().flatten().and_then(|f| f.into_path().ok()) else { return Ok(false) };
    std::fs::write(path, yaml).map_err(|e| e.to_string())?;
    Ok(true)
}
}
