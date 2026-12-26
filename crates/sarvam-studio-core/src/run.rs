//! Running a team: the orchestrator runs first; each thread is a
//! `call_<agent>` tool that runs that agent and returns its answer.
//!
//! A thread to a linked team (`kind: team`) runs that team's orchestrator:
//! in this process when the link has no `url`, else over HTTP at
//! `POST {url}/invocations`.

use std::collections::HashSet;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use async_trait::async_trait;
use sarvam_agent_kit::skills::{self, SkillInfo};
use sarvam_sdk::{Agent as Loop, Message, RunOptions, SarvamClient, StopReason, StreamEvent, Tool, ToolError, ToolRegistry};
use serde_json::{json, Value};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

use crate::a2ui::RenderUi;
use crate::events::{Sink, TeamEvent};
use crate::mcp::{McpPool, Tokens};
use crate::team::{Agent, Kind, Team, TeamLink};

/// How long a call to a linked team over HTTP may take.
pub const LINK_TIMEOUT: Duration = Duration::from_secs(120);
/// Largest answer read from a linked team over HTTP.
pub const LINK_MAX_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// Calls deep below the orchestrator.
    pub max_depth: u32,
    /// Calls between agents in one run.
    pub max_calls: u32,
    /// Model calls per agent run.
    pub max_steps: u32,
    pub max_tokens: u32,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { max_depth: 4, max_calls: 24, max_steps: 12, max_tokens: 4096 }
    }
}

/// A linked team, ready to run in this process.
pub struct Linked {
    pub team: Team,
    pub mcp: Arc<McpPool>,
    pub skills: Vec<SkillInfo>,
}

/// Finds the Studio teams that links without a `url` point at.
pub trait LinkResolver: Send + Sync {
    fn load(&self, team_id: &str) -> Result<Linked, String>;
}

/// No local teams: every link needs a `url` (exported and headless teams).
pub struct NoLinks;

impl LinkResolver for NoLinks {
    fn load(&self, team_id: &str) -> Result<Linked, String> {
        Err(format!("the linked team '{team_id}' has no URL; give it one to call it from here"))
    }
}

/// Everything one team run shares.
pub struct Runner {
    pub client: SarvamClient,
    pub team: Team,
    pub mcp: Arc<McpPool>,
    /// Skills the team may use (each agent gets the ones it names).
    pub skills: Vec<SkillInfo>,
    pub limits: Limits,
    /// This team's Studio id, so a link back to it is caught.
    pub id: String,
    pub links: Arc<dyn LinkResolver>,
}

impl Runner {
    /// A runner with no local links.
    pub fn new(client: SarvamClient, id: impl Into<String>, team: Team, mcp: Arc<McpPool>, skills: Vec<SkillInfo>, limits: Limits) -> Self {
        Runner { client, team, mcp, skills, limits, id: id.into(), links: Arc::new(NoLinks) }
    }
}

struct Shared {
    client: SarvamClient,
    limits: Limits,
    links: Arc<dyn LinkResolver>,
    tokens: Arc<dyn Tokens>,
    sink: Sink,
    cancel: CancellationToken,
    calls: AtomicU32,
    surfaces: Arc<Mutex<HashSet<String>>>,
}

/// The team an agent runs in.
struct Ctx {
    team: Team,
    mcp: Arc<McpPool>,
    skills: Vec<SkillInfo>,
    /// Put before agent ids in events: empty for the first team, `<team>/` inside a linked one.
    prefix: String,
    /// Team ids from the first team down to this one.
    stack: Vec<String>,
}

impl Runner {
    /// Run the orchestrator on `history` (user and assistant turns). Returns
    /// its final answer.
    pub async fn run(self, history: Vec<Message>, cancel: CancellationToken, sink: Sink) -> Result<String, String> {
        let root = self.team.orchestrator().ok_or("the team has no orchestrator")?.id.clone();
        let shared = Arc::new(Shared {
            client: self.client,
            limits: self.limits,
            links: self.links,
            tokens: self.mcp.tokens(),
            sink,
            cancel,
            calls: AtomicU32::new(0),
            surfaces: Arc::new(Mutex::new(HashSet::new())),
        });
        let cx = Arc::new(Ctx { team: self.team, mcp: self.mcp, skills: self.skills, prefix: String::new(), stack: vec![self.id] });
        let r = run_agent(&shared, &cx, &root, history, 0).await;
        (shared.sink)(TeamEvent::Finished { answer: r.as_ref().ok().cloned(), error: r.as_ref().err().cloned() });
        r
    }
}

