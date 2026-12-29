//! `team.yml`: the agents of a team, the threads between them, and the
//! rules a team must follow.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

pub const VERSION: u32 = 1;
pub const MAX_BYTES: usize = 1024 * 1024;
pub const MAX_AGENTS: usize = 64;
const KEYCHAIN: &str = "keychain:";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Team {
    pub version: u32,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// How the deployed chat page behaves. Absent means the plain chat.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chat: Option<Chat>,
    #[serde(default)]
    pub agents: Vec<Agent>,
}
/// Settings for the deployed chat page. Everything is off unless set.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Chat {
    /// Language codes offered in the page's picker, such as `hi-IN`. Empty: no picker.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub languages: Vec<String>,
    #[serde(default, skip_serializing_if = "Voice::is_default")]
    pub voice: Voice,
}
/// Spoken replies.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Voice {
    /// Show a microphone button; what is said is written into the message box.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub input: bool,
    /// Show a speak button on replies.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub output: bool,
    /// A voice name, lowercase such as `anushka`; empty uses the model's default.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub speaker: Option<String>,
}
impl Voice {
    fn is_default(&self) -> bool {
        *self == Voice::default()
    }
}
impl Chat {
    fn validate(&self, out: &mut Vec<Problem>) {
        let mut seen = HashSet::new();
        for l in &self.languages {
            if !crate::speech::supported(l) {
                out.push(problem(format!("chat: language '{l}' isn't supported; use a code such as hi-IN or ta-IN")));
            } else if !seen.insert(l.as_str()) {
                out.push(problem(format!("chat: language '{l}' is listed twice")));
            }
        }
        if let Some(s) = &self.voice.speaker {
            if !crate::speech::valid_speaker(s) {
                out.push(problem(format!("chat: speaker '{s}' must be 1-40 of a-z, 0-9 or _")));
            }
            if !self.voice.output {
                out.push(problem("chat: a speaker is set but voice output is off"));
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Orchestrator,
    SubOrchestrator,
    Agent,
    /// Another Studio team, called at its orchestrator (see [`TeamLink`]).
    Team,
}

impl Kind {
    /// Every kind except a linked team can hand work on.
    pub fn can_call(self) -> bool {
        self != Kind::Team
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Agent {
    pub id: String,
    pub kind: Kind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Empty for a linked team.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub model: String,
    #[serde(default)]
    pub prompt: String,
    /// Only for `kind: team`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link: Option<TeamLink>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub calls: Vec<Thread>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub mcp: Vec<McpRef>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub skills: Vec<String>,
    /// Canvas position.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<[i32; 2]>,
}

/// A thread: the caller may call `to` when `when` holds.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Thread {
    pub to: String,
    #[serde(default)]
    pub when: String,
}

/// Another Studio team this node stands for. Without `url` it runs in the
/// same process; with one, it is called at `POST {url}/invocations`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TeamLink {
    /// Studio team id.
    pub team: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// `keychain:<name>`, sent as a bearer token to `url`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
}

impl TeamLink {
    pub fn token_name(&self) -> Option<&str> {
        self.token.as_deref().and_then(|t| t.strip_prefix(KEYCHAIN))
    }
}

/// Header names an MCP server may not be given.
const RESERVED_HEADERS: [&str; 5] = ["host", "content-type", "content-length", "accept", "mcp-session-id"];

/// An HTTP token (RFC 9110) of at most 64 characters.
pub fn valid_header_name(n: &str) -> bool {
    (1..=64).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b))
}

/// An MCP server one agent uses. Without `command`, `server` names an
/// entry in `~/.sarvam/mcp.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct McpRef {
    pub server: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub command: Option<String>,
    /// A remote server (streamable HTTP). The token is sent as a bearer token.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub env: BTreeMap<String, String>,
    /// `keychain:<name>`; the value is passed in `token_env`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub token_env: Option<String>,
    /// Extra HTTP headers for a `url` server. Each value is `keychain:<name>`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub headers: BTreeMap<String, String>,
}

