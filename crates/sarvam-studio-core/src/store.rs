//! Files under `~/.sarvam/studio`: saved teams, deployed teams and the
//! running server's port. Shared by both apps and the server.

use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};

use std::collections::HashSet;

use crate::team::{valid_id, Kind, Problem, Team};

#[derive(Debug, Clone)]
pub struct Store {
    root: PathBuf,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TeamSummary {
    pub id: String,
    pub name: String,
    pub deployed: bool,
}

/// The running server, written by it at start.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerFile {
    pub pid: u32,
    pub port: u16,
}

fn check_id(id: &str) -> Result<(), String> {
    if valid_id(id) { Ok(()) } else { Err(format!("'{id}' is not a valid team id")) }
}

fn io(e: std::io::Error) -> String {
    e.to_string()
}

impl Store {
    /// `sarvam_home` is `~/.sarvam`.
    pub fn new(sarvam_home: &Path) -> Self {
        Store { root: sarvam_home.join("studio") }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }
    fn teams(&self) -> PathBuf {
        self.root.join("teams")
    }
    pub fn deployed_dir(&self) -> PathBuf {
        self.root.join("deployed")
    }
    pub fn server_file(&self) -> PathBuf {
        self.root.join("server.json")
    }
    fn team_path(&self, id: &str) -> PathBuf {
        self.teams().join(format!("{id}.yml"))
    }