fn system_prompt(team: &Team, a: &Agent, skill_list: &[(String, String)]) -> String {
    let mut s = String::new();
    if !a.prompt.trim().is_empty() {
        s.push_str(a.prompt.trim());
        s.push_str("\n\n");
    }
    s.push_str(&format!("You are '{}' in the team \"{}\".", a.name.as_deref().unwrap_or(&a.id), team.name));
    if !a.calls.is_empty() {
        s.push_str(" You can hand work to these agents with their tools; give each a complete task, then use its answer:");
        for t in &a.calls {
            s.push_str(&format!("\n- call_{}: {}", t.to, if t.when.trim().is_empty() { "when its work is needed" } else { t.when.trim() }));
        }
    }
    if !skill_list.is_empty() {
        s.push_str("\n\nSkills (call load_skill before using one):");
        for (n, d) in skill_list {
            s.push_str(&format!("\n- {n}: {d}"));
        }
    }
    s.push_str("\n\nUse render_ui when a card, list or form shows the answer better than text.");
    s
}

fn run_agent<'a>(
    sh: &'a Arc<Shared>,
    cx: &'a Arc<Ctx>,
    id: &'a str,
    history: Vec<Message>,
    depth: u32,
) -> futures::future::BoxFuture<'a, Result<String, String>> {
    Box::pin(async move {
        let team = &cx.team;
        let a = team.agent(id).ok_or_else(|| format!("unknown agent '{id}'"))?;
        let me = format!("{}{}", cx.prefix, a.id);
        let mut tools = ToolRegistry::new();
        for t in &a.calls {
            let target = team.agent(&t.to);
            let what = match target {
                Some(b) if b.kind == Kind::Team => format!("the team '{}'", b.name.as_deref().unwrap_or(&b.id)),
                _ => format!("the agent '{}'", t.to),
            };
            let when = if t.when.trim().is_empty() { "its work is needed" } else { t.when.trim() };
            tools.register(Arc::new(CallAgent {
                sh: sh.clone(),
                cx: cx.clone(),
                from: a.id.clone(),
                to: t.to.clone(),
                name: format!("call_{}", t.to),
                description: format!("Hand a task to {what}. Call when: {when}"),
                depth,
            }));
        }
        for tool in cx.mcp.tools_for(a).await? {
            tools.register(tool);
        }
        let mine: Vec<SkillInfo> = cx.skills.iter().filter(|s| a.skills.iter().any(|n| *n == s.id || *n == s.name)).cloned().collect();
        let skill_list = skills::register(&mut tools, &mine);
        tools.register(Arc::new(RenderUi { agent: me.clone(), sink: sh.sink.clone(), surfaces: sh.surfaces.clone() }));

        let mut messages = vec![Message::system(system_prompt(team, a, &skill_list))];
        messages.extend(history);
        let mut opts = RunOptions::new(a.model.clone(), sh.limits.max_tokens);
        opts.max_iterations = sh.limits.max_steps;

        (sh.sink)(TeamEvent::AgentStarted { agent: me.clone(), depth });
        let (tx, mut rx) = mpsc::channel(64);
        let (sink, agent) = (sh.sink.clone(), me.clone());
        let forward = tokio::spawn(async move {
            while let Some(e) = rx.recv().await {
                let ev = match e {
                    StreamEvent::TextDelta(delta) => TeamEvent::Text { agent: agent.clone(), delta },
                    StreamEvent::ToolCallStart { id, name, args } => TeamEvent::ToolStarted { agent: agent.clone(), call_id: id, name, args },
                    StreamEvent::ToolCallResult { id, is_error, .. } => TeamEvent::ToolFinished { agent: agent.clone(), call_id: id, ok: !is_error },
                    _ => continue,
                };
                sink(ev);
            }
        });
        let out = Loop::run(&sh.client, &opts, messages, &tools, sh.cancel.child_token(), tx).await;
        let _ = forward.await;
        let answer = out
            .new_messages
            .iter()
            .rev()
            .find_map(|m| match m {
                Message::Assistant { content: Some(c), .. } => Some(c.clone()),
                _ => None,
            })
            .unwrap_or_default();
        let result = match out.stop {
            StopReason::Finished => Ok(answer),
            StopReason::Cancelled => Err("stopped".to_string()),
            StopReason::MaxIterations => Err(format!("'{id}' used all {} steps without finishing", opts.max_iterations)),
            StopReason::Failed(e) => Err(e.to_string()),
        };
        (sh.sink)(TeamEvent::AgentFinished { agent: me, ok: result.is_ok() });
        result
    })
}

/// A thread from `from` to `to`, as a tool on `from`.
struct CallAgent {
    sh: Arc<Shared>,
    cx: Arc<Ctx>,
    from: String,
    to: String,
    name: String,
    description: String,
    depth: u32,
}

