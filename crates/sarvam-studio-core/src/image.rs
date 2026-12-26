//! Writes a container image without any container engine: a `docker save`
//! archive that `docker load`, `podman load`, `skopeo` and `crane` accept.
//!
//! The image has no base OS. It holds the static `sarvam-studio` binary, a CA
//! bundle for HTTPS, a writable `/tmp`, and the team's files under `/app`.

use std::io::Write;
use std::path::{Path, PathBuf};

use serde_json::json;
use sha2::{Digest, Sha256};

const CA_BUNDLE: &[u8] = include_bytes!("../assets/ca-certificates.crt");
const USER: &str = "10001";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Arch {
    Amd64,
    Arm64,
}

impl Arch {
    pub const ALL: [Arch; 2] = [Arch::Amd64, Arch::Arm64];
    /// The name container tools use.
    pub fn name(self) -> &'static str {
        match self {
            Arch::Amd64 => "amd64",
            Arch::Arm64 => "arm64",
        }
    }
}

pub struct Spec<'a> {
    /// `name:tag` the image gets when loaded.
    pub tag: &'a str,
    pub arch: Arch,
    /// The static Linux `sarvam-studio` binary for `arch`.
    pub binary: &'a Path,
    /// Files for `/app`: path under `/app` (with `/`) and where to read it.
    pub app_files: &'a [(String, PathBuf)],
    pub port: u16,
}

type Tar = tar::Builder<Vec<u8>>;

fn header(kind: tar::EntryType, mode: u32, size: u64) -> tar::Header {
    let mut h = tar::Header::new_gnu();
    h.set_entry_type(kind);
    h.set_mode(mode);
    h.set_size(size);
    h.set_uid(0);
    h.set_gid(0);
    h.set_mtime(0);
    h
}

fn dir(t: &mut Tar, path: &str, mode: u32) -> Result<(), String> {
    let mut h = header(tar::EntryType::Directory, mode, 0);
    t.append_data(&mut h, format!("{}/", path.trim_end_matches('/')), std::io::empty()).map_err(|e| e.to_string())
}

fn file(t: &mut Tar, path: &str, mode: u32, data: &[u8]) -> Result<(), String> {
    let mut h = header(tar::EntryType::Regular, mode, data.len() as u64);
    t.append_data(&mut h, path, data).map_err(|e| e.to_string())
}

fn sha(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|b| format!("{b:02x}")).collect()
}

/// Write the image archive to `out`.
pub fn write(spec: &Spec, out: &Path) -> Result<(), String> {
    let binary = std::fs::read(spec.binary).map_err(|e| format!("can't read {}: {e}", spec.binary.display()))?;

    // Layer 1: the runtime.
    let mut t = Tar::new(Vec::new());
    for d in ["etc", "etc/ssl", "etc/ssl/certs"] {
        dir(&mut t, d, 0o755)?;
    }
    file(&mut t, "etc/ssl/certs/ca-certificates.crt", 0o644, CA_BUNDLE)?;
    dir(&mut t, "tmp", 0o1777)?;
    file(&mut t, "sarvam-studio", 0o755, &binary)?;
    let runtime = t.into_inner().map_err(|e| e.to_string())?;

    // Layer 2: the team.
    let mut t = Tar::new(Vec::new());
    dir(&mut t, "app", 0o755)?;
    let mut made = std::collections::BTreeSet::new();
    for (rel, from) in spec.app_files {
        let rel = rel.trim_start_matches('/');
        let mut at = String::from("app");
        for part in rel.split('/').take(rel.split('/').count() - 1) {
            at = format!("{at}/{part}");
            if made.insert(at.clone()) {
                dir(&mut t, &at, 0o755)?;
            }
        }
        let data = std::fs::read(from).map_err(|e| format!("can't read {}: {e}", from.display()))?;
        file(&mut t, &format!("app/{rel}"), 0o644, &data)?;
    }
    let team = t.into_inner().map_err(|e| e.to_string())?;

    let layers = [runtime, team];
    let diff_ids: Vec<String> = layers.iter().map(|l| format!("sha256:{}", sha(l))).collect();
    let config = serde_json::to_vec(&json!({
        "architecture": spec.arch.name(),
        "os": "linux",
        "config": {
            "User": USER,
            "Entrypoint": ["/sarvam-studio"],
            "Cmd": ["run", "--team", "/app/team.yml", "--host", "0.0.0.0", "--port", spec.port.to_string()],
            "WorkingDir": "/app",
            "ExposedPorts": { format!("{}/tcp", spec.port): {} },
            "Env": ["PATH=/", "HOME=/tmp", "SSL_CERT_FILE=/etc/ssl/certs/ca-certificates.crt"],
        },
        "rootfs": { "type": "layers", "diff_ids": diff_ids },
        "history": [{ "created_by": "sarvam-studio runtime" }, { "created_by": "sarvam-studio team files" }],
    }))
    .map_err(|e| e.to_string())?;
    let config_name = format!("{}.json", sha(&config));
    let layer_names: Vec<String> = layers.iter().map(|l| format!("{}/layer.tar", sha(l))).collect();
    let manifest = serde_json::to_vec(&json!([{ "Config": config_name, "RepoTags": [spec.tag], "Layers": layer_names }])).map_err(|e| e.to_string())?;

    let f = std::fs::File::create(out).map_err(|e| format!("can't write {}: {e}", out.display()))?;
    let mut all = tar::Builder::new(std::io::BufWriter::new(f));
    let mut put = |name: &str, data: &[u8]| -> Result<(), String> {
        let mut h = header(tar::EntryType::Regular, 0o644, data.len() as u64);
        all.append_data(&mut h, name, data).map_err(|e| e.to_string())
    };
    put(&config_name, &config)?;
    for (name, data) in layer_names.iter().zip(&layers) {
        put(name, data)?;
    }
    put("manifest.json", &manifest)?;
    all.into_inner().and_then(|mut w| w.flush()).map_err(|e| e.to_string())
}
