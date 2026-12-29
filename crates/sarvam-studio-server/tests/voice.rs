//! Spoken replies and the language hint, against a fake `/text-to-speech`.
use std::sync::{Arc, Mutex};
use axum::body::Body;
use axum::extract::State;
use axum::http::{Request, StatusCode};
use axum::routing::post;
use axum::{Json, Router};
use sarvam_studio_core::mcp::Tokens;
use sarvam_studio_core::store::Store;
use sarvam_studio_server::{app, Config};
use serde_json::{json, Value};
use tower::ServiceExt;

const PLAIN: &str = "version: 1\nname: Solo\nagents:\n- id: lead\n  kind: orchestrator\n  model: sarvam-105b\n";
const VOICE: &str = "version: 1\nname: Solo\nchat:\n  languages:\n  - en-IN\n  - hi-IN\n  voice:\n    input: true\n    output: true\n    speaker: anushka\nagents:\n- id: lead\n  kind: orchestrator\n  model: sarvam-105b\n";
type Seen = Arc<Mutex<Vec<Value>>>;
struct None_;
impl Tokens for None_ {
    fn get(&self, _: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
}
/// A Sarvam that only speaks: records each request and answers with one audio.
async fn fake_sarvam() -> (String, Seen) {
    async fn speak(State(seen): State<Seen>, Json(v): Json<Value>) -> Json<Value> {
        seen.lock().unwrap().push(v);
        Json(json!({"request_id": "r", "audios": ["QUJD"]}))
    }
    // Records the upload and answers with a fixed transcript, or none if the audio says SILENCE.
    async fn hear(State(seen): State<Seen>, body: axum::body::Bytes) -> Json<Value> {
        let s = String::from_utf8_lossy(&body).to_string();
        let transcript = if s.contains("SILENCE") { "" } else { "नमस्ते दुनिया" };
        seen.lock().unwrap().push(json!({"multipart": s}));
        Json(json!({"request_id": "r", "transcript": transcript, "language_code": "hi-IN"}))
    }
    let seen: Seen = Arc::default();
    let router = Router::new().route("/text-to-speech", post(speak)).route("/speech-to-text", post(hear)).with_state(seen.clone());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    (url, seen)
}
async fn setup(team: &str) -> (tempfile::TempDir, Router, String, Seen) {
    let home = tempfile::tempdir().unwrap();
    let store = Store::new(home.path());
    store.save("solo", team).unwrap();
    let key = store.deploy("solo").unwrap();
    let (url, seen) = fake_sarvam().await;
    let cfg = Config { home: home.path().to_path_buf(), port: 4000, api_key: Some("dev".into()), base_url: Some(url), tokens: Arc::new(None_) };
    (home, app(cfg), key, seen)
}
fn post_json(uri: &str, body: &str) -> Request<Body> {
    Request::builder().method("POST").uri(uri).header("host", "127.0.0.1:4000").header("content-type", "application/json").body(Body::from(body.to_string())).unwrap()
}
async fn json_of(r: axum::response::Response) -> (StatusCode, Value) {
    let status = r.status();
    let bytes = axum::body::to_bytes(r.into_body(), usize::MAX).await.unwrap();
    (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
}

#[tokio::test]
async fn a_team_without_voice_says_no() {
    let (_h, app, key, seen) = setup(PLAIN).await;
    let (s, v) = json_of(app.oneshot(post_json(&format!("/a/solo/{key}/tts"), r#"{"text":"hi","language":"en-IN"}"#)).await.unwrap()).await;
    assert_eq!(s, StatusCode::FORBIDDEN);
    assert!(v["error"].as_str().unwrap().contains("doesn't speak"));
    assert!(seen.lock().unwrap().is_empty(), "nothing reached Sarvam");
}
#[tokio::test]
async fn a_reply_is_spoken_with_the_teams_voice() {
    let (_h, app, key, seen) = setup(VOICE).await;
    let r = app.oneshot(post_json(&format!("/a/solo/{key}/tts"), r###"{"text":"## Hello\n**Your** refund is [ready](https://x.example).","language":"hi-IN"}"###)).await.unwrap();
    let (s, v) = json_of(r).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["audio"], json!(["QUJD"]));
    assert_eq!(v["format"], "wav");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0]["text"], "Hello Your refund is ready.", "markdown is not spoken");
    assert_eq!(seen[0]["language_code"], "hi-IN");
    assert_eq!(seen[0]["speaker"], "anushka", "the voice comes from the team file");
}
#[tokio::test]
async fn long_replies_are_sent_in_pieces_and_the_caller_cannot_pick_the_voice() {
    let (_h, app, key, seen) = setup(VOICE).await;
    let text = "This is a sentence. ".repeat(200); // 4,000 characters
    let body = json!({"text": text, "language": "en-IN"}).to_string();
    let (s, v) = json_of(app.clone().oneshot(post_json(&format!("/a/solo/{key}/tts"), &body)).await.unwrap()).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    let seen_now = seen.lock().unwrap().clone();
    assert!(seen_now.len() >= 3, "{} calls", seen_now.len());
    assert!(seen_now.iter().all(|r| r["text"].as_str().unwrap().chars().count() <= 1500));
    assert_eq!(v["audio"].as_array().unwrap().len(), seen_now.len());
    // A `speaker` in the request is refused, so callers can't pick a pricier voice.
    let r = app.oneshot(post_json(&format!("/a/solo/{key}/tts"), r#"{"text":"hi","language":"en-IN","speaker":"x"}"#)).await.unwrap();
    assert_eq!(r.status(), StatusCode::BAD_REQUEST);
}
#[tokio::test]
async fn bad_requests_never_reach_sarvam() {
    let (_h, app, key, seen) = setup(VOICE).await;
    let uri = format!("/a/solo/{key}/tts");
    for (body, want) in [
        (r#"{"text":"hi","language":"fr-FR"}"#, StatusCode::BAD_REQUEST),
        (r#"{"text":"   ","language":"en-IN"}"#, StatusCode::BAD_REQUEST),
        (r#"{"text":"```code```","language":"en-IN"}"#, StatusCode::BAD_REQUEST),
        (r#"{"language":"en-IN"}"#, StatusCode::BAD_REQUEST),
        ("not json", StatusCode::BAD_REQUEST),
    ] {
        let r = app.clone().oneshot(post_json(&uri, body)).await.unwrap();
        assert_eq!(r.status(), want, "{body}");
    }
    let huge = json!({"text": "a".repeat(30_000), "language": "en-IN"}).to_string();
    assert_eq!(app.clone().oneshot(post_json(&uri, &huge)).await.unwrap().status(), StatusCode::PAYLOAD_TOO_LARGE);
    let long = json!({"text": "a".repeat(6_001), "language": "en-IN"}).to_string();
    assert_eq!(app.clone().oneshot(post_json(&uri, &long)).await.unwrap().status(), StatusCode::PAYLOAD_TOO_LARGE);
    assert!(seen.lock().unwrap().is_empty());
}
#[tokio::test]
async fn only_the_right_key_on_this_pc_can_speak() {
    let (_h, app, _key, seen) = setup(VOICE).await;
    let body = r#"{"text":"hi","language":"en-IN"}"#;
    let r = app.clone().oneshot(post_json("/a/solo/wrong/tts", body)).await.unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let mut other_host = post_json("/a/solo/wrong/tts", body);
    other_host.headers_mut().insert("host", "evil.example:4000".parse().unwrap());
    assert_eq!(app.oneshot(other_host).await.unwrap().status(), StatusCode::FORBIDDEN);
    assert!(seen.lock().unwrap().is_empty());
}
#[tokio::test]
async fn the_page_may_play_its_own_audio_and_nothing_else_loosened() {
    let (_h, app, key, _seen) = setup(VOICE).await;
    let r = app.oneshot(Request::builder().uri(format!("/a/solo/{key}/")).header("host", "127.0.0.1:4000").body(Body::empty()).unwrap()).await.unwrap();
    assert_eq!(r.status(), StatusCode::OK);
    let csp = r.headers()["content-security-policy"].to_str().unwrap().to_string();
    assert!(csp.contains("media-src 'self' blob:"), "{csp}");
    assert!(csp.contains("default-src 'self'") && csp.contains("connect-src 'self'") && !csp.split("; ").any(|d| d.split(' ').any(|s| s == "'unsafe-eval'")), "{csp}");
}
#[tokio::test]
async fn tts_wants_json() {
    let (_h, app, key, _seen) = setup(VOICE).await;
    let mut r = post_json(&format!("/a/solo/{key}/tts"), r#"{"text":"hi","language":"en-IN"}"#);
    r.headers_mut().insert("content-type", "text/plain".parse().unwrap());
    assert_eq!(app.oneshot(r).await.unwrap().status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
}
#[tokio::test]
async fn info_tells_the_page_what_it_may_show_and_nothing_more() {
    let (_h, app, key, _seen) = setup(VOICE).await;
    let r = app.clone().oneshot(Request::builder().uri(format!("/a/solo/{key}/info")).header("host", "127.0.0.1:4000").body(Body::empty()).unwrap()).await.unwrap();
    let (s, v) = json_of(r).await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["chat"]["voice"], json!({"input": true, "output": true}));
    assert_eq!(v["chat"]["languages"], json!([{"code": "en-IN", "name": "English"}, {"code": "hi-IN", "name": "Hindi"}]));
    assert!(!v.to_string().contains("anushka"), "the speaker is not sent to the browser");
    // A team with no settings reports none.
    let (_h2, app2, key2, _s2) = setup(PLAIN).await;
    let r = app2.oneshot(Request::builder().uri(format!("/a/solo/{key2}/info")).header("host", "127.0.0.1:4000").body(Body::empty()).unwrap()).await.unwrap();
    let (_, v) = json_of(r).await;
    assert!(v["chat"].is_null());
}

#[tokio::test]
async fn an_exported_team_speaks_behind_its_bearer_token() {
    use sarvam_studio_core::Team;
    use sarvam_studio_server::headless::{router, Headless};
    let (url, seen) = fake_sarvam().await;
    let dir = tempfile::tempdir().unwrap();
    let st = Headless::new(Team::load(VOICE).unwrap(), dir.path().to_path_buf(), "dev".into(), Some(url), Some("secret".into()));
    let app = router(st);
    let call = |token: Option<&str>| {
        let mut b = Request::builder().method("POST").uri("/tts").header("content-type", "application/json");
        if let Some(t) = token {
            b = b.header("authorization", format!("Bearer {t}"));
        }
        b.body(Body::from(r#"{"text":"Namaste.","language":"hi-IN"}"#)).unwrap()
    };
    assert_eq!(app.clone().oneshot(call(None)).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert_eq!(app.clone().oneshot(call(Some("wrong"))).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(seen.lock().unwrap().is_empty());
    let (s, v) = json_of(app.clone().oneshot(call(Some("secret"))).await.unwrap()).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["audio"], json!(["QUJD"]));
    assert_eq!(seen.lock().unwrap()[0]["speaker"], "anushka");
    // A team that doesn't speak says no here too.
    let plain = Headless::new(Team::load(PLAIN).unwrap(), dir.path().to_path_buf(), "dev".into(), None, None);
    let r = router(plain).oneshot(call(None)).await.unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
}
fn post_audio(uri: &str, content_type: &str, audio: Vec<u8>) -> Request<Body> {
    Request::builder().method("POST").uri(uri).header("host", "127.0.0.1:4000").header("content-type", content_type).body(Body::from(audio)).unwrap()
}
#[tokio::test]
async fn a_recording_becomes_text_in_the_language_heard() {
    let (_h, app, key, seen) = setup(VOICE).await;
    let r = app.oneshot(post_audio(&format!("/a/solo/{key}/stt"), "audio/webm;codecs=opus", b"fake-opus-bytes".to_vec())).await.unwrap();
    let (s, v) = json_of(r).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["text"], "नमस्ते दुनिया");
    assert_eq!(v["language"], "hi-IN");
    let seen = seen.lock().unwrap();
    assert_eq!(seen.len(), 1);
    let sent = seen[0]["multipart"].as_str().unwrap();
    assert!(sent.contains("clip.webm") && sent.contains("fake-opus-bytes"), "the audio is sent with a name Sarvam can read");
    assert!(sent.contains("unknown"), "the language is detected, not forced to the page's choice");
}
#[tokio::test]
async fn a_team_that_does_not_listen_says_no() {
    let speak_only = VOICE.replace("    input: true\n", "");
    for team in [PLAIN.to_string(), speak_only] {
        let (_h, app, key, seen) = setup(&team).await;
        let r = app.oneshot(post_audio(&format!("/a/solo/{key}/stt"), "audio/webm", b"x".to_vec())).await.unwrap();
        let (s, v) = json_of(r).await;
        assert_eq!(s, StatusCode::FORBIDDEN);
        assert!(v["error"].as_str().unwrap().contains("doesn't listen"));
        assert!(seen.lock().unwrap().is_empty(), "nothing reached Sarvam");
    }
}
#[tokio::test]
async fn bad_recordings_never_reach_sarvam() {
    let (_h, app, key, seen) = setup(VOICE).await;
    let uri = format!("/a/solo/{key}/stt");
    for (ct, body, want) in [
        ("text/plain", b"x".to_vec(), StatusCode::UNSUPPORTED_MEDIA_TYPE),
        ("application/json", b"{}".to_vec(), StatusCode::UNSUPPORTED_MEDIA_TYPE),
        ("audio/midi", b"x".to_vec(), StatusCode::UNSUPPORTED_MEDIA_TYPE),
        ("audio/webm", Vec::new(), StatusCode::BAD_REQUEST),
        ("audio/webm", vec![0u8; 1024 * 1024 + 1], StatusCode::PAYLOAD_TOO_LARGE),
    ] {
        let r = app.clone().oneshot(post_audio(&uri, ct, body)).await.unwrap();
        assert_eq!(r.status(), want, "{ct}");
    }
    // No content type at all.
    let r = app.clone().oneshot(Request::builder().method("POST").uri(&uri).header("host", "127.0.0.1:4000").body(Body::from("x")).unwrap()).await.unwrap();
    assert_eq!(r.status(), StatusCode::UNSUPPORTED_MEDIA_TYPE);
    assert!(seen.lock().unwrap().is_empty());
}
#[tokio::test]
async fn silence_is_reported_not_sent_on_as_a_message() {
    let (_h, app, key, _seen) = setup(VOICE).await;
    let (s, v) = json_of(app.oneshot(post_audio(&format!("/a/solo/{key}/stt"), "audio/wav", b"SILENCE".to_vec())).await.unwrap()).await;
    assert_eq!(s, StatusCode::UNPROCESSABLE_ENTITY);
    assert!(v["error"].as_str().unwrap().contains("nothing was heard"));
}
#[tokio::test]
async fn only_the_right_key_on_this_pc_can_send_a_recording() {
    let (_h, app, _key, seen) = setup(VOICE).await;
    let r = app.clone().oneshot(post_audio("/a/solo/wrong/stt", "audio/webm", b"x".to_vec())).await.unwrap();
    assert_eq!(r.status(), StatusCode::FORBIDDEN);
    let mut other = post_audio("/a/solo/wrong/stt", "audio/webm", b"x".to_vec());
    other.headers_mut().insert("host", "evil.example:4000".parse().unwrap());
    assert_eq!(app.oneshot(other).await.unwrap().status(), StatusCode::FORBIDDEN);
    assert!(seen.lock().unwrap().is_empty());
}
#[tokio::test]
async fn an_exported_team_listens_behind_its_bearer_token() {
    use sarvam_studio_core::Team;
    use sarvam_studio_server::headless::{router, Headless};
    let (url, seen) = fake_sarvam().await;
    let dir = tempfile::tempdir().unwrap();
    let app = router(Headless::new(Team::load(VOICE).unwrap(), dir.path().to_path_buf(), "dev".into(), Some(url), Some("secret".into())));
    let call = |token: Option<&str>| {
        let mut b = Request::builder().method("POST").uri("/stt").header("content-type", "audio/webm");
        if let Some(t) = token {
            b = b.header("authorization", format!("Bearer {t}"));
        }
        b.body(Body::from("audio-bytes")).unwrap()
    };
    assert_eq!(app.clone().oneshot(call(None)).await.unwrap().status(), StatusCode::UNAUTHORIZED);
    assert!(seen.lock().unwrap().is_empty());
    let (s, v) = json_of(app.oneshot(call(Some("secret"))).await.unwrap()).await;
    assert_eq!(s, StatusCode::OK, "{v}");
    assert_eq!(v["text"], "नमस्ते दुनिया");
}
