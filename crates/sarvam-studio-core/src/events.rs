//! What happens during a team run, in order.

use std::sync::Arc;

use serde::Serialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum TeamEvent {
    AgentStarted { agent: String, depth: u32 },
    Text { agent: String, delta: String },
    ToolStarted { agent: String, call_id: String, name: String, args: Value },
    ToolFinished { agent: String, call_id: String, ok: bool },
    /// `from` called `to` along their thread.
    Called { call_id: String, from: String, to: String, task: String },
    Returned { call_id: String, from: String, to: String, ok: bool },
    Ui { agent: String, operations: Vec<Value> },
    AgentFinished { agent: String, ok: bool },
    /// The run ended: the orchestrator's answer, or why it failed.
    Finished { answer: Option<String>, error: Option<String> },
}

pub type Sink = Arc<dyn Fn(TeamEvent) + Send + Sync>;
