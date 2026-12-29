//! `sarvam-studio serve`: deployed teams at
//! `http://127.0.0.1:<port>/a/<team>/<key>/`, for this PC only.

pub mod agui;
pub mod headless;
pub mod voice;

use std::collections::HashMap;
use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use axum::body::Body;
use axum::extract::{Path, Request, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Redirect, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::Stream;
use sarvam_agent_kit::keyring::{resolve_key, KeyringStore};
use sarvam_agent_kit::mcp::config;
use sarvam_agent_kit::skills;
use sarvam_sdk::SarvamClient;
use serde_json::json;
use sarvam_studio_core::mcp::{Keychain, McpPool, Tokens};
use sarvam_studio_core::store::Store;
use sarvam_studio_core::{LinkResolver, Linked, Limits, Runner, Team};
use tokio::sync::{mpsc, Semaphore};
use tokio_util::sync::CancellationToken;

const MAX_BODY: usize = 1024 * 1024;
const MAX_RUNS: usize = 8;
const CSP: &str = "default-src 'self'; script-src 'self' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: https:; \
                   font-src 'self' data:; media-src 'self' blob:; connect-src 'self'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'; object-src 'none'";

#[derive(rust_embed::Embed)]
#[folder = "web/"]
struct Web;

pub struct Config {
    pub home: PathBuf,
    pub port: u16,
    /// Overrides for tests; otherwise the keychain / `SARVAM_API_KEY` and `SARVAM_BASE_URL`.
    pub api_key: Option<String>,
    pub base_url: Option<String>,
    pub tokens: Arc<dyn Tokens>,
}

pub struct AppState {
    cfg: Config,
    store: Store,
    runs: Semaphore,
    /// Replies being spoken at once (see voice::MAX_SPEECH).
    speech: Semaphore,
    /// MCP servers per deployed team, restarted when its file changes.
    pools: Mutex<HashMap<String, (String, Arc<McpPool>)>>,
}

pub fn app(cfg: Config) -> Router {
    let store = Store::new(&cfg.home);
    let state = Arc::new(AppState { cfg, store, runs: Semaphore::new(MAX_RUNS), speech: Semaphore::new(voice::MAX_SPEECH), pools: Mutex::new(HashMap::new()) });
    Router::new()
        .route("/health", get(|| async { Json(json!({"ok": true, "pid": std::process::id(), "version": sarvam_studio_core::VERSION})) }))
        .route("/a/{team}/{key}", get(|Path((t, k)): Path<(String, String)>| async move { Redirect::permanent(&format!("/a/{t}/{k}/")) }))
        .route("/a/{team}/{key}/", get(page))
        .route("/a/{team}/{key}/info", get(info))
        .route("/a/{team}/{key}/assets/{*file}", get(asset))
        .route("/a/{team}/{key}/agui", post(run))
        .route("/a/{team}/{key}/invocations", post(invocations))
        .route("/a/{team}/{key}/tts", post(tts))
        .route("/a/{team}/{key}/stt", post(stt))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

fn deny() -> Response {
    (StatusCode::FORBIDDEN, "forbidden").into_response()
}

/// Only this PC: the Host must be loopback with our port (stops DNS
/// rebinding), and a browser Origin must be this server (stops other sites).
async fn guard(State(st): State<Arc<AppState>>, req: Request, next: Next) -> Response {
    let port = st.cfg.port;
    let ok = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let host = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).unwrap_or_default();
    if !ok.iter().any(|o| o == host) {
        return deny();
    }
    if let Some(origin) = req.headers().get(header::ORIGIN) {
        if !ok.iter().any(|o| origin.to_str().ok() == Some(format!("http://{o}").as_str())) {
            return deny();
        }
    }
    let mut res = next.run(req).await;
    let h = res.headers_mut();
    h.insert("X-Content-Type-Options", HeaderValue::from_static("nosniff"));
    // The key is in the URL; never send it on.
    h.insert("Referrer-Policy", HeaderValue::from_static("no-referrer"));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    res
}

/// The deployed team, if `key` matches it.
fn team(st: &AppState, id: &str, key: &str) -> Option<Team> {
    let (team, real) = st.store.deployed(id)?;
    let same = real.len() == key.len() && real.bytes().zip(key.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0;
    same.then_some(team)
}

fn file(path: &str) -> Response {
    match Web::get(path) {
        Some(f) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            ([(header::CONTENT_TYPE, mime.as_ref().to_string()), (header::CONTENT_SECURITY_POLICY, CSP.to_string())], f.data.into_owned()).into_response()
        }
        None => (StatusCode::NOT_FOUND, "not found").into_response(),
    }
}

async fn page(State(st): State<Arc<AppState>>, Path((id, key)): Path<(String, String)>) -> Response {
    if team(&st, &id, &key).is_none() {
        return deny();
    }
    file("index.html")
}

async fn asset(State(st): State<Arc<AppState>>, Path((id, key, f)): Path<(String, String, String)>) -> Response {
    if team(&st, &id, &key).is_none() || f.contains("..") {
        return deny();
    }
    file(&format!("assets/{f}"))
}

async fn info(State(st): State<Arc<AppState>>, Path((id, key)): Path<(String, String)>) -> Response {
    match team(&st, &id, &key) {
        Some(t) => Json(json!({"name": t.name, "description": t.description, "chat": voice::public_settings(&t)})).into_response(),
        None => deny(),
    }
}

impl AppState {
    fn client(&self) -> Result<SarvamClient, String> {
        let key = match &self.cfg.api_key {
            Some(k) => Some(k.clone()),
            None => resolve_key(&KeyringStore::default(), std::env::var(sarvam_sdk::client::API_KEY_ENV).ok()).0,
        };
        let key = key.ok_or("No Sarvam API key. Add one in Sarvam Desktop or Sarvam Studio settings.")?;
        let mut b = SarvamClient::builder().api_key(key);
        if let Some(u) = &self.cfg.base_url {
            b = b.base_url(u);
        }
        b.build().map_err(|e| e.to_string())
    }

    fn pool(&self, id: &str, team: &Team) -> Arc<McpPool> {
        let stamp = team.to_yaml();
        let mut pools = self.pools.lock().unwrap_or_else(|p| p.into_inner());
        if let Some((s, p)) = pools.get(id) {
            if *s == stamp {
                return p.clone();
            }
        }
        let known = std::fs::read_to_string(self.cfg.home.join("mcp.json"))
            .ok()
            .and_then(|t| config::parse_config(&t).ok())
            .map(|c| c.mcp_servers)
            .unwrap_or_default();
        let pool = Arc::new(McpPool::new(known, self.cfg.tokens.clone()));
        if let Some((_, old)) = pools.insert(id.to_string(), (stamp, pool.clone())) {
            tokio::spawn(async move { old.shutdown().await });
        }
        pool
    }
}

/// Deployed teams that a deployed team links to without a URL.
struct StoreLinks(Arc<AppState>);

impl LinkResolver for StoreLinks {
    fn load(&self, id: &str) -> Result<Linked, String> {
        let (team, _) = self.0.store.deployed(id).ok_or_else(|| format!("the linked team '{id}' is not deployed; deploy this team again"))?;
        let mcp = self.0.pool(id, &team);
        Ok(Linked { team, mcp, skills: skills::discover(&self.0.cfg.home.join("skills"), &[], &[]) })
    }
}

impl AppState {
    fn runner(self: &Arc<Self>, client: SarvamClient, id: &str, team: Team) -> Runner {
        let skills = skills::discover(&self.cfg.home.join("skills"), &[], &[]);
        let mut r = Runner::new(client, id, team.clone(), self.pool(id, &team), skills, Limits::default());
        r.links = Arc::new(StoreLinks(self.clone()));
        r
    }
}

/// `POST /a/<team>/<key>/invocations`, the same contract as an exported team:
/// `{"prompt": "..."}` or `{"messages": [...]}` -> `{"answer": "..."}`.
async fn invocations(State(st): State<Arc<AppState>>, Path((id, key)): Path<(String, String)>, body: Body) -> Response {
    let Some(team) = team(&st, &id, &key) else { return deny() };
    let Ok(bytes) = axum::body::to_bytes(body, MAX_BODY).await else { return (StatusCode::PAYLOAD_TOO_LARGE, "too large").into_response() };
    let history = match agui::invocation_history(&bytes) {
        Ok(h) => h,
        Err(e) => return (StatusCode::BAD_REQUEST, Json(json!({"error": e}))).into_response(),
    };
    let Ok(_permit) = st.runs.try_acquire() else {
        return (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error": "too many runs in progress"}))).into_response();
    };
    let client = match st.client() {
        Ok(c) => c,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e}))).into_response(),
    };
    // Dropping this future (caller gone) stops the run.
    match st.runner(client, &id, team).run(history, CancellationToken::new(), Arc::new(|_| {})).await {
        Ok(answer) => Json(json!({"answer": answer})).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e}))).into_response(),
    }
}