impl CallAgent {
    /// Run the linked team's orchestrator on `task`.
    async fn call_team(&self, link: &TeamLink, task: String) -> Result<String, String> {
        if let Some(url) = &link.url {
            let token = match link.token_name() {
                Some(n) => Some(self.sh.tokens.get(n)?.ok_or_else(|| format!("no token saved as '{n}' for the linked team '{}'", self.to))?),
                None => None,
            };
            return tokio::select! {
                r = invoke_url(url, token.as_deref(), &task) => r,
                _ = self.sh.cancel.cancelled() => Err("stopped".into()),
            };
        }
        if self.cx.stack.iter().any(|t| *t == link.team) {
            return Err(format!("linked teams form a loop: {} > {}", self.cx.stack.join(" > "), link.team));
        }
        let linked = self.sh.links.load(&link.team)?;
        let root = linked.team.orchestrator().ok_or_else(|| format!("the linked team '{}' has no orchestrator", link.team))?.id.clone();
        let mut stack = self.cx.stack.clone();
        stack.push(link.team.clone());
        let cx = Arc::new(Ctx { team: linked.team, mcp: linked.mcp, skills: linked.skills, prefix: format!("{}{}/", self.cx.prefix, link.team), stack });
        run_agent(&self.sh, &cx, &root, vec![Message::user(task)], self.depth + 1).await
    }
}

#[async_trait]
impl Tool for CallAgent {
    fn name(&self) -> &str {
        &self.name
    }
    fn description(&self) -> &str {
        &self.description
    }
    fn parameters_schema(&self) -> Value {
        json!({"type": "object", "properties": {"task": {"type": "string", "description": "The complete task, with everything the agent needs."}}, "required": ["task"]})
    }
    async fn execute(&self, args: Value) -> Result<String, ToolError> {
        self.execute_call("", args).await
    }
    async fn execute_call(&self, call_id: &str, args: Value) -> Result<String, ToolError> {
        let task = args.get("task").and_then(Value::as_str).filter(|t| !t.trim().is_empty());
        let task = task.ok_or_else(|| ToolError::InvalidArguments("`task` is required".into()))?.to_string();
        let limits = self.sh.limits;
        if self.depth + 1 > limits.max_depth {
            return Err(ToolError::execution(format!("calls can go at most {} levels deep", limits.max_depth)));
        }
        if self.sh.calls.fetch_add(1, Ordering::SeqCst) >= limits.max_calls {
            return Err(ToolError::execution(format!("this run already made {} calls between agents; answer with what you have", limits.max_calls)));
        }
        let p = &self.cx.prefix;
        let (from, to, id) = (format!("{p}{}", self.from), format!("{p}{}", self.to), call_id.to_string());
        (self.sh.sink)(TeamEvent::Called { call_id: id.clone(), from: from.clone(), to: to.clone(), task: task.clone() });
        let target = self.cx.team.agent(&self.to);
        let r = match target.filter(|b| b.kind == Kind::Team) {
            Some(b) => match &b.link {
                Some(link) => self.call_team(link, task).await,
                None => Err(format!("the linked team '{}' has no project", self.to)),
            },
            None => run_agent(&self.sh, &self.cx, &self.to, vec![Message::user(task)], self.depth + 1).await,
        };
        (self.sh.sink)(TeamEvent::Returned { call_id: id, from, to, ok: r.is_ok() });
        r.map_err(ToolError::Execution)
    }
}

/// `POST {url}/invocations` with `{"prompt": task}`; returns `answer`.
pub async fn invoke_url(url: &str, token: Option<&str>, task: &str) -> Result<String, String> {
    let endpoint = format!("{}/invocations", url.trim_end_matches('/'));
    // No redirects: the token must only go where the team file says.
    let client = reqwest::Client::builder().timeout(LINK_TIMEOUT).redirect(reqwest::redirect::Policy::none()).build().map_err(|e| e.to_string())?;
    let mut req = client.post(&endpoint).json(&json!({ "prompt": task }));
    if let Some(t) = token {
        req = req.bearer_auth(t);
    }
    let mut resp = req.send().await.map_err(|e| format!("couldn't reach the linked team at {endpoint}: {e}"))?;
    let status = resp.status();
    let mut body = Vec::new();
    while let Some(chunk) = resp.chunk().await.map_err(|e| format!("the linked team at {endpoint} stopped answering: {e}"))? {
        body.extend_from_slice(&chunk);
        if body.len() > LINK_MAX_BYTES {
            return Err(format!("the linked team at {endpoint} answered with more than {} KB", LINK_MAX_BYTES / 1024));
        }
    }
    let v: Value = serde_json::from_slice(&body).unwrap_or(Value::Null);
    if !status.is_success() {
        let why = v["error"].as_str().map(str::to_string).unwrap_or_else(|| status.to_string());
        return Err(format!("the linked team at {endpoint} failed: {why}"));
    }
    v["answer"].as_str().map(str::to_string).ok_or_else(|| format!("the linked team at {endpoint} sent no answer"))
}
