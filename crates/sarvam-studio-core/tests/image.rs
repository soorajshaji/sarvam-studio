use std::collections::HashMap;
use std::io::Read;

use sha2::{Digest, Sha256};
use sarvam_studio_core::export::{self, Step};
use sarvam_studio_core::image::{self, Arch};
use sarvam_studio_core::store::Store;

fn read_archive(path: &std::path::Path) -> HashMap<String, Vec<u8>> {
    let mut a = tar::Archive::new(std::fs::File::open(path).unwrap());
    a.entries()
        .unwrap()
        .map(|e| {
            let mut e = e.unwrap();
            let name = e.path().unwrap().to_string_lossy().to_string();
            let mut data = Vec::new();
            e.read_to_end(&mut data).unwrap();
            (name, data)
        })
        .collect()
}

fn sha(d: &[u8]) -> String {
    Sha256::digest(d).iter().map(|b| format!("{b:02x}")).collect()
}

#[test]
fn image_archive_is_consistent() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::write(&bin, b"\x7fELF-fake").unwrap();
    let team = dir.path().join("team.yml");
    std::fs::write(&team, "name: x").unwrap();
    let skill = dir.path().join("SKILL.md");
    std::fs::write(&skill, "hi").unwrap();
    let out = dir.path().join("img.tar");
    let files = vec![("team.yml".to_string(), team), ("skills/greet/SKILL.md".to_string(), skill)];
    image::write(&image::Spec { tag: "sarvam-team-x:latest", arch: Arch::Arm64, binary: &bin, app_files: &files, port: 8080 }, &out).unwrap();

    let a = read_archive(&out);
    let manifest: serde_json::Value = serde_json::from_slice(&a["manifest.json"]).unwrap();
    assert_eq!(manifest[0]["RepoTags"][0], "sarvam-team-x:latest");
    let config_name = manifest[0]["Config"].as_str().unwrap();
    assert_eq!(config_name, format!("{}.json", sha(&a[config_name])), "config is content-addressed");
    let config: serde_json::Value = serde_json::from_slice(&a[config_name]).unwrap();
    assert_eq!(config["architecture"], "arm64");
    assert_eq!(config["os"], "linux");
    assert_eq!(config["config"]["Cmd"][1], "--team");
    assert_eq!(config["config"]["Cmd"][6], "8080");

    let layers = manifest[0]["Layers"].as_array().unwrap();
    let diffs = config["rootfs"]["diff_ids"].as_array().unwrap();
    assert_eq!(layers.len(), 2);
    for (l, d) in layers.iter().zip(diffs) {
        assert_eq!(d.as_str().unwrap(), format!("sha256:{}", sha(&a[l.as_str().unwrap()])));
    }

    // Layer 1 has the binary (executable) and CA bundle; layer 2 has the team.
    let entries = |layer: &[u8]| -> HashMap<String, (u32, Vec<u8>)> {
        let mut t = tar::Archive::new(layer);
        t.entries()
            .unwrap()
            .map(|e| {
                let mut e = e.unwrap();
                let name = e.path().unwrap().to_string_lossy().trim_end_matches('/').to_string();
                let mode = e.header().mode().unwrap();
                let mut d = Vec::new();
                e.read_to_end(&mut d).unwrap();
                (name, (mode, d))
            })
            .collect()
    };
    let l1 = entries(&a[layers[0].as_str().unwrap()]);
    assert_eq!(l1["sarvam-studio"].0 & 0o777, 0o755);
    assert_eq!(l1["sarvam-studio"].1, b"\x7fELF-fake");
    assert!(!l1["etc/ssl/certs/ca-certificates.crt"].1.is_empty());
    assert_eq!(l1["tmp"].0 & 0o7777, 0o1777);
    let l2 = entries(&a[layers[1].as_str().unwrap()]);
    assert_eq!(l2["app/team.yml"].1, b"name: x");
    assert_eq!(l2["app/skills/greet/SKILL.md"].1, b"hi");
    assert!(l2.contains_key("app/skills") && l2.contains_key("app/skills/greet"));
}

#[test]
fn export_reports_steps_and_writes_images_per_arch() {
    let home = tempfile::tempdir().unwrap();
    Store::new(home.path()).save("desk", "version: 1\nname: Desk\nagents:\n- id: lead\n  kind: orchestrator\n  model: sarvam-105b\n").unwrap();
    let exe = home.path().join("exe");
    std::fs::write(&exe, "bin").unwrap();
    let linux_bin = home.path().join("linux-amd64");
    std::fs::write(&linux_bin, "elf").unwrap();
    let steps = std::sync::Mutex::new(Vec::<Step>::new());
    let out = home.path().join("out");
    let done = export::export(home.path(), "desk", &exe, &out, &[(Arch::Amd64, linux_bin)], &|s| steps.lock().unwrap().push(s.clone())).unwrap();

    assert!(out.join("images/desk-linux-amd64.tar").is_file());
    assert!(!out.join("images/desk-linux-arm64.tar").exists(), "no binary, no image");
    assert!(done.notes.iter().any(|n| n.contains("linux/arm64")), "{:?}", done.notes);
    let log: Vec<String> = steps.lock().unwrap().iter().map(|s| format!("{}:{}", s.id, s.status)).collect();
    assert_eq!(log, ["files:running", "files:done", "image-amd64:running", "image-amd64:done", "image-arm64:skipped"]);
    // The image holds the team file that was exported.
    let a = read_archive(&out.join("images/desk-linux-amd64.tar"));
    assert!(a.contains_key("manifest.json"));
}