    pub fn list(&self) -> Vec<TeamSummary> {
        let mut out: Vec<TeamSummary> = std::fs::read_dir(self.teams())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                let id = p.file_stem()?.to_str()?.to_string();
                (p.extension()? == "yml" && valid_id(&id)).then_some(())?;
                let name = std::fs::read_to_string(&p).ok().and_then(|t| Team::parse(&t).ok()).map_or_else(|| id.clone(), |t| t.name);
                let deployed = self.deployed_dir().join(format!("{id}.yml")).is_file();
                Some(TeamSummary { id, name, deployed })
            })
            .collect();
        out.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        out
    }

    pub fn load(&self, id: &str) -> Result<String, String> {
        check_id(id)?;
        std::fs::read_to_string(self.team_path(id)).map_err(|e| format!("can't read team '{id}': {e}"))
    }

    /// Save a draft. It must be valid YAML; the team rules are reported but
    /// don't stop the save.
    pub fn save(&self, id: &str, yaml: &str) -> Result<Vec<Problem>, String> {
        check_id(id)?;
        let mut problems = match Team::load(yaml) {
            Ok(_) => Vec::new(),
            Err(p) if p.len() == 1 && Team::parse(yaml).is_err() => return Err(p[0].to_string()),
            Err(p) => p,
        };
        if let Ok(t) = Team::parse(yaml) {
            problems.extend(self.link_problems(id, &t));
        }
        std::fs::create_dir_all(self.teams()).map_err(io)?;
        write_atomic(&self.team_path(id), yaml)?;
        Ok(problems)
    }

    pub fn delete(&self, id: &str) -> Result<(), String> {
        check_id(id)?;
        self.undeploy(id)?;
        match std::fs::remove_file(self.team_path(id)) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }

    /// A free id based on `name`.
    pub fn new_id(&self, name: &str) -> String {
        let mut base: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        base = base.split('-').filter(|s| !s.is_empty()).collect::<Vec<_>>().join("-");
        base.truncate(32);
        if base.is_empty() {
            base = "team".into();
        }
        let mut id = base.clone();
        let mut n = 2;
        while self.team_path(&id).exists() {
            id = format!("{base}-{n}");
            n += 1;
        }
        id
    }

    /// Problems with the teams `team` (saved as `id`) links to: a link to
    /// itself, a missing project, or local links that lead back to it.
    pub fn link_problems(&self, id: &str, team: &Team) -> Vec<Problem> {
        let mut out = Vec::new();
        for a in team.agents.iter().filter(|a| a.kind == Kind::Team) {
            let Some(l) = &a.link else { continue };
            if !valid_id(&l.team) {
                continue;
            }
            if l.team == id {
                out.push(Problem { message: format!("linked team '{}' links to this team itself", a.id), line: None });
            } else if l.url.is_none() && !self.team_path(&l.team).is_file() {
                out.push(Problem { message: format!("linked team '{}': the project '{}' doesn't exist", a.id, l.team), line: None });
            } else if l.url.is_none() && self.reaches(&l.team, id) {
                out.push(Problem { message: format!("linked team '{}' leads back to this team; linked teams can't form a loop", a.id), line: None });
            }
        }
        out
    }

    /// Whether the draft `from` reaches `target` through links without a URL.
    fn reaches(&self, from: &str, target: &str) -> bool {
        let mut seen = HashSet::new();
        let mut todo = vec![from.to_string()];
        while let Some(cur) = todo.pop() {
            if cur == target {
                return true;
            }
            if !seen.insert(cur.clone()) {
                continue;
            }
            if let Some(t) = self.load(&cur).ok().and_then(|y| Team::parse(&y).ok()) {
                todo.extend(t.local_links().into_iter().map(str::to_string));
            }
        }
        false
    }

    /// Deploy `id` and every team it links to without a URL (and so on).
    /// Returns its key and the ids of the linked teams deployed with it.
    pub fn deploy_with_links(&self, id: &str) -> Result<(String, Vec<String>), Vec<Problem>> {
        let key = self.deploy(id)?;
        let mut done = vec![id.to_string()];
        let mut todo: Vec<String> = self.links_of(id);
        let mut linked = Vec::new();
        while let Some(next) = todo.pop() {
            if done.contains(&next) {
                continue;
            }
            let name = self.load(&next).ok().and_then(|y| Team::parse(&y).ok()).map_or_else(|| next.clone(), |t| t.name);
            self.deploy(&next).map_err(|ps| ps.into_iter().map(|p| Problem { message: format!("linked team \"{name}\": {}", p.message), line: None }).collect::<Vec<_>>())?;
            todo.extend(self.links_of(&next));
            done.push(next.clone());
            linked.push(next);
        }
        Ok((key, linked))
    }

    fn links_of(&self, id: &str) -> Vec<String> {
        self.load(id).ok().and_then(|y| Team::parse(&y).ok()).map(|t| t.local_links().into_iter().map(str::to_string).collect()).unwrap_or_default()
    }

    /// Copy a valid team to `deployed/` and return its access key.
    pub fn deploy(&self, id: &str) -> Result<String, Vec<Problem>> {
        let p = |m: String| vec![Problem { message: m, line: None }];
        let yaml = self.load(id).map_err(p)?;
        let team = Team::load(&yaml)?;
        let links = self.link_problems(id, &team);
        if !links.is_empty() {
            return Err(links);
        }
        let dir = self.deployed_dir();
        std::fs::create_dir_all(&dir).map_err(|e| p(e.to_string()))?;
        let key_path = dir.join(format!("{id}.key"));
        let key = match std::fs::read_to_string(&key_path) {
            Ok(k) if k.trim().len() == 64 => k.trim().to_string(),
            _ => {
                let k = format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple());
                write_atomic(&key_path, &k).map_err(p)?;
                k
            }
        };
        write_atomic(&dir.join(format!("{id}.yml")), &yaml).map_err(p)?;
        Ok(key)
    }

    pub fn undeploy(&self, id: &str) -> Result<(), String> {
        check_id(id)?;
        for ext in ["yml", "key"] {
            match std::fs::remove_file(self.deployed_dir().join(format!("{id}.{ext}"))) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(e.to_string()),
            }
        }
        Ok(())
    }

    /// A deployed team and its key.
    pub fn deployed(&self, id: &str) -> Option<(Team, String)> {
        if !valid_id(id) {
            return None;
        }
        let dir = self.deployed_dir();
        let key = std::fs::read_to_string(dir.join(format!("{id}.key"))).ok()?.trim().to_string();
        let team = Team::load(&std::fs::read_to_string(dir.join(format!("{id}.yml"))).ok()?).ok()?;
        Some((team, key))
    }

    pub fn deployed_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = std::fs::read_dir(self.deployed_dir())
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| {
                let p = e.path();
                (p.extension()? == "yml").then(|| p.file_stem()?.to_str().map(str::to_string))?
            })
            .filter(|id| valid_id(id))
            .collect();
        ids.sort();
        ids
    }

    pub fn read_server(&self) -> Option<ServerFile> {
        serde_json::from_str(&std::fs::read_to_string(self.server_file()).ok()?).ok()
    }

    pub fn write_server(&self, s: ServerFile) -> Result<(), String> {
        std::fs::create_dir_all(&self.root).map_err(io)?;
        write_atomic(&self.server_file(), &serde_json::to_string(&s).unwrap_or_default())
    }
}

pub fn team_url(port: u16, id: &str, key: &str) -> String {
    format!("http://127.0.0.1:{port}/a/{id}/{key}/")
}

fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, text).map_err(io)?;
    std::fs::rename(&tmp, path).map_err(io)
}

/// Whether a Studio server answers on `port`.
pub async fn alive(port: u16) -> bool {
    running_version(port).await.is_some()
}

/// Whether a Studio server of this exact version answers on `port`. An older
/// or newer server (from another install) is not reused.
pub async fn current(port: u16) -> bool {
    running_version(port).await.as_deref() == Some(crate::VERSION)
}

