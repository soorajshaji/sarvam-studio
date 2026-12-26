use std::sync::Arc;

use axum::body::Body;
use axum::http::{Request, StatusCode};
use sarvam_studio_core::mcp::Tokens;
use sarvam_studio_core::store::Store;
use sarvam_studio_server::{app, Config};
use tower::ServiceExt;

const TEAM: &str = "version: 1\nname: Solo\nagents:\n- id: lead\n  kind: orchestrator\n  model: sarvam-105b\n";

struct None_;
impl Tokens for None_ {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
}

async fn setup() -> (tempfile::TempDir, sarvam_mock::MockServer, axum::Router, String) {
    let home = tempfile::tempdir().unwrap();
    let store = Store::new(home.path());
    store.save("solo", TEAM).unwrap();
    let key = store.deploy("solo").unwrap();
    let mock = sarvam_mock::MockServer::start(sarvam_mock::MockConfig { latency_ms: 0 }).await;
    let cfg = Config {
        home: home.path().to_path_buf(),
        port: 4000,
        api_key: Some("dev".into()),
        base_url: Some(mock.base_url.clone()),
        tokens: Arc::new(None_),
    };
    (home, mock, app(cfg), key)
}

fn req(method: &str, uri: &str, host: &str, origin: Option<&str>, body: &str) -> Request<Body> {
    let mut b = Request::builder().method(method).uri(uri).header("host", host).header("content-type", "application/json");
    if let Some(o) = origin {
        b = b.header("origin", o);
    }
    b.body(Body::from(body.to_string())).unwrap()
}

async fn text(r: axum::response::Response) -> String {
    String::from_utf8(axum::body::to_bytes(r.into_body(), usize::MAX).await.unwrap().to_vec()).unwrap()
}

#[tokio::test]
async fn health_reports_the_version() {
    let (_h, _m, app, _key) = setup().await;
    let r = app.oneshot(req("GET", "/health", "127.0.0.1:4000", None, "")).await.unwrap();
    let v: serde_json::Value = serde_json::from_str(&text(r).await).unwrap();
    assert_eq!(v["version"], sarvam_studio_core::VERSION);
    assert!(!sarvam_studio_core::VERSION.is_empty());
}

#[tokio::test]
async fn only_this_pc_with_the_key_gets_in() {
    let (_h, _m, app, key) = setup().await;
    let info = format!("/a/solo/{key}/info");
    let ok = app.clone().oneshot(req("GET", &info, "127.0.0.1:4000", None, "")).await.unwrap();
    assert_eq!(ok.status(), StatusCode::OK);
    assert_eq!(ok.headers()["referrer-policy"], "no-referrer");
    assert!(text(ok).await.contains("Solo"));
    for (uri, host, origin) in [
        (info.as_str(), "evil.example:4000", None),
        (info.as_str(), "127.0.0.1:4000", Some("https://evil.example")),
        ("/a/solo/wrongkey/info", "127.0.0.1:4000", None),
        ("/a/nope/x/info", "localhost:4000", None),
    ] {
        let r = app.clone().oneshot(req("GET", uri, host, origin, "")).await.unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN, "{uri} {host} {origin:?}");
    }
}

#[tokio::test]
async fn agui_run_streams_events() {
    let (_h, _m, app, key) = setup().await;
    let body = r#"{"threadId":"t1","runId":"r1","messages":[{"id":"1","role":"user","content":"hello"}],"tools":[],"context":[],"state":{},"forwardedProps":{}}"#;
    let r = app
        .clone()
        .oneshot(req("POST", &format!("/a/solo/{key}/agui"), "127.0.0.1:4000", Some("http://127.0.0.1:4000"), body))
        .await
        .unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let sse = text(r).await;
    let types: Vec<&str> = sse.lines().filter_map(|l| l.strip_prefix("data: ")).filter_map(|d| d.split("\"type\":\"").nth(1)?.split('"').next()).collect();
    assert_eq!(types.first(), Some(&"RUN_STARTED"));
    assert_eq!(types.last(), Some(&"RUN_FINISHED"));
    assert!(types.contains(&"TEXT_MESSAGE_CONTENT"), "{sse}");
}

#[tokio::test]
async fn bad_a2ui_goes_back_to_the_model() {
    let (_h, _m, app, key) = setup().await;
    // The mock calls render_ui with empty operations, which is refused.
    let body = r#"{"threadId":"t","runId":"r","messages":[{"id":"1","role":"user","content":"render_ui"}]}"#;
    let r = app.oneshot(req("POST", &format!("/a/solo/{key}/agui"), "127.0.0.1:4000", None, body)).await.unwrap();
    let sse = text(r).await;
    assert!(!sse.contains("ACTIVITY_SNAPSHOT"));
    assert!(sse.contains("RUN_FINISHED"), "{sse}");
}

#[tokio::test]
async fn invocations_answer_and_run_linked_deployed_teams() {
    let (home, _m, app, key) = setup().await;
    let r = app.clone().oneshot(req("POST", &format!("/a/solo/{key}/invocations"), "127.0.0.1:4000", None, r#"{"prompt":"hello"}"#)).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    assert!(text(r).await.contains("\"answer\""));
    let r = app.clone().oneshot(req("POST", "/a/solo/wrong/invocations", "127.0.0.1:4000", None, r#"{"prompt":"hello"}"#)).await.unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let r = app.clone().oneshot(req("POST", &format!("/a/solo/{key}/invocations"), "127.0.0.1:4000", None, "{}")).await.unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);

    // front > solo (a linked team, in this server).
    let store = Store::new(home.path());
    let front = "version: 1\nname: Front\nagents:\n- id: lead\n  kind: orchestrator\n  model: sarvam-105b\n  calls:\n  - to: solo\n- id: solo\n  kind: team\n  link:\n    team: solo\n";
    assert!(store.save("front", front).unwrap().is_empty());
    let (fkey, linked) = store.deploy_with_links("front").unwrap();
    assert_eq!(linked, vec!["solo"]);
    let body = r#"{"threadId":"t","runId":"r","messages":[{"id":"1","role":"user","content":"call_solo hi"}]}"#;
    let sse = text(app.oneshot(req("POST", &format!("/a/front/{fkey}/agui"), "127.0.0.1:4000", None, body)).await.unwrap()).await;
    assert!(sse.contains("\"stepName\":\"solo/lead\""), "{sse}");
    assert!(sse.contains("sarvam.returned") || sse.contains("\"ok\":true"), "{sse}");
}
