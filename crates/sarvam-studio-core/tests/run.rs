use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use sarvam_sdk::{Message, SarvamClient};
use sarvam_studio_core::mcp::{McpPool, Tokens};
use sarvam_studio_core::{LinkResolver, Linked, Limits, Runner, Team, TeamEvent};
use tokio_util::sync::CancellationToken;

const TEAM: &str = "version: 1
name: Desk
agents:
- id: lead
  kind: orchestrator
  model: sarvam-105b
  calls:
  - to: desk
    when: Orders.
- id: desk
  kind: sub_orchestrator
  model: sarvam-105b
  calls:
  - to: billing
    when: Money.
- id: billing
  kind: agent
  model: sarvam-105b
";

struct NoTokens;
impl Tokens for NoTokens {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Ok(Some("SECRET-123".into()))
    }
}

async fn runner(team: &str, limits: Limits, latency: u64) -> (sarvam_mock::MockServer, Runner) {
    let mock = sarvam_mock::MockServer::start(sarvam_mock::MockConfig { latency_ms: latency }).await;
    let client = SarvamClient::builder().api_key("dev").base_url(&mock.base_url).build().unwrap();
    let team = Team::load(team).unwrap();
    let mcp = Arc::new(McpPool::new(BTreeMap::new(), Arc::new(NoTokens)));
    (mock, Runner::new(client, "desk-team", team, mcp, vec![], limits))
}

/// Teams in memory, as Studio's deployed teams.
struct MemLinks(BTreeMap<String, String>);
impl LinkResolver for MemLinks {
    fn load(&self, id: &str) -> Result<Linked, String> {
        let yaml = self.0.get(id).ok_or_else(|| format!("no team '{id}'"))?;
        Ok(Linked { team: Team::load(yaml).unwrap(), mcp: Arc::new(McpPool::new(BTreeMap::new(), Arc::new(NoTokens))), skills: vec![] })
    }
}

const FRONT: &str = "version: 1
name: Front
agents:
- id: lead
  kind: orchestrator
  model: sarvam-105b
  calls:
  - to: helper
- id: helper
  kind: agent
  model: sarvam-105b
  calls:
  - to: booking
- id: booking
  kind: team
  name: Booking
  link:
    team: booking
";

const BOOKING: &str = "version: 1
name: Booking
agents:
- id: lead
  kind: orchestrator
  model: sarvam-105b
  calls:
  - to: back
- id: back
  kind: team
  link:
    team: front
";

fn linked(front: &str, teams: &[(&str, &str)]) -> impl std::future::Future<Output = (sarvam_mock::MockServer, Runner)> {
    let (front, teams) = (front.to_string(), teams.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect::<BTreeMap<_, _>>());
    async move {
        let (m, mut r) = runner(&front, Limits::default(), 0).await;
        r.id = "front".into();
        r.links = Arc::new(MemLinks(teams));
        (m, r)
    }
}

#[tokio::test]
async fn agents_hand_work_to_linked_teams_in_process() {
    let (_m, r) = linked(FRONT, &[("booking", BOOKING)]).await;
    let (ev, sink) = recorder();
    // lead > helper > booking (its orchestrator) and then booking/lead > back, which links to front: a loop.
    let out = r.run(vec![Message::user("call_helper call_booking call_back hi")], CancellationToken::new(), sink).await.unwrap();
    assert!(!out.is_empty());
    let ev = ev.lock().unwrap();
    assert_eq!(chain(&ev), vec!["lead>helper", "helper>booking", "booking/lead>booking/back"]);
    assert!(ev.iter().any(|e| matches!(e, TeamEvent::AgentStarted { agent, depth: 2 } if agent == "booking/lead")));
    assert!(ev.iter().any(|e| matches!(e, TeamEvent::Returned { to, ok: false, .. } if to == "booking/back")), "the link back to front is refused");
    assert!(ev.iter().any(|e| matches!(e, TeamEvent::Returned { to, ok: true, .. } if to == "booking")));
}

#[tokio::test]
async fn depth_limit_spans_linked_teams() {
    let (_m, mut r) = linked(FRONT, &[("booking", BOOKING)]).await;
    r.limits.max_depth = 2;
    let (ev, sink) = recorder();
    r.run(vec![Message::user("call_helper call_booking hi")], CancellationToken::new(), sink).await.unwrap();
    {
        let ev = ev.lock().unwrap();
        assert!(ev.iter().any(|e| matches!(e, TeamEvent::Returned { to, ok: true, .. } if to == "booking")));
        assert!(!ev.iter().any(|e| matches!(e, TeamEvent::AgentStarted { agent, .. } if agent.starts_with("booking/back"))));
    }
    let (_m, mut r) = linked(FRONT, &[("booking", BOOKING)]).await;
    r.limits.max_depth = 1;
    let (ev, sink) = recorder();
    r.run(vec![Message::user("call_helper call_booking hi")], CancellationToken::new(), sink).await.unwrap();
    assert!(!ev.lock().unwrap().iter().any(|e| matches!(e, TeamEvent::AgentStarted { agent, .. } if agent == "booking/lead")));
}