/// `POST /a/<team>/<key>/tts`: `{"text", "language"}` -> `{"audio": [base64 WAV, ...]}`.
async fn tts(State(st): State<Arc<AppState>>, Path((id, key)): Path<(String, String)>, headers: HeaderMap, body: Body) -> Response {
    let Some(team) = team(&st, &id, &key) else { return deny() };
    let is_json = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("application/json"));
    if !is_json {
        return (StatusCode::UNSUPPORTED_MEDIA_TYPE, "send application/json").into_response();
    }
    let Ok(bytes) = axum::body::to_bytes(body, MAX_BODY).await else { return (StatusCode::PAYLOAD_TOO_LARGE, "too large").into_response() };
    voice::tts(&team, st.client(), &st.speech, &bytes).await
}
/// `POST /a/<team>/<key>/stt`: a recording of up to 30 seconds -> `{"text", "language"}`.
async fn stt(State(st): State<Arc<AppState>>, Path((id, key)): Path<(String, String)>, headers: HeaderMap, body: Body) -> Response {
    let Some(team) = team(&st, &id, &key) else { return deny() };
    let content_type = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok());
    let Ok(bytes) = axum::body::to_bytes(body, voice::MAX_AUDIO_BYTES).await else {
        return (StatusCode::PAYLOAD_TOO_LARGE, Json(json!({"error": "the recording is too large; keep it under 30 seconds"}))).into_response();
    };
    voice::stt(&team, st.client(), &st.speech, content_type, bytes.to_vec()).await
}
async fn run(State(st): State<Arc<AppState>>, Path((id, key)): Path<(String, String)>, headers: HeaderMap, body: Body) -> Response {
    let Some(team) = team(&st, &id, &key) else { return deny() };
    let is_json = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok()).is_some_and(|v| v.starts_with("application/json"));
    if !is_json {
        return (StatusCode::UNSUPPORTED_MEDIA_TYPE, "send application/json").into_response();
    }
    let Ok(bytes) = axum::body::to_bytes(body, MAX_BODY).await else { return (StatusCode::PAYLOAD_TOO_LARGE, "too large").into_response() };
    let input: agui::RunInput = match serde_json::from_slice(&bytes) {
        Ok(i) => i,
        Err(e) => return (StatusCode::BAD_REQUEST, format!("invalid run input: {e}")).into_response(),
    };
    let language = headers.get(agui::LANGUAGE_HEADER).and_then(|v| v.to_str().ok()).map(str::to_string);
    Sse::new(stream(st, id, team, input, language)).keep_alive(KeepAlive::default()).into_response()
}

