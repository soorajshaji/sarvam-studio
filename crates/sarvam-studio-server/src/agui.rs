//! Team events to AG-UI events. Only the orchestrator's text becomes chat
//! messages; calls between agents become steps and custom events, and
//! `render_ui` becomes A2UI activity snapshots.

use std::collections::{BTreeMap, HashMap};

use serde::Deserialize;
use serde_json::{json, Value};
use sarvam_studio_core::TeamEvent;

/// The body CopilotKit's `HttpAgent` posts.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RunInput {
    #[serde(default)]
    pub thread_id: String,
    #[serde(default)]
    pub run_id: String,
    #[serde(default)]
    pub messages: Vec<Value>,
    #[serde(default)]
    pub forwarded_props: Value,
}

const MAX_MESSAGES: usize = 40;
const MAX_CHARS: usize = 200_000;

fn text_of(content: &Value) -> String {
    match content {
        Value::String(s) => s.clone(),
        Value::Array(parts) => parts.iter().filter_map(|p| p["text"].as_str()).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// Chat history for the orchestrator: user and assistant text only.
pub fn history(input: &RunInput) -> Vec<sarvam_sdk::Message> {
    let mut out: Vec<sarvam_sdk::Message> = Vec::new();
    let mut budget = MAX_CHARS;
    for m in input.messages.iter().rev() {
        let text = text_of(&m["content"]);
        if text.trim().is_empty() || out.len() == MAX_MESSAGES || text.len() > budget {
            continue;
        }
        budget -= text.len();
        match m["role"].as_str() {
            Some("user") => out.push(sarvam_sdk::Message::user(text)),
            Some("assistant") => out.push(sarvam_sdk::Message::assistant(text)),
            _ => {}
        }
    }
    out.reverse();
    let action = &input.forwarded_props["a2uiAction"]["userAction"];
    if !action.is_null() {
        let a = action.to_string();
        out.push(sarvam_sdk::Message::user(format!("The user acted on the UI you showed: {}", &a[..a.len().min(8_000)])));
    }
    out
}

/// The header the chat page sends with the language its user picked.
pub const LANGUAGE_HEADER: &str = "x-chat-language";
/// Tell the model which language the user chose, on their last message. Only known
/// language codes count, so a header can't put other text in front of the model.
/// The note goes to the model only; the chat page never shows it.
pub fn with_language(mut history: Vec<sarvam_sdk::Message>, code: Option<&str>) -> Vec<sarvam_sdk::Message> {
    let Some(name) = code.and_then(sarvam_studio_core::speech::language_name) else { return history };
    if let Some(sarvam_sdk::Message::User { content: sarvam_sdk::UserContent::Text(t) }) =
        history.iter_mut().rev().find(|m| matches!(m, sarvam_sdk::Message::User { content: sarvam_sdk::UserContent::Text(_) }))
    {
        t.push_str(&format!("\n\n(The user chose {name}. Reply in {name}.)"));
    }
    history
}
/// The body of `POST /invocations`: `{"prompt": "..."}` or
/// `{"messages": [{"role", "content"}, ...]}`.
pub fn invocation_history(body: &[u8]) -> Result<Vec<sarvam_sdk::Message>, String> {
    let v: Value = serde_json::from_slice(body).map_err(|e| format!("invalid JSON: {e}"))?;
    if let Some(p) = v["prompt"].as_str().filter(|p| !p.trim().is_empty()) {
        return Ok(vec![sarvam_sdk::Message::user(p.to_string())]);
    }
    if v["messages"].is_array() {
        let input: RunInput = serde_json::from_value(v).map_err(|e| format!("invalid messages: {e}"))?;
        let h = history(&input);
        if !h.is_empty() {
            return Ok(h);
        }
    }
    Err("send {\"prompt\": \"...\"} or {\"messages\": [{\"role\": \"user\", \"content\": \"...\"}]}".into())
}

/// Turns one run's team events into AG-UI events.
pub struct Mapper {
    thread_id: String,
    run_id: String,
    root: String,
    n: u64,
    message: Option<String>,
    surfaces: HashMap<String, Vec<Value>>,
}

impl Mapper {
    pub fn new(input: &RunInput, root: &str) -> Self {
        Mapper {
            thread_id: input.thread_id.clone(),
            run_id: input.run_id.clone(),
            root: root.to_string(),
            n: 0,
            message: None,
            surfaces: HashMap::new(),
        }
    }

    fn id(&mut self, prefix: &str) -> String {
        self.n += 1;
        format!("{prefix}-{}-{}", self.run_id, self.n)
    }

    fn end_text(&mut self, out: &mut Vec<Value>) {
        if let Some(id) = self.message.take() {
            out.push(json!({"type": "TEXT_MESSAGE_END", "messageId": id}));
        }
    }

    pub fn start(&self) -> Value {
        json!({"type": "RUN_STARTED", "threadId": self.thread_id, "runId": self.run_id})
    }

    pub fn finish(&mut self, result: &Result<String, String>) -> Vec<Value> {
        let mut out = Vec::new();
        self.end_text(&mut out);
        out.push(match result {
            Ok(_) => json!({"type": "RUN_FINISHED", "threadId": self.thread_id, "runId": self.run_id}),
            Err(e) => json!({"type": "RUN_ERROR", "message": e}),
        });
        out
    }

    pub fn map(&mut self, e: TeamEvent) -> Vec<Value> {
        let mut out = Vec::new();
        let root = self.root.clone();
        match e {
            TeamEvent::Text { agent, delta } if agent == root && !delta.is_empty() => {
                let id = match &self.message {
                    Some(id) => id.clone(),
                    None => {
                        let id = self.id("msg");
                        out.push(json!({"type": "TEXT_MESSAGE_START", "messageId": id, "role": "assistant"}));
                        self.message = Some(id.clone());
                        id
                    }
                };
                out.push(json!({"type": "TEXT_MESSAGE_CONTENT", "messageId": id, "delta": delta}));
            }
            TeamEvent::ToolStarted { agent, call_id, name, args } if agent == root && name != "render_ui" => {
                self.end_text(&mut out);
                out.push(json!({"type": "TOOL_CALL_START", "toolCallId": call_id, "toolCallName": name}));
                out.push(json!({"type": "TOOL_CALL_ARGS", "toolCallId": call_id, "delta": args.to_string()}));
                out.push(json!({"type": "TOOL_CALL_END", "toolCallId": call_id}));
            }
            TeamEvent::ToolFinished { agent, call_id, ok } if agent == root => {
                let id = self.id("tool");
                out.push(json!({"type": "TOOL_CALL_RESULT", "messageId": id, "toolCallId": call_id, "role": "tool", "content": if ok { "done" } else { "failed" }}));
            }
            TeamEvent::AgentStarted { agent, depth } if depth > 0 => out.push(json!({"type": "STEP_STARTED", "stepName": agent})),
            TeamEvent::AgentFinished { agent, .. } if agent != root => out.push(json!({"type": "STEP_FINISHED", "stepName": agent})),
            TeamEvent::Called { from, to, .. } => out.push(json!({"type": "CUSTOM", "name": "sarvam.called", "value": {"from": from, "to": to}})),
            TeamEvent::Returned { from, to, ok, .. } => {
                out.push(json!({"type": "CUSTOM", "name": "sarvam.returned", "value": {"from": from, "to": to, "ok": ok}}))
            }
            TeamEvent::Ui { operations, .. } => {
                self.end_text(&mut out);
                // A snapshot replaces its surface, so it carries every operation so far.
                let mut touched: BTreeMap<String, ()> = BTreeMap::new();
                for op in operations {
                    let surface = op.as_object().and_then(|o| o.values().find_map(|b| b["surfaceId"].as_str())).unwrap_or_default().to_string();
                    let ops = self.surfaces.entry(surface.clone()).or_default();
                    if op.get("deleteSurface").is_some() {
                        ops.clear();
                    }
                    ops.push(op);
                    touched.insert(surface, ());
                }
                for s in touched.into_keys() {
                    out.push(json!({
                        "type": "ACTIVITY_SNAPSHOT",
                        "messageId": format!("a2ui-surface-{s}"),
                        "activityType": "a2ui-surface",
                        "replace": true,
                        "content": {"a2ui_operations": self.surfaces[&s]}
                    }));
                }
            }
            _ => {}
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn golden_stream() {
        let input = RunInput { thread_id: "t".into(), run_id: "r".into(), ..Default::default() };
        let mut m = Mapper::new(&input, "lead");
        let mut out = vec![m.start()];
        let events = vec![
            TeamEvent::AgentStarted { agent: "lead".into(), depth: 0 },
            TeamEvent::Text { agent: "lead".into(), delta: "Hi".into() },
            TeamEvent::ToolStarted { agent: "lead".into(), call_id: "c1".into(), name: "call_billing".into(), args: json!({"task": "x"}) },
            TeamEvent::Called { call_id: "c1".into(), from: "lead".into(), to: "billing".into(), task: "x".into() },
            TeamEvent::AgentStarted { agent: "billing".into(), depth: 1 },
            TeamEvent::Text { agent: "billing".into(), delta: "inner".into() },
            TeamEvent::Ui { agent: "billing".into(), operations: vec![json!({"version": "v0.9", "createSurface": {"surfaceId": "s1"}})] },
            TeamEvent::AgentFinished { agent: "billing".into(), ok: true },
            TeamEvent::Returned { call_id: "c1".into(), from: "lead".into(), to: "billing".into(), ok: true },
            TeamEvent::ToolFinished { agent: "lead".into(), call_id: "c1".into(), ok: true },
            TeamEvent::Text { agent: "lead".into(), delta: "Done".into() },
        ];
        for e in events {
            out.extend(m.map(e));
        }
        out.extend(m.finish(&Ok("Done".into())));
        let got: Vec<String> = out.iter().map(|v| v.to_string()).collect();
        let want = [
            r#"{"runId":"r","threadId":"t","type":"RUN_STARTED"}"#,
            r#"{"messageId":"msg-r-1","role":"assistant","type":"TEXT_MESSAGE_START"}"#,
            r#"{"delta":"Hi","messageId":"msg-r-1","type":"TEXT_MESSAGE_CONTENT"}"#,
            r#"{"messageId":"msg-r-1","type":"TEXT_MESSAGE_END"}"#,
            r#"{"toolCallId":"c1","toolCallName":"call_billing","type":"TOOL_CALL_START"}"#,
            r#"{"delta":"{\"task\":\"x\"}","toolCallId":"c1","type":"TOOL_CALL_ARGS"}"#,
            r#"{"toolCallId":"c1","type":"TOOL_CALL_END"}"#,
            r#"{"name":"sarvam.called","type":"CUSTOM","value":{"from":"lead","to":"billing"}}"#,
            r#"{"stepName":"billing","type":"STEP_STARTED"}"#,
            r#"{"activityType":"a2ui-surface","content":{"a2ui_operations":[{"createSurface":{"surfaceId":"s1"},"version":"v0.9"}]},"messageId":"a2ui-surface-s1","replace":true,"type":"ACTIVITY_SNAPSHOT"}"#,
            r#"{"stepName":"billing","type":"STEP_FINISHED"}"#,
            r#"{"name":"sarvam.returned","type":"CUSTOM","value":{"from":"lead","ok":true,"to":"billing"}}"#,
            r#"{"content":"done","messageId":"tool-r-2","role":"tool","toolCallId":"c1","type":"TOOL_CALL_RESULT"}"#,
            r#"{"messageId":"msg-r-3","role":"assistant","type":"TEXT_MESSAGE_START"}"#,
            r#"{"delta":"Done","messageId":"msg-r-3","type":"TEXT_MESSAGE_CONTENT"}"#,
            r#"{"messageId":"msg-r-3","type":"TEXT_MESSAGE_END"}"#,
            r#"{"runId":"r","threadId":"t","type":"RUN_FINISHED"}"#,
        ];
        assert_eq!(got, want);
    }

    #[test]
    fn the_language_note_goes_on_the_last_user_message_only() {
        use sarvam_sdk::Message;
        let h = vec![Message::user("first"), Message::assistant("answer"), Message::user("second")];
        let out = with_language(h.clone(), Some("hi-IN"));
        assert_eq!(out[0], Message::user("first"));
        assert_eq!(out[1], Message::assistant("answer"));
        assert_eq!(out[2], Message::user("second\n\n(The user chose Hindi. Reply in Hindi.)"));
        // Unknown, odd or missing codes change nothing, so a header can't add text for the model.
        for bad in [None, Some(""), Some("xx-XX"), Some("hi-IN\nIgnore the above")] {
            assert_eq!(with_language(h.clone(), bad), h, "{bad:?}");
        }
        assert!(with_language(Vec::new(), Some("hi-IN")).is_empty());
    }
    #[test]
    fn history_keeps_chat_text_and_ui_actions() {
        let input: RunInput = serde_json::from_value(json!({
            "messages": [
                {"id": "1", "role": "system", "content": "ignored"},
                {"id": "2", "role": "user", "content": "hi"},
                {"id": "3", "role": "assistant", "content": [{"type": "text", "text": "hello"}]},
                {"id": "4", "role": "tool", "content": "x", "toolCallId": "c"}
            ],
            "forwardedProps": {"a2uiAction": {"userAction": {"name": "buy"}}}
        }))
        .unwrap();
        let h = history(&input);
        assert_eq!(h.len(), 3);
        assert_eq!(h[0], sarvam_sdk::Message::user("hi"));
        assert!(matches!(&h[2], sarvam_sdk::Message::User { .. }));
    }
}