/// The version a Studio server on `port` reports, or `""` for servers from
/// before versions were reported. `None` when nothing answers.
pub async fn running_version(port: u16) -> Option<String> {
    let url = format!("http://127.0.0.1:{port}/health");
    let client = reqwest::Client::builder().timeout(Duration::from_secs(2)).build().ok()?;
    let resp = client.get(url).send().await.ok().filter(|r| r.status().is_success())?;
    let v: serde_json::Value = resp.json().await.unwrap_or_default();
    Some(v["version"].as_str().unwrap_or_default().to_string())
}

/// The running server's port, starting `exe serve` if no server of this
/// version answers. A server of another version keeps running until the new
/// one takes over `server.json`, then exits by itself. The server outlives the caller.
pub async fn ensure_server(store: &Store, exe: &Path, sarvam_home: &Path, api_key: Option<&str>) -> Result<u16, String> {
    match store.read_server() {
        Some(s) if current(s.port).await => return Ok(s.port),
        Some(s) if alive(s.port).await => {}
        _ => {
            let _ = std::fs::remove_file(store.server_file());
        }
    }
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("serve").arg("--home").arg(sarvam_home).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    if let Some(k) = api_key {
        cmd.env(sarvam_sdk::client::API_KEY_ENV, k);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW
        cmd.creation_flags(0x0000_0008 | 0x0000_0200 | 0x0800_0000);
    }
    cmd.spawn().map_err(|e| format!("can't start {}: {e}", exe.display()))?;
    for _ in 0..100 {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if let Some(s) = store.read_server() {
            if current(s.port).await {
                return Ok(s.port);
            }
        }
    }
    Err(format!("the Studio server ({}) did not start", exe.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TEAM: &str = "version: 1\nname: Solo\nagents:\n- id: lead\n  kind: orchestrator\n  model: sarvam-105b\n";

    #[test]
    fn save_list_deploy_undeploy() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::new(d.path());
        assert_eq!(s.new_id("My Team!"), "my-team");
        assert!(s.save("../x", TEAM).is_err());
        assert!(s.save("solo", "agents: [").is_err(), "bad YAML is not saved");
        assert!(s.save("solo", TEAM).unwrap().is_empty());
        let draft = TEAM.replace("orchestrator", "agent");
        assert!(!s.save("draft", &draft).unwrap().is_empty(), "drafts that break rules still save");
        assert_eq!(s.new_id("solo"), "solo-2");

        assert!(s.deploy("draft").is_err());
        let key = s.deploy("solo").unwrap();
        assert_eq!(key.len(), 64);
        assert_eq!(s.deploy("solo").unwrap(), key, "redeploy keeps the link");
        assert_eq!(s.deployed_ids(), vec!["solo"]);
        assert_eq!(s.deployed("solo").unwrap().1, key);
        assert!(s.list().iter().any(|t| t.id == "solo" && t.deployed && t.name == "Solo"));
        s.undeploy("solo").unwrap();
        assert!(s.deployed("solo").is_none());
    }

    fn linking(name: &str, to: &str, url: bool) -> String {
        let url = if url { "\n    url: https://x.example" } else { "" };
        format!("version: 1\nname: {name}\nagents:\n- id: lead\n  kind: orchestrator\n  model: m\n  calls:\n  - to: other\n- id: other\n  kind: team\n  link:\n    team: {to}{url}\n")
    }

    #[test]
    fn links_are_checked_and_deployed_together() {
        let d = tempfile::tempdir().unwrap();
        let s = Store::new(d.path());
        let msgs = |p: Vec<Problem>| p.into_iter().map(|p| p.message).collect::<Vec<_>>().join("\n");
        assert!(msgs(s.save("a", &linking("A", "ghost", false)).unwrap()).contains("doesn't exist"));
        assert!(s.save("a", &linking("A", "ghost", true)).unwrap().is_empty(), "a link with a URL needs no local project");
        assert!(msgs(s.save("a", &linking("A", "a", false)).unwrap()).contains("itself"));

        assert!(s.save("c", TEAM).unwrap().is_empty());
        assert!(s.save("b", &linking("B", "c", false)).unwrap().is_empty());
        assert!(s.save("a", &linking("A", "b", false)).unwrap().is_empty());
        let (_, linked) = s.deploy_with_links("a").unwrap();
        assert_eq!(linked, vec!["b", "c"]);
        assert!(s.deployed("c").is_some());

        // c -> a closes the loop a -> b -> c -> a.
        assert!(msgs(s.save("c", &linking("C", "a", false)).unwrap()).contains("leads back"));
        assert!(s.deploy("c").is_err());
    }
}