fn stream(st: Arc<AppState>, id: String, team: Team, input: agui::RunInput, language: Option<String>) -> impl Stream<Item = Result<Event, Infallible>> {
    async_stream::stream! {
        let root = team.orchestrator().map(|a| a.id.clone()).unwrap_or_default();
        let mut map = agui::Mapper::new(&input, &root);
        yield Ok(Event::default().data(map.start().to_string()));
        let permit = match st.runs.try_acquire() {
            Ok(p) => p,
            Err(_) => {
                for v in map.finish(&Err("Too many chats are running. Try again in a moment.".into())) {
                    yield Ok(Event::default().data(v.to_string()));
                }
                return;
            }
        };
        let client = match st.client() {
            Ok(c) => c,
            Err(e) => {
                for v in map.finish(&Err(e)) {
                    yield Ok(Event::default().data(v.to_string()));
                }
                return;
            }
        };
        let runner = st.runner(client, &id, team);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let cancel = CancellationToken::new();
        // Closing the page drops this stream, which stops the run.
        let _stop = cancel.clone().drop_guard();
        let sink: sarvam_studio_core::Sink = Arc::new(move |e| { let _ = tx.send(e); });
        let history = agui::with_language(agui::history(&input), language.as_deref());
        let mut task = tokio::spawn(runner.run(history, cancel, sink));
        let result = loop {
            tokio::select! {
                Some(e) = rx.recv() => {
                    for v in map.map(e) {
                        yield Ok(Event::default().data(v.to_string()));
                    }
                }
                r = &mut task => break r.unwrap_or_else(|e| Err(e.to_string())),
            }
        };
        while let Ok(e) = rx.try_recv() {
            for v in map.map(e) {
                yield Ok(Event::default().data(v.to_string()));
            }
        }
        for v in map.finish(&result) {
            yield Ok(Event::default().data(v.to_string()));
        }
        drop(permit);
    }
}

/// Run until no team is deployed. Writes `server.json` once listening.
/// A server of another version hands over: this one writes `server.json`, and
/// the old one sees the new port and exits within 30 seconds.
pub async fn serve(home: PathBuf, port: u16) -> std::io::Result<()> {
    let store = Store::new(&home);
    if let Some(s) = store.read_server() {
        if sarvam_studio_core::store::current(s.port).await {
            return Ok(());
        }
    }
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", port)).await?;
    let port = listener.local_addr()?.port();
    store.write_server(sarvam_studio_core::store::ServerFile { pid: std::process::id(), port }).map_err(std::io::Error::other)?;
    let cfg = Config { home: home.clone(), port, api_key: None, base_url: None, tokens: Arc::new(Keychain) };
    let watch = store.clone();
    let idle = async move {
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(30)).await;
            if watch.deployed_ids().is_empty() || watch.read_server().is_none_or(|s| s.port != port) {
                break;
            }
        }
    };
    let r = axum::serve(listener, app(cfg)).with_graceful_shutdown(idle).await;
    if store.read_server().is_some_and(|s| s.port == port) {
        let _ = std::fs::remove_file(store.server_file());
    }
    r
}
