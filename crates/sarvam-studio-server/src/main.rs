use std::path::PathBuf;

use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(name = "sarvam-studio", about = "Runs Sarvam Studio teams")]
struct Args {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Serve deployed teams until none is left (used by Sarvam Studio).
    Serve {
        /// Sarvam folder (default ~/.sarvam).
        #[arg(long)]
        home: Option<PathBuf>,
        /// 0 picks a free port.
        #[arg(long, default_value_t = 0)]
        port: u16,
    },
    /// Run one team file as a server, without Studio. Reads SARVAM_API_KEY from the environment.
    Run {
        /// The team file.
        #[arg(long, default_value = "team.yml")]
        team: PathBuf,
        /// Folder with mcp.json and skills/ (default: the team file's folder).
        #[arg(long)]
        home: Option<PathBuf>,
        /// Use 0.0.0.0 in a container.
        #[arg(long, default_value = "127.0.0.1")]
        host: String,
        #[arg(long, default_value_t = 8080)]
        port: u16,
    },
    /// Write a team from the Sarvam folder to a new folder that runs without Studio.
    Export {
        /// Team id (the file name in ~/.sarvam/studio/teams without .yml).
        id: String,
        /// New or empty folder.
        #[arg(long)]
        out: PathBuf,
        /// Sarvam folder (default ~/.sarvam).
        #[arg(long)]
        home: Option<PathBuf>,
        /// Folder with sarvam-studio-linux-amd64 and sarvam-studio-linux-arm64 (default: linux/ next to this program, then dist-linux/).
        #[arg(long)]
        linux_dir: Option<PathBuf>,
    },
}

fn sarvam_home(home: Option<PathBuf>) -> std::io::Result<PathBuf> {
    home.or_else(|| std::env::var_os("SARVAM_HOME").filter(|v| !v.is_empty()).map(PathBuf::from))
        .or_else(|| std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(|h| PathBuf::from(h).join(".sarvam")))
        .ok_or_else(|| std::io::Error::other("can't find the home folder; pass --home"))
}

fn main() -> std::io::Result<()> {
    let rt = || tokio::runtime::Builder::new_multi_thread().enable_all().build();
    match Args::parse().cmd {
        Cmd::Serve { home, port } => rt()?.block_on(sarvam_studio_server::serve(sarvam_home(home)?, port)),
        Cmd::Run { team, home, host, port } => rt()?
            .block_on(sarvam_studio_server::headless::serve(sarvam_studio_server::headless::Config { team_file: team, home, host, port }))
            .map_err(std::io::Error::other),
        Cmd::Export { id, out, home, linux_dir } => {
            let exe = std::env::current_exe()?;
            let dirs: Vec<PathBuf> = linux_dir.into_iter().chain(exe.parent().map(|p| p.join("linux"))).chain([PathBuf::from("dist-linux")]).collect();
            let linux: Vec<_> = sarvam_studio_core::image::Arch::ALL
                .iter()
                .filter_map(|a| dirs.iter().map(|d| d.join(format!("sarvam-studio-linux-{}", a.name()))).find(|p| p.is_file()).map(|p| (*a, p)))
                .collect();
            let show = |s: &sarvam_studio_core::export::Step| println!("[{}] {}{}", s.status, s.label, s.detail.as_ref().map(|d| format!(" ({d})")).unwrap_or_default());
            let done = sarvam_studio_core::export::export(&sarvam_home(home)?, &id, &exe, &out, &linux, &show).map_err(std::io::Error::other)?;
            println!("exported to {}", done.dir.display());
            for n in done.notes {
                println!("note: {n}");
            }
            Ok(())
        }
    }
}
