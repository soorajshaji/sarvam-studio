use axum::body::Body;
use axum::http::{Request, StatusCode};
use sarvam_studio_core::store::Store;
use sarvam_studio_core::Team;
use sarvam_studio_server::headless::{router, Headless};
use tower::ServiceExt;

const TEAM: &str = "version: 1\nname: Solo\nagents:\n- id: lead\n  kind: orchestrator\n  model: sarvam-105b\n";

async fn setup(auth: Option<&str>) -> (tempfile::TempDir, sarvam_mock::MockServer, axum::Router) {
    let dir = tempfile::tempdir().unwrap();
    let mock = sarvam_mock::MockServer::start(sarvam_mock::MockConfig { latency_ms: 0 }).await;
    let st = Headless::new(Team::load(TEAM).unwrap(), dir.path().to_path_buf(), "dev".into(), Some(mock.base_url.clone()), auth.map(String::from));
    (dir, mock, router(st))
}

fn post(uri: &str, body: &str, bearer: Option<&str>) -> Request<Body> {
    let mut b = Request::builder().method("POST").uri(uri).header("content-type", "application/json");
    if let Some(t) = bearer {
        b = b.header("authorization", format!("Bearer {t}"));
    }
    b.body(Body::from(body.to_string())).unwrap()
}

async fn text(r: axum::response::Response) -> String {
    String::from_utf8(axum::body::to_bytes(r.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap()
}

#[tokio::test]
async fn ping_and_invocations() {
    let (_d, _m, app) = setup(None).await;
    let r = app.clone().oneshot(Request::builder().uri("/ping").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert!(text(r).await.contains("Healthy"));

    let r = app.clone().oneshot(post("/invocations", r#"{"prompt":"hello"}"#, None)).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let v: serde_json::Value = serde_json::from_str(&text(r).await).unwrap();
    assert!(v["answer"].as_str().is_some_and(|a| !a.is_empty()), "{v}");

    let r = app.clone().oneshot(post("/invocations", r#"{"messages":[{"role":"user","content":"hi"}]}"#, None)).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);

    for body in ["{}", "not json", r#"{"prompt":"  "}"#] {
        let r = app.clone().oneshot(post("/invocations", body, None)).await.unwrap();
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "{body}");
    }
}

#[tokio::test]
async fn agui_streams() {
    let (_d, _m, app) = setup(None).await;
    let body = r#"{"threadId":"t1","runId":"r1","messages":[{"id":"1","role":"user","content":"hello"}],"tools":[],"context":[],"state":{},"forwardedProps":{}}"#;
    let r = app.oneshot(post("/agui", body, None)).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let t = text(r).await;
    assert!(t.contains("RUN_STARTED") && t.contains("RUN_FINISHED"), "{t}");
}

#[tokio::test]
async fn bearer_token_guards_everything_but_ping() {
    let (_d, _m, app) = setup(Some("s3cret")).await;
    let r = app.clone().oneshot(Request::builder().uri("/ping").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    for t in [None, Some("wrong")] {
        let r = app.clone().oneshot(post("/invocations", r#"{"prompt":"hi"}"#, t)).await.unwrap();
        assert_eq!(r.status(), StatusCode::UNAUTHORIZED);
    }
    let r = app.oneshot(post("/invocations", r#"{"prompt":"hi"}"#, Some("s3cret"))).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
}

#[test]
fn export_writes_a_runnable_folder() {
    let home = tempfile::tempdir().unwrap();
    let yaml = "version: 1\nname: Desk\nagents:\n- id: lead\n  kind: orchestrator\n  model: sarvam-105b\n  skills: [greet]\n  mcp:\n  - server: echo\n  - server: remote\n    url: https://example.com/mcp\n    token: keychain:my-token\n";
    Store::new(home.path()).save("desk", yaml).unwrap();
    std::fs::write(home.path().join("mcp.json"), r#"{"mcpServers":{"echo":{"command":"echo"},"other":{"command":"x"}}}"#).unwrap();
    std::fs::create_dir_all(home.path().join("skills/greet")).unwrap();
    std::fs::write(home.path().join("skills/greet/SKILL.md"), "---\nname: greet\n---\nhi").unwrap();
    let exe = home.path().join("fake-exe");
    std::fs::write(&exe, "bin").unwrap();

    let out = home.path().join("out");
    let done = sarvam_studio_core::export::export(home.path(), "desk", &exe, &out, &[], &|_| {}).unwrap();
    let other: Vec<_> = done.notes.iter().filter(|n| !n.starts_with("No image for") && !n.starts_with("This team starts MCP servers")).collect();
    assert!(other.is_empty(), "{other:?}");
    for f in ["team.yml", "mcp.json", "skills/greet/SKILL.md", ".env.example", "run.ps1", "run.sh", "run-container.ps1", "run-container.sh", "README.md", sarvam_studio_core::export::EXE] {
        assert!(out.join(f).exists(), "{f}");
    }
    let mcp = std::fs::read_to_string(out.join("mcp.json")).unwrap();
    assert!(mcp.contains("echo") && !mcp.contains("other"));
    let env = std::fs::read_to_string(out.join(".env.example")).unwrap();
    assert!(env.contains("SARVAM_API_KEY=") && env.contains("SARVAM_TOKEN_MY_TOKEN="), "{env}");
    // A second export into a non-empty folder is refused.
    assert!(sarvam_studio_core::export::export(home.path(), "desk", &exe, &out, &[], &|_| {}).is_err());
    // The exported team file loads.
    Team::load(&std::fs::read_to_string(out.join("team.yml")).unwrap()).unwrap();
}

const THREE: &str = "version: 1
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

/// orchestrator -> sub-orchestrator -> agent works in an exported team.
#[tokio::test]
async fn exported_team_calls_through_a_sub_orchestrator() {
    let home = tempfile::tempdir().unwrap();
    Store::new(home.path()).save("desk", THREE).unwrap();
    let exe = home.path().join("fake-exe");
    std::fs::write(&exe, "bin").unwrap();
    let out = home.path().join("out");
    sarvam_studio_core::export::export(home.path(), "desk", &exe, &out, &[], &|_| {}).unwrap();

    let mock = sarvam_mock::MockServer::start(sarvam_mock::MockConfig { latency_ms: 0 }).await;
    let team = Team::load(&std::fs::read_to_string(out.join("team.yml")).unwrap()).unwrap();
    let app = router(Headless::new(team, out.clone(), "dev".into(), Some(mock.base_url.clone()), None));
    let body = r#"{"threadId":"t","runId":"r","messages":[{"id":"1","role":"user","content":"call_desk call_billing hi"}]}"#;
    let r = app.oneshot(post("/agui", body, None)).await.unwrap();
    let t = text(r).await;
    assert!(t.contains("call_desk") && t.contains("call_billing"), "{t}");
}