/// Keychain entry name of a `keychain:<name>` reference.
pub fn keychain_name(v: &str) -> Option<&str> {
    v.strip_prefix(KEYCHAIN).filter(|n| !n.trim().is_empty())
}

impl McpRef {
    /// Keychain entry name of `token`.
    pub fn token_name(&self) -> Option<&str> {
        self.token.as_deref().and_then(|t| t.strip_prefix(KEYCHAIN))
    }
    /// `(header, keychain name)` pairs.
    pub fn header_tokens(&self) -> impl Iterator<Item = (&str, &str)> {
        self.headers.iter().filter_map(|(k, v)| keychain_name(v).map(|n| (k.as_str(), n)))
    }
    pub fn token_var(&self) -> &str {
        self.token_env.as_deref().unwrap_or("MCP_TOKEN")
    }
}

/// A problem with a team file, with its 1-based line when known.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Problem {
    pub message: String,
    pub line: Option<usize>,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            Some(l) => write!(f, "line {l}: {}", self.message),
            None => f.write_str(&self.message),
        }
    }
}

fn problem(message: impl Into<String>) -> Problem {
    Problem { message: message.into(), line: None }
}

/// https anywhere, or plain http to this PC only.
pub fn valid_mcp_url(u: &str) -> bool {
    let local = ["http://127.0.0.1", "http://localhost"].iter().any(|p| u.strip_prefix(p).is_some_and(|r| r.is_empty() || r.starts_with(['/', ':'])));
    !u.contains(char::is_whitespace) && (u.starts_with("https://") && u.len() > 8 || local)
}

/// `a-z`, `0-9`, `_`, `-`; 1 to 40 long, so `call_<id>` is a valid tool name.
pub fn valid_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
}

impl Team {
    /// Parse without checking the team rules (see [`Team::validate`]).
    pub fn parse(text: &str) -> Result<Team, Problem> {
        if text.len() > MAX_BYTES {
            return Err(problem(format!("team file is larger than {} KB", MAX_BYTES / 1024)));
        }
        serde_yaml_ng::from_str(text).map_err(|e| Problem { line: e.location().map(|l| l.line()), message: clean(&e.to_string()) })
    }

    /// Parse and check.
    pub fn load(text: &str) -> Result<Team, Vec<Problem>> {
        let team = Team::parse(text).map_err(|p| vec![p])?;
        let problems: Vec<Problem> = team.validate().into_iter().map(|p| locate(p, text)).collect();
        if problems.is_empty() { Ok(team) } else { Err(problems) }
    }

    pub fn to_yaml(&self) -> String {
        serde_yaml_ng::to_string(self).unwrap_or_default()
    }

    pub fn agent(&self, id: &str) -> Option<&Agent> {
        self.agents.iter().find(|a| a.id == id)
    }

    pub fn orchestrator(&self) -> Option<&Agent> {
        self.agents.iter().find(|a| a.kind == Kind::Orchestrator)
    }

    /// Ids of the Studio teams this team links to, in order, without repeats.
    pub fn links(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for l in self.agents.iter().filter(|a| a.kind == Kind::Team).filter_map(|a| a.link.as_ref()) {
            if !out.contains(&l.team.as_str()) {
                out.push(&l.team);
            }
        }
        out
    }

    /// Linked teams that run in this process (no `url`).
    pub fn local_links(&self) -> Vec<&str> {
        let mut out: Vec<&str> = Vec::new();
        for l in self.agents.iter().filter_map(|a| a.link.as_ref()).filter(|l| l.url.is_none()) {
            if !out.contains(&l.team.as_str()) {
                out.push(&l.team);
            }
        }
        out
    }

