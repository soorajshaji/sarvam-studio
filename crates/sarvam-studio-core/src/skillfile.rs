//! Saved skills: `<home>/skills/<id>/SKILL.md`. Create, read, edit and
//! delete them, and find the teams that use one.

use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::store::Store;
use crate::team::{valid_id, Team};

/// Largest instructions accepted.
pub const MAX_INSTRUCTIONS: usize = 100_000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SkillFile {
    pub id: String,
    pub description: String,
    pub instructions: String,
}

/// `<home>/skills`.
fn root(home: &Path) -> PathBuf {
    home.join("skills")
}

/// The folder of skill `id`, checked to be a real folder directly inside `skills/`.
fn existing_dir(home: &Path, id: &str) -> Result<PathBuf, String> {
    if !valid_id(id) {
        return Err(format!("'{id}' is not a skill name Studio can change"));
    }
    let dir = root(home).join(id);
    let meta = std::fs::symlink_metadata(&dir).map_err(|_| format!("there is no saved skill '{id}'"))?;
    if !meta.is_dir() {
        return Err(format!("the skill '{id}' is a link or a file, not a folder; change it by hand"));
    }
    let (real, base) = (dir.canonicalize().map_err(|e| e.to_string())?, root(home).canonicalize().map_err(|e| e.to_string())?);
    if real.parent() != Some(base.as_path()) {
        return Err(format!("the skill '{id}' is outside the skills folder"));
    }
    let file = dir.join("SKILL.md");
    if std::fs::symlink_metadata(&file).map(|m| !m.is_file()).unwrap_or(true) {
        return Err(format!("the skill '{id}' has no SKILL.md"));
    }
    Ok(dir)
}

fn check(description: &str, instructions: &str) -> Result<String, String> {
    let description = description.trim().replace(['\n', '\r'], " ");
    if description.is_empty() || instructions.trim().is_empty() {
        return Err("a skill needs a description and instructions".into());
    }
    if instructions.len() > MAX_INSTRUCTIONS {
        return Err(format!("instructions are longer than {} KB", MAX_INSTRUCTIONS / 1000));
    }
    Ok(description)
}

/// Split `SKILL.md` into its front matter lines and body.
fn split(text: &str) -> (Vec<&str>, &str) {
    let t = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = t.strip_prefix("---\n").or_else(|| t.strip_prefix("---\r\n")) else { return (Vec::new(), t) };
    let mut lines = Vec::new();
    let mut offset = 0;
    for line in rest.split_inclusive('\n') {
        offset += line.len();
        let l = line.trim_end_matches(['\n', '\r']);
        if l == "---" {
            return (lines, &rest[offset..]);
        }
        lines.push(l);
    }
    (Vec::new(), t)
}

/// The `name` and `description` in front matter lines.
fn meta(lines: &[&str]) -> (Option<String>, String) {
    let yaml = lines.join("\n");
    let v: serde_yaml_ng::Value = serde_yaml_ng::from_str(&yaml).unwrap_or(serde_yaml_ng::Value::Null);
    let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
    (s("name"), s("description").unwrap_or_default())
}

fn render(id: &str, keep: &[&str], description: &str, instructions: &str) -> String {
    let mut fm = vec![format!("name: {id}"), format!("description: {}", serde_json::to_string(description).unwrap_or_default())];
    fm.extend(keep.iter().map(|l| l.to_string()));
    format!("---\n{}\n---\n\n{}\n", fm.join("\n"), instructions.trim())
}