#[tokio::test]
async fn linked_teams_with_a_url_are_called_over_http() {
    use axum::{routing::post, Json, Router};
    let seen = Arc::new(Mutex::new(Vec::<(Option<String>, serde_json::Value)>::new()));
    let s = seen.clone();
    let app = Router::new().route(
        "/a/b/invocations",
        post(move |h: axum::http::HeaderMap, Json(v): Json<serde_json::Value>| {
            let s = s.clone();
            async move {
                s.lock().unwrap().push((h.get("authorization").and_then(|v| v.to_str().ok()).map(String::from), v));
                Json(serde_json::json!({"answer": "from booking"}))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}/a/b/", listener.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let front = FRONT.replace("    team: booking\n", &format!("    team: booking\n    url: {url}\n    token: keychain:booking\n"));
    let (_m, r) = linked(&front, &[]).await;
    let (ev, sink) = recorder();
    r.run(vec![Message::user("call_helper call_booking hi")], CancellationToken::new(), sink).await.unwrap();
    assert!(ev.lock().unwrap().iter().any(|e| matches!(e, TeamEvent::Returned { to, ok: true, .. } if to == "booking")));
    {
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        assert_eq!(seen[0].0.as_deref(), Some("Bearer SECRET-123"));
        assert!(seen[0].1["prompt"].as_str().is_some_and(|p| !p.is_empty()));
    }

    let err = sarvam_studio_core::run::invoke_url("http://127.0.0.1:1", None, "x").await.unwrap_err();
    assert!(err.contains("couldn't reach"), "{err}");
}

fn recorder() -> (Arc<Mutex<Vec<TeamEvent>>>, sarvam_studio_core::Sink) {
    let ev = Arc::new(Mutex::new(Vec::new()));
    let e = ev.clone();
    (ev, Arc::new(move |x| e.lock().unwrap().push(x)))
}

fn chain(ev: &[TeamEvent]) -> Vec<String> {
    ev.iter()
        .filter_map(|e| match e {
            TeamEvent::Called { from, to, .. } => Some(format!("{from}>{to}")),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn three_levels_complete_in_call_order() {
    let (_m, r) = runner(TEAM, Limits::default(), 0).await;
    let (ev, sink) = recorder();
    let out = r.run(vec![Message::user("call_desk call_billing hi")], CancellationToken::new(), sink).await.unwrap();
    assert!(out.contains("call_desk"), "{out}");
    let ev = ev.lock().unwrap();
    assert_eq!(chain(&ev), vec!["lead>desk", "desk>billing"]);
    assert!(ev.iter().any(|e| matches!(e, TeamEvent::Returned { to, ok: true, .. } if to == "billing")));
}

#[tokio::test]
async fn agents_can_call_sub_orchestrators() {
    let team = TEAM.replace("  kind: orchestrator\n  model: sarvam-105b\n  calls:\n  - to: desk", "  kind: orchestrator\n  model: sarvam-105b\n  calls:\n  - to: front\n- id: front\n  kind: agent\n  model: sarvam-105b\n  calls:\n  - to: desk");
    let (_m, r) = runner(&team, Limits::default(), 0).await;
    let (ev, sink) = recorder();
    r.run(vec![Message::user("call_front call_desk call_billing hi")], CancellationToken::new(), sink).await.unwrap();
    assert_eq!(chain(&ev.lock().unwrap()), vec!["lead>front", "front>desk", "desk>billing"]);
}

#[tokio::test]
async fn only_threads_allow_calls() {
    let (_m, r) = runner(TEAM, Limits::default(), 0).await;
    let (ev, sink) = recorder();
    r.run(vec![Message::user("call_billing hi")], CancellationToken::new(), sink).await.unwrap();
    assert!(chain(&ev.lock().unwrap()).is_empty(), "lead has no thread to billing");
}

#[tokio::test]
async fn depth_and_call_limits_hold() {
    for limits in [Limits { max_depth: 1, ..Limits::default() }, Limits { max_calls: 1, ..Limits::default() }] {
        let (_m, r) = runner(TEAM, limits, 0).await;
        let (ev, sink) = recorder();
        r.run(vec![Message::user("call_desk call_billing hi")], CancellationToken::new(), sink).await.unwrap();
        let ev = ev.lock().unwrap();
        assert_eq!(chain(&ev), vec!["lead>desk"], "{limits:?}");
        assert!(ev.iter().any(|e| matches!(e, TeamEvent::ToolFinished { agent, ok: false, .. } if agent == "desk")));
    }
}

#[tokio::test]
async fn stop_cancels_the_children() {
    let (_m, r) = runner(TEAM, Limits::default(), 20).await;
    let cancel = CancellationToken::new();
    let (c, ev) = (cancel.clone(), Arc::new(Mutex::new(Vec::new())));
    let e = ev.clone();
    let sink: sarvam_studio_core::Sink = Arc::new(move |x: TeamEvent| {
        if matches!(&x, TeamEvent::AgentStarted { agent, .. } if agent == "billing") {
            c.cancel();
        }
        e.lock().unwrap().push(x);
    });
    let err = r.run(vec![Message::user("call_desk call_billing hi")], cancel, sink).await.unwrap_err();
    assert_eq!(err, "stopped");
    let ev = ev.lock().unwrap();
    assert!(ev.iter().any(|e| matches!(e, TeamEvent::AgentStarted { agent, .. } if agent == "billing")));
    assert!(!ev.iter().any(|e| matches!(e, TeamEvent::Returned { ok: true, .. } | TeamEvent::AgentFinished { ok: true, .. })));
}

#[tokio::test]
async fn each_agent_sees_only_its_own_mcp_servers() {
    let exe = sarvam_agent_kit::mcp::manager::mcp_echo_path();
    let team = format!(
        "version: 1
name: Tools
agents:
- id: lead
  kind: orchestrator
  model: sarvam-105b
  calls:
  - to: maths
  - to: plain
- id: maths
  kind: agent
  model: sarvam-105b
  mcp:
  - server: echo
    command: '{}'
    token: keychain:echo-token
- id: plain
  kind: agent
  model: sarvam-105b
",
        exe.display()
    );
    let (_m, r) = runner(&team, Limits::default(), 0).await;
    let names = |id: &str| {
        let (pool, a) = (r.mcp.clone(), r.team.agent(id).unwrap().clone());
        async move { pool.tools_for(&a).await.unwrap().iter().map(|t| t.name().to_string()).collect::<Vec<_>>() }
    };
    let mut maths = names("maths").await;
    maths.sort();
    assert_eq!(maths, vec!["echo__add", "echo__echo"]);
    assert!(names("plain").await.is_empty());

    let pool = r.mcp.clone();
    let (ev, sink) = recorder();
    r.run(vec![Message::user("call_maths add")], CancellationToken::new(), sink).await.unwrap();
    {
        let ev = ev.lock().unwrap();
        assert!(ev.iter().any(|e| matches!(e, TeamEvent::ToolStarted { agent, name, .. } if agent == "maths" && name == "echo__add")));
        let all = serde_json::to_string(&*ev).unwrap();
        assert!(!all.contains("SECRET-123"), "tokens never reach the events");
    }
    pool.shutdown().await;
}

#[tokio::test]
async fn mcp_url_servers_get_the_bearer_and_custom_headers() {
    use axum::{routing::post, Router};
    let seen = Arc::new(Mutex::new(Vec::<axum::http::HeaderMap>::new()));
    let s = seen.clone();
    // Records the handshake's headers, then refuses it.
    let app = Router::new().route(
        "/mcp",
        post(move |h: axum::http::HeaderMap| {
            let s = s.clone();
            async move {
                s.lock().unwrap().push(h);
                axum::http::StatusCode::SERVICE_UNAVAILABLE
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}/mcp", listener.local_addr().unwrap().port());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });

    let team = format!(
        "version: 1\nname: H\nagents:\n- id: lead\n  kind: orchestrator\n  model: m\n  mcp:\n  - server: crm\n    url: {url}\n    token: keychain:crm\n    headers:\n      X-Api-Key: keychain:crm-key\n"
    );
    let (_m, r) = runner(&team, Limits::default(), 0).await;
    let a = r.team.agent("lead").unwrap().clone();
    assert!(r.mcp.tools_for(&a).await.is_err(), "the stub refuses the handshake");
    let seen = seen.lock().unwrap();
    let h = seen.first().expect("the server was called");
    assert_eq!(h["x-api-key"], "SECRET-123");
    assert_eq!(h["authorization"], "Bearer SECRET-123");
}