    /// Every rule the team breaks. Empty means the team can run.
    pub fn validate(&self) -> Vec<Problem> {
        let mut out = Vec::new();
        if self.version != VERSION {
            out.push(problem(format!("version must be {VERSION}")));
        }
        if self.name.trim().is_empty() {
            out.push(problem("name is empty"));
        }
        if let Some(c) = &self.chat {
            c.validate(&mut out);
        }
        if self.agents.len() > MAX_AGENTS {
            out.push(problem(format!("a team has at most {MAX_AGENTS} agents")));
        }
        let mut ids = HashSet::new();
        for a in &self.agents {
            if !valid_id(&a.id) {
                out.push(problem(format!("agent id '{}' must be 1-40 of a-z, 0-9, _ or -", a.id)));
            } else if !ids.insert(a.id.as_str()) {
                out.push(problem(format!("agent id '{}' is used twice", a.id)));
            }
            if a.kind == Kind::Team {
                match &a.link {
                    None => out.push(problem(format!("linked team '{}' has no project", a.id))),
                    Some(l) => {
                        if !valid_id(&l.team) {
                            out.push(problem(format!("linked team '{}' needs a Studio project", a.id)));
                        }
                        if l.url.as_deref().is_some_and(|u| !valid_mcp_url(u)) {
                            out.push(problem(format!("linked team '{}': url must be https://, or http:// on this PC", a.id)));
                        }
                        if l.token.is_some() && l.token_name().is_none_or(|n| n.trim().is_empty()) {
                            out.push(problem(format!("linked team '{}': token must be keychain:<name>, never the token itself", a.id)));
                        }
                    }
                }
                if !a.calls.is_empty() || !a.mcp.is_empty() || !a.skills.is_empty() {
                    out.push(problem(format!("linked team '{}' can't have calls, MCP servers or skills; its own team has them", a.id)));
                }
                continue;
            }
            if a.link.is_some() {
                out.push(problem(format!("agent '{}' has a link but is not a linked team", a.id)));
            }
            if a.model.trim().is_empty() {
                out.push(problem(format!("agent '{}' has no model", a.id)));
            }
            for m in &a.mcp {
                if m.server.trim().is_empty() {
                    out.push(problem(format!("agent '{}' has an MCP server with no name", a.id)));
                }
                if m.command.is_some() && m.url.is_some() {
                    out.push(problem(format!("agent '{}': MCP server '{}' has both a command and a url", a.id, m.server)));
                }
                if m.url.as_deref().is_some_and(|u| !valid_mcp_url(u)) {
                    out.push(problem(format!("agent '{}': MCP url must be https://, or http:// on this PC", a.id)));
                }
                if m.token.is_some() && m.token_name().is_none_or(|n| n.trim().is_empty()) {
                    out.push(problem(format!(
                        "agent '{}': MCP token must be keychain:<name>, never the token itself",
                        a.id
                    )));
                }
                if !m.headers.is_empty() && m.url.is_none() {
                    out.push(problem(format!("agent '{}': MCP server '{}' has headers but no url", a.id, m.server)));
                }
                for (k, v) in &m.headers {
                    let lower = k.to_ascii_lowercase();
                    if !valid_header_name(k) || RESERVED_HEADERS.contains(&lower.as_str()) {
                        out.push(problem(format!("agent '{}': MCP server '{}' can't set the header '{k}'", a.id, m.server)));
                    } else if lower == "authorization" && m.token.is_some() {
                        out.push(problem(format!("agent '{}': MCP server '{}' has a token and an Authorization header; keep one", a.id, m.server)));
                    }
                    if keychain_name(v).is_none() {
                        out.push(problem(format!("agent '{}': MCP header '{k}' must be keychain:<name>, never the value itself", a.id)));
                    }
                }
            }
        }
        match self.agents.iter().filter(|a| a.kind == Kind::Orchestrator).count() {
            0 => out.push(problem("a team needs one orchestrator")),
            1 => {}
            n => out.push(problem(format!("a team has one orchestrator, not {n}"))),
        }
        let mut callers: HashMap<&str, &str> = HashMap::new();
        for a in &self.agents {
            let mut seen = HashSet::new();
            for t in &a.calls {
                if !seen.insert(t.to.as_str()) {
                    out.push(problem(format!("'{}' calls '{}' twice", a.id, t.to)));
                    continue;
                }
                match self.agent(&t.to) {
                    None => out.push(problem(format!("'{}' calls unknown agent '{}'", a.id, t.to))),
                    Some(_) if t.to == a.id => out.push(problem(format!("'{}' calls itself", a.id))),
                    Some(b) if b.kind == Kind::Orchestrator => {
                        out.push(problem(format!("'{}' calls the orchestrator '{}'", a.id, t.to)))
                    }
                    Some(_) => {
                        if let Some(prev) = callers.insert(t.to.as_str(), a.id.as_str()) {
                            out.push(problem(format!("'{}' is called by both '{prev}' and '{}'", t.to, a.id)));
                        }
                    }
                }
            }
        }
        // One caller each and no calls into the orchestrator: walking callers
        // up from any agent either reaches the orchestrator or loops.
        for a in &self.agents {
            let mut cur = a.id.as_str();
            let mut steps = 0;
            while let Some(up) = callers.get(cur) {
                cur = up;
                steps += 1;
                if cur == a.id || steps > self.agents.len() {
                    out.push(problem(format!("'{}' is part of a loop of calls", a.id)));
                    break;
                }
            }
            let reached = self.agent(cur).is_some_and(|r| r.kind == Kind::Orchestrator);
            if !reached && a.kind != Kind::Orchestrator && !out.iter().any(|p| p.message.contains("loop")) {
                out.push(problem(format!("'{}' is not connected to the orchestrator", a.id)));
            }
        }
        out
    }
}