fn write_atomic(path: &Path, text: &str) -> Result<(), String> {
    let tmp = path.with_extension("md.tmp");
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

/// Write a new skill. Existing skills are not replaced.
pub fn create(home: &Path, name: &str, description: &str, instructions: &str) -> Result<SkillFile, String> {
    let id = name.trim().to_lowercase().replace(['_', ' '], "-");
    if !valid_id(&id) {
        return Err("skill names use a-z, 0-9 and -".into());
    }
    let description = check(description, instructions)?;
    let dir = root(home).join(&id);
    if std::fs::symlink_metadata(&dir).is_ok() {
        return Err(format!("a skill named '{id}' already exists"));
    }
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    std::fs::write(dir.join("SKILL.md"), render(&id, &[], &description, instructions)).map_err(|e| e.to_string())?;
    Ok(SkillFile { id, description, instructions: instructions.trim().to_string() })
}

pub fn read(home: &Path, id: &str) -> Result<SkillFile, String> {
    let dir = existing_dir(home, id)?;
    let text = std::fs::read_to_string(dir.join("SKILL.md")).map_err(|e| e.to_string())?;
    let (lines, body) = split(&text);
    let (name, description) = meta(&lines);
    if name.as_deref().is_some_and(|n| n != id) {
        return Err(format!("the skill in folder '{id}' is named '{}'; change it by hand", name.unwrap_or_default()));
    }
    Ok(SkillFile { id: id.to_string(), description, instructions: body.trim().to_string() })
}

/// Replace the description and instructions. Other front matter keys stay.
pub fn update(home: &Path, id: &str, description: &str, instructions: &str) -> Result<SkillFile, String> {
    read(home, id)?;
    let description = check(description, instructions)?;
    let file = existing_dir(home, id)?.join("SKILL.md");
    let text = std::fs::read_to_string(&file).map_err(|e| e.to_string())?;
    let (lines, _) = split(&text);
    // Keep keys other than name and description (and their indented continuation lines).
    let mut keep = Vec::new();
    let mut skipping = false;
    for l in lines {
        let top = !l.starts_with([' ', '\t']);
        if top {
            skipping = l.starts_with("name:") || l.starts_with("description:");
        }
        if !skipping {
            keep.push(l);
        }
    }
    write_atomic(&file, &render(id, &keep, &description, instructions))?;
    Ok(SkillFile { id: id.to_string(), description, instructions: instructions.trim().to_string() })
}

/// Names of the saved teams with an agent that uses skill `id`.
pub fn usage(store: &Store, id: &str) -> Vec<String> {
    store
        .list()
        .into_iter()
        .filter(|t| store.load(&t.id).ok().and_then(|y| Team::parse(&y).ok()).is_some_and(|team| team.agents.iter().any(|a| a.skills.iter().any(|s| s == id))))
        .map(|t| t.name)
        .collect()
}

/// Delete skill `id` and take it off every saved team. Returns the names of
/// the teams that changed. Deployed copies keep running until redeployed.
pub fn delete(home: &Path, store: &Store, id: &str) -> Result<Vec<String>, String> {
    let dir = existing_dir(home, id)?;
    let mut changed = Vec::new();
    for t in store.list() {
        let Some(mut team) = store.load(&t.id).ok().and_then(|y| Team::parse(&y).ok()) else { continue };
        let before = team.agents.iter().map(|a| a.skills.len()).sum::<usize>();
        for a in &mut team.agents {
            a.skills.retain(|s| s != id);
        }
        if team.agents.iter().map(|a| a.skills.len()).sum::<usize>() != before {
            store.save(&t.id, &team.to_yaml())?;
            changed.push(t.name);
        }
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("can't delete the skill '{id}': {e}"))?;
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_read_update_use_and_delete() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path();
        let s = create(home, "Refund Policy", "When refunds come up", "Refund within 30 days.").unwrap();
        assert_eq!(s.id, "refund-policy");
        assert!(create(home, "refund-policy", "x", "y").is_err(), "no overwrite");
        assert_eq!(read(home, "refund-policy").unwrap(), s);

        let file = home.join("skills/refund-policy/SKILL.md");
        let extra = std::fs::read_to_string(&file).unwrap().replacen("---\n\n", "license: MIT\n---\n\n", 1);
        std::fs::write(&file, extra).unwrap();
        let u = update(home, "refund-policy", "Refund \"rules\"\nnow", "Refund within 14 days.").unwrap();
        assert_eq!(u.description, "Refund \"rules\" now");
        let again = read(home, "refund-policy").unwrap();
        assert_eq!((again.description.as_str(), again.instructions.as_str()), ("Refund \"rules\" now", "Refund within 14 days."));
        assert!(std::fs::read_to_string(&file).unwrap().contains("license: MIT"));
        let found = sarvam_agent_kit::skills::discover(&home.join("skills"), &[], &[]);
        assert_eq!(found[0].id, "refund-policy");
        assert_eq!(found[0].description, "Refund \"rules\" now");

        let store = Store::new(home);
        let team = "version: 1\nname: Desk\nagents:\n- id: lead\n  kind: orchestrator\n  model: m\n  skills:\n  - refund-policy\n  - other\n";
        store.save("desk", team).unwrap();
        store.save("solo", "version: 1\nname: Solo\nagents:\n- id: lead\n  kind: orchestrator\n  model: m\n").unwrap();
        assert_eq!(usage(&store, "refund-policy"), vec!["Desk"]);
        assert_eq!(delete(home, &store, "refund-policy").unwrap(), vec!["Desk"]);
        assert!(!home.join("skills/refund-policy").exists());
        assert_eq!(Team::parse(&store.load("desk").unwrap()).unwrap().agents[0].skills, vec!["other"]);
        assert!(read(home, "refund-policy").is_err());
    }

    #[test]
    fn only_real_skill_folders_change() {
        let d = tempfile::tempdir().unwrap();
        let home = d.path();
        std::fs::create_dir_all(home.join("skills")).unwrap();
        std::fs::create_dir_all(home.join("outside")).unwrap();
        std::fs::write(home.join("outside/SKILL.md"), "---\nname: outside\ndescription: x\n---\nx").unwrap();
        for id in ["../outside", "..", "", "A", "a/b"] {
            assert!(read(home, id).is_err(), "{id}");
            assert!(delete(home, &Store::new(home), id).is_err(), "{id}");
        }
        assert!(home.join("outside/SKILL.md").exists());
        std::fs::create_dir_all(home.join("skills/misnamed")).unwrap();
        std::fs::write(home.join("skills/misnamed/SKILL.md"), "---\nname: other\ndescription: x\n---\nx").unwrap();
        assert!(read(home, "misnamed").unwrap_err().contains("named 'other'"));
        assert!(update(home, "misnamed", "d", "i").is_err());
    }
}
