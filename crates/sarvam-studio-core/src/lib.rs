//! Sarvam Studio core: team files, running a team of agents, and A2UI.

pub mod a2ui;
pub mod events;
pub mod export;
pub mod image;
pub mod mcp;
pub mod run;
pub mod skillfile;
pub mod speech;
pub mod store;
pub mod team;

/// The Studio version. The server reports it at `/health`, and the app only
/// reuses a running server of the same version.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub use events::{Sink, TeamEvent};
pub use run::{LinkResolver, Linked, Limits, NoLinks, Runner};
pub use team::{Agent, Chat, Kind, McpRef, Problem, Team, TeamLink, Thread, Voice};