/// serde_yaml_ng appends " at line N column M"; the line is reported separately.
fn clean(msg: &str) -> String {
    msg.split(" at line ").next().unwrap_or(msg).to_string()
}

/// Point a problem at the line of the first agent id it names.
fn locate(mut p: Problem, text: &str) -> Problem {
    let named: Vec<&str> = p.message.split('\'').skip(1).step_by(2).collect();
    let find = |key: &str, id: &str| text.lines().position(|l| l.trim_start().trim_start_matches("- ").trim() == format!("{key}: {id}"));
    for id in named {
        if let Some(i) = find("id", id).or_else(|| find("to", id)) {
            p.line = Some(i + 1);
            break;
        }
    }
    p
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const SAMPLE: &str = "version: 1
name: Support desk
agents:
- id: lead
  kind: orchestrator
  model: sarvam-105b
  prompt: Route each request to the right agent. Reply briefly.
  calls:
  - to: desk
    when: Anything about orders.
- id: desk
  kind: sub_orchestrator
  model: sarvam-105b
  prompt: Handle orders.
  calls:
  - to: billing
    when: The user asks about invoices, refunds or payments.
- id: billing
  kind: agent
  model: sarvam-105b
  prompt: Answer billing questions using the billing tools.
  mcp:
  - server: stripe
    token: keychain:stripe-live
  skills:
  - refund-policy
  at:
  - 120
  - 40
";

    fn messages(text: &str) -> Vec<String> {
        Team::load(text).unwrap_err().into_iter().map(|p| p.to_string()).collect()
    }

    #[test]
    fn sample_loads_and_round_trips_exactly() {
        let t = Team::load(SAMPLE).unwrap();
        assert_eq!(t.orchestrator().unwrap().id, "lead");
        assert_eq!(t.agent("billing").unwrap().mcp[0].token_name(), Some("stripe-live"));
        assert_eq!(t.to_yaml(), SAMPLE);
    }

    const CHAT: &str = "version: 1
name: Support desk
chat:
  languages:
  - en-IN
  - hi-IN
  voice:
    input: true
    output: true
    speaker: anushka
agents:
- id: lead
  kind: orchestrator
  model: sarvam-105b
  prompt: Reply briefly.
";
    #[test]
    fn chat_settings_load_and_round_trip_exactly() {
        let t = Team::load(CHAT).unwrap();
        let c = t.chat.as_ref().unwrap();
        assert_eq!(c.languages, ["en-IN", "hi-IN"]);
        assert!(c.voice.input && c.voice.output);
        assert_eq!(c.voice.speaker.as_deref(), Some("anushka"));
        assert_eq!(t.to_yaml(), CHAT);
    }
    #[test]
    fn a_team_without_chat_settings_is_unchanged() {
        let t = Team::load(SAMPLE).unwrap();
        assert!(t.chat.is_none());
        assert!(!t.to_yaml().contains("chat"));
    }
    #[test]
    fn an_empty_chat_block_round_trips() {
        let mut t = Team::load(SAMPLE).unwrap();
        t.chat = Some(Chat::default());
        let again = Team::load(&t.to_yaml()).unwrap();
        assert_eq!(again.chat, Some(Chat::default()));
    }
    #[test]
    fn bad_chat_settings_are_refused() {
        let m = messages(&CHAT.replace("- hi-IN", "- fr-FR"));
        assert!(m.iter().any(|m| m.contains("'fr-FR' isn't supported")), "{m:?}");
        let m = messages(&CHAT.replace("- hi-IN", "- en-IN"));
        assert!(m.iter().any(|m| m.contains("listed twice")), "{m:?}");
        let m = messages(&CHAT.replace("anushka", "Anu Shka"));
        assert!(m.iter().any(|m| m.contains("speaker")), "{m:?}");
        let m = messages(&CHAT.replace("output: true", "output: false"));
        assert!(m.iter().any(|m| m.contains("voice output is off")), "{m:?}");
        assert!(Team::load(&CHAT.replace("output: true", "output: true\n    pitch: 1")).is_err(), "unknown keys are refused");
    }
    #[test]
    fn broken_teams_say_why_and_where() {
        let two = SAMPLE.replace("kind: sub_orchestrator", "kind: orchestrator");
        assert!(messages(&two).iter().any(|m| m.contains("one orchestrator, not 2")));

        let agent_calls = SAMPLE.replace("kind: sub_orchestrator", "kind: agent");
        assert!(Team::load(&agent_calls).is_ok(), "agents may hand work on");

        let bad_header = SAMPLE.replace("    token: keychain:stripe-live", "    url: https://x.example/mcp\n    headers:\n      X-Api-Key: plain");
        assert!(messages(&bad_header).iter().any(|m| m.contains("never the value itself")));
        let no_url = SAMPLE.replace("    token: keychain:stripe-live", "    headers:\n      X-Api-Key: keychain:k");
        assert!(messages(&no_url).iter().any(|m| m.contains("headers but no url")));
        let reserved = SAMPLE.replace("    token: keychain:stripe-live", "    url: https://x.example/mcp\n    headers:\n      Host: keychain:k");
        assert!(messages(&reserved).iter().any(|m| m.contains("can't set the header 'Host'")));
        let both = SAMPLE.replace("    token: keychain:stripe-live", "    url: https://x.example/mcp\n    token: keychain:t\n    headers:\n      Authorization: keychain:k");
        assert!(messages(&both).iter().any(|m| m.contains("keep one")));

        let unknown = SAMPLE.replace("- to: billing", "- to: ghost");
        assert!(messages(&unknown).iter().any(|m| m.contains("unknown agent 'ghost'")));

        let cycle = SAMPLE.replace("- to: billing", "- to: lead");
        assert!(messages(&cycle).iter().any(|m| m.contains("calls the orchestrator")));

        let url = SAMPLE.replace("- server: stripe", "- server: stripe\n    url: http://evil.example/mcp");
        assert!(messages(&url).iter().any(|m| m.contains("MCP url")));
        assert!(valid_mcp_url("https://mcp.example.com/mcp") && valid_mcp_url("http://localhost:3000/mcp") && !valid_mcp_url("http://localhost.evil.com"));

        let token = SAMPLE.replace("keychain:stripe-live", "sk_live_123");
        assert!(messages(&token).iter().any(|m| m.contains("never the token itself")));

        let syntax = Team::load("version: 1\nname: x\nagents: [\n").unwrap_err();
        assert!(syntax[0].line.is_some(), "{syntax:?}");
        assert!(Team::load("version: 1\nname: x\nsecret: y\n").is_err(), "unknown keys are refused");
    }

    #[test]
    fn loops_between_sub_orchestrators_are_refused() {
        let t = Team {
            version: 1,
            name: "x".into(),
            description: None,
            chat: None,
            agents: vec![
                agent("lead", Kind::Orchestrator, &[]),
                agent("a", Kind::SubOrchestrator, &["b"]),
                agent("b", Kind::SubOrchestrator, &["a"]),
            ],
        };
        let p: Vec<String> = t.validate().into_iter().map(|p| p.message).collect();
        assert!(p.iter().any(|m| m.contains("loop")), "{p:?}");
    }

    fn agent(id: &str, kind: Kind, calls: &[&str]) -> Agent {
        Agent {
            id: id.into(),
            kind,
            name: None,
            model: "sarvam-105b".into(),
            prompt: String::new(),
            calls: calls.iter().map(|c| Thread { to: c.to_string(), when: String::new() }).collect(),
            mcp: vec![],
            skills: vec![],
            link: None,
            at: None,
        }
    }

    const LINKED: &str = "version: 1
name: Front desk
agents:
- id: lead
  kind: orchestrator
  model: sarvam-105b
  prompt: Route.
  calls:
  - to: helper
    when: ''
- id: helper
  kind: agent
  model: sarvam-105b
  prompt: Help.
  calls:
  - to: booking
    when: Bookings.
- id: booking
  kind: team
  name: Booking
  prompt: ''
  link:
    team: booking
    url: https://booking.example.com
    token: keychain:booking
";

    #[test]
    fn linked_teams_load_and_round_trip() {
        let t = Team::load(LINKED).unwrap();
        let b = t.agent("booking").unwrap();
        assert_eq!(b.kind, Kind::Team);
        assert_eq!(b.link.as_ref().unwrap().token_name(), Some("booking"));
        assert_eq!(Team::parse(&t.to_yaml()).unwrap(), t);
        assert_eq!(t.links(), vec!["booking"]);
    }

    #[test]
    fn broken_links_say_why() {
        let m = messages(&LINKED.replace("    team: booking\n", "    team: ''\n"));
        assert!(m.iter().any(|m| m.contains("needs a Studio project")), "{m:?}");
        let m = messages(&LINKED.replace("https://booking.example.com", "http://booking.example.com"));
        assert!(m.iter().any(|m| m.contains("linked team 'booking': url")), "{m:?}");
        let m = messages(&LINKED.replace("keychain:booking", "secret"));
        assert!(m.iter().any(|m| m.contains("never the token itself")), "{m:?}");
        let m = messages(&LINKED.replace("  link:\n", "  skills:\n  - x\n  link:\n"));
        assert!(m.iter().any(|m| m.contains("can't have calls")), "{m:?}");
        let no_link = LINKED.split("  link:").next().unwrap();
        assert!(messages(no_link).iter().any(|m| m.contains("has no project")));
        let calls_out = format!("{LINKED}  calls:\n  - to: helper\n");
        assert!(!messages(&calls_out).is_empty());
    }

    #[test]
    fn agent_to_sub_orchestrator_is_fine_but_loops_are_not() {
        let mut t = Team {
            version: 1,
            name: "x".into(),
            description: None,
            chat: None,
            agents: vec![agent("lead", Kind::Orchestrator, &["a"]), agent("a", Kind::Agent, &["desk"]), agent("desk", Kind::SubOrchestrator, &["b"]), agent("b", Kind::Agent, &[])],
        };
        assert!(t.validate().is_empty(), "{:?}", t.validate());
        t.agents[3].calls.push(Thread { to: "a".into(), when: String::new() });
        assert!(t.validate().iter().any(|p| p.message.contains("loop") || p.message.contains("called by both")));
    }

    #[test]
    fn oversized_and_alias_bombs_are_refused() {
        assert!(Team::parse(&"#".repeat(MAX_BYTES + 1)).is_err());
        let mut bomb = String::from("a: &a [\"x\",\"x\",\"x\",\"x\",\"x\",\"x\",\"x\",\"x\",\"x\"]\n");
        for (i, c) in ('b'..='j').enumerate() {
            let prev = (b'a' + i as u8) as char;
            bomb.push_str(&format!("{c}: &{c} [*{prev},*{prev},*{prev},*{prev},*{prev},*{prev},*{prev},*{prev},*{prev}]\n"));
        }
        let started = std::time::Instant::now();
        assert!(Team::parse(&bomb).is_err());
        assert!(started.elapsed() < std::time::Duration::from_secs(2));
    }
}
