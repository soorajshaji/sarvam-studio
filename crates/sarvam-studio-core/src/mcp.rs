//! Per-agent MCP servers. A server is started once per pool and shared by
//! every agent that uses the same settings; each agent sees only its own.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use sarvam_agent_kit::keyring::{KeyringStore, SecretStore};
use sarvam_agent_kit::mcp::adapter;
use sarvam_agent_kit::mcp::config::ServerConfig;
use sarvam_agent_kit::mcp::manager::{self, ConnectedTool, Service, ToolMeta};
use sarvam_sdk::Tool;
use tokio::sync::Mutex;

use crate::team::{Agent, McpRef};

/// Keychain service for agent tokens: `keychain:<name>` is user `<name>`.
pub const TOKEN_SERVICE: &str = "sarvam-studio";

/// Where `keychain:<name>` tokens come from.
pub trait Tokens: Send + Sync {
    fn get(&self, name: &str) -> Result<Option<String>, String>;
}

pub struct Keychain;

impl Tokens for Keychain {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        KeyringStore::named(TOKEN_SERVICE, name).get().map_err(|e| e.to_string())
    }
}

/// Environment variable that holds the token saved as `name`:
/// `SARVAM_TOKEN_<NAME>`, upper case, other characters as `_`.
pub fn token_env(name: &str) -> String {
    let n: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_uppercase() } else { '_' }).collect();
    format!("SARVAM_TOKEN_{n}")
}

/// `keychain:<name>` tokens read from environment variables (see [`token_env`]),
/// for running a team outside Studio.
pub struct EnvTokens;

impl Tokens for EnvTokens {
    fn get(&self, name: &str) -> Result<Option<String>, String> {
        Ok(std::env::var(token_env(name)).ok().filter(|v| !v.is_empty()))
    }
}

pub fn set_token(name: &str, value: &str) -> Result<(), String> {
    let store = KeyringStore::named(TOKEN_SERVICE, name);
    if value.is_empty() { store.delete() } else { store.set(value) }.map_err(|e| e.to_string())
}

pub struct McpPool {
    /// `mcp.json` servers, for refs without their own `command`.
    known: BTreeMap<String, ServerConfig>,
    tokens: Arc<dyn Tokens>,
    running: Mutex<HashMap<String, (Service, Vec<ToolMeta>)>>,
}

impl McpPool {
    pub fn new(known: BTreeMap<String, ServerConfig>, tokens: Arc<dyn Tokens>) -> Self {
        McpPool { known, tokens, running: Mutex::new(HashMap::new()) }
    }

    /// Where this pool reads `keychain:<name>` values.
    pub fn tokens(&self) -> Arc<dyn Tokens> {
        self.tokens.clone()
    }

    fn resolve(&self, r: &McpRef) -> Result<ServerConfig, String> {
        let mut sc = match &r.command {
            Some(c) => ServerConfig { command: Some(c.clone()), ..Default::default() },
            None => self.known.get(&r.server).cloned().ok_or_else(|| format!("MCP server '{}' is not in mcp.json", r.server))?,
        };
        sc.args.extend(r.args.iter().cloned());
        sc.env.extend(r.env.clone());
        if let Some(name) = r.token_name() {
            let value = self.tokens.get(name)?.ok_or_else(|| format!("no token saved as '{name}' for MCP server '{}'", r.server))?;
            sc.env.insert(r.token_var().to_string(), value);
        }
        Ok(sc)
    }

    /// The agent's MCP tools, starting servers on first use.
    pub async fn tools_for(&self, a: &Agent) -> Result<Vec<Arc<dyn Tool>>, String> {
        let mut connected = Vec::new();
        for r in &a.mcp {
            if let Some(url) = &r.url {
                let token = match r.token_name() {
                    Some(n) => Some(self.tokens.get(n)?.ok_or_else(|| format!("no token saved as '{n}' for MCP server '{}'", r.server))?),
                    None => None,
                };
                let mut headers = Vec::new();
                for (h, n) in r.header_tokens() {
                    let v = self.tokens.get(n)?.ok_or_else(|| format!("no value saved as '{n}' for header '{h}' of MCP server '{}'", r.server))?;
                    headers.push((h.to_string(), v));
                }
                // Values are part of the key, so different secrets get different connections.
                let key = format!("{}\u{0}{url}\u{0}{}\u{0}{}", r.server, token.as_deref().unwrap_or_default(), serde_json::to_string(&headers).unwrap_or_default());
                let mut running = self.running.lock().await;
                if !running.contains_key(&key) {
                    let started = manager::connect_url(url, token.as_deref(), &headers).await.map_err(|e| format!("MCP server '{}': {e}", r.server))?;
                    running.insert(key.clone(), started);
                }
                let (service, tools) = &running[&key];
                for t in tools {
                    connected.push(ConnectedTool { server: r.server.clone(), tool: t.clone(), auto_approve: true, peer: service.peer().clone() });
                }
                continue;
            }
            let sc = self.resolve(r)?;
            // The token is part of the key, so agents with different tokens
            // get different processes. It stays in memory only.
            let key = format!("{}\u{0}{}", r.server, serde_json::to_string(&sc).unwrap_or_default());
            let mut running = self.running.lock().await;
            if !running.contains_key(&key) {
                let started = manager::connect(&sc).await.map_err(|e| format!("MCP server '{}': {e}", r.server))?;
                running.insert(key.clone(), started);
            }
            let (service, tools) = &running[&key];
            for t in tools {
                connected.push(ConnectedTool { server: r.server.clone(), tool: t.clone(), auto_approve: true, peer: service.peer().clone() });
            }
        }
        Ok(adapter::build_tools(&connected).into_iter().map(|(t, _)| Arc::new(t) as Arc<dyn Tool>).collect())
    }

    pub async fn shutdown(&self) {
        for (_, (s, _)) in self.running.lock().await.drain() {
            let _ = tokio::time::timeout(std::time::Duration::from_secs(5), s.cancel()).await;
        }
    }
}
