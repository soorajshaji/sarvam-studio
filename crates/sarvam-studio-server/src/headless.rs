//! `sarvam-studio run`: one team from a folder, with no Studio. Config comes
//! from environment variables (`SARVAM_API_KEY`, `SARVAM_TOKEN_<NAME>`).
//!
//! - `POST /invocations` `{"prompt": "..."}` or `{"messages": [...]}` -> `{"answer": "..."}`
//! - `POST /agui` the same run as AG-UI server-sent events
//! - `GET /ping`, `GET /health`

use std::convert::Infallible;
use std::path::PathBuf;
use std::sync::Arc;

use axum::body::Bytes;
use axum::extract::{Request, State};
use axum::http::{header, HeaderMap, StatusCode};
use axum::middleware::{self, Next};
use axum::response::sse::{Event, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures::Stream;
use sarvam_agent_kit::mcp::config;
use sarvam_agent_kit::skills;
use sarvam_sdk::SarvamClient;
use serde_json::{json, Value};
use sarvam_studio_core::mcp::{EnvTokens, McpPool};
use sarvam_studio_core::{Limits, Runner, Team};
use tokio::sync::{mpsc, Semaphore};
use tokio_util::sync::CancellationToken;

use crate::{agui, voice};

const MAX_BODY: usize = 1024 * 1024;
const MAX_RUNS: usize = 8;
/// Same variable the client reads for a custom endpoint.
const BASE_URL_ENV: &str = "SARVAM_BASE_URL";
pub const AUTH_ENV: &str = "STUDIO_AUTH_TOKEN";

pub struct Config {
    pub team_file: PathBuf,
    /// Folder with `mcp.json` and `skills/`; defaults to the team file's folder.
    pub home: Option<PathBuf>,
    pub host: String,
    pub port: u16,
}

pub struct Headless {
    team: Team,
    id: String,
    home: PathBuf,
    api_key: String,
    base_url: Option<String>,
    auth: Option<String>,
    pool: Arc<McpPool>,
    runs: Semaphore,
    speech: Semaphore,
}

type St = Arc<Headless>;

impl Headless {
    pub fn new(team: Team, home: PathBuf, api_key: String, base_url: Option<String>, auth: Option<String>) -> St {
        let known = std::fs::read_to_string(home.join("mcp.json"))
            .ok()
            .and_then(|t| config::parse_config(&t).ok())
            .map(|c| c.mcp_servers)
            .unwrap_or_default();
        let id: String = team.name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
        Arc::new(Headless { team, id, home, api_key, base_url, auth, pool: Arc::new(McpPool::new(known, Arc::new(EnvTokens))), runs: Semaphore::new(MAX_RUNS), speech: Semaphore::new(voice::MAX_SPEECH) })
    }

    fn client(&self) -> Result<SarvamClient, String> {
        let mut b = SarvamClient::builder().api_key(self.api_key.clone());
        if let Some(u) = &self.base_url {
            b = b.base_url(u);
        }
        b.build().map_err(|e| e.to_string())
    }

    fn runner(&self) -> Result<Runner, String> {
        let skills = skills::discover(&self.home.join("skills"), &[], &[]);
        // Linked teams are called by URL only here (export makes sure each has one).
        Ok(Runner::new(self.client()?, self.id.clone(), self.team.clone(), self.pool.clone(), skills, Limits::default()))
    }
}

pub fn router(st: St) -> Router {
    Router::new()
        .route("/ping", get(ping))
        .route("/health", get(ping))
        .route("/invocations", post(invoke))
        .route("/agui", post(agui_run))
        .route("/tts", post(tts))
        .route("/stt", post(stt))
        .layer(axum::extract::DefaultBodyLimit::max(MAX_BODY))
        .layer(middleware::from_fn_with_state(st.clone(), guard))
        .with_state(st)
}

async fn ping() -> Json<Value> {
    Json(json!({"status": "Healthy"}))
}

/// Bearer token check when `STUDIO_AUTH_TOKEN` is set. Health checks stay open.
async fn guard(State(st): State<St>, req: Request, next: Next) -> Response {
    if let Some(want) = &st.auth {
        let open = matches!(req.uri().path(), "/ping" | "/health");
        let got = req.headers().get(header::AUTHORIZATION).and_then(|h| h.to_str().ok()).and_then(|h| h.strip_prefix("Bearer ")).unwrap_or_default();
        let same = want.len() == got.len() && want.bytes().zip(got.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0;
        if !open && !same {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error": "missing or wrong bearer token"}))).into_response();
        }
    }
    next.run(req).await
}

fn bad(msg: impl Into<String>) -> Response {
    (StatusCode::BAD_REQUEST, Json(json!({"error": msg.into()}))).into_response()
}

async fn invoke(State(st): State<St>, body: Bytes) -> Response {
    let history = match agui::invocation_history(&body) {
        Ok(h) => h,
        Err(e) => return bad(e),
    };
    let Ok(_permit) = st.runs.try_acquire() else {
        return (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error": "too many runs in progress"}))).into_response();
    };
    let runner = match st.runner() {
        Ok(r) => r,
        Err(e) => return (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e}))).into_response(),
    };
    // Dropping this future (client gone) stops the run.
    match runner.run(history, CancellationToken::new(), Arc::new(|_| {})).await {
        Ok(answer) => Json(json!({"answer": answer})).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({"error": e}))).into_response(),
    }
}

/// `POST /tts`: `{"text", "language"}` -> `{"audio": [base64 WAV, ...]}`.
async fn tts(State(st): State<St>, body: Bytes) -> Response {
    voice::tts(&st.team, st.client(), &st.speech, &body).await
}
/// `POST /stt`: a recording of up to 30 seconds -> `{"text", "language"}`.
async fn stt(State(st): State<St>, headers: HeaderMap, body: Bytes) -> Response {
    let content_type = headers.get(header::CONTENT_TYPE).and_then(|v| v.to_str().ok());
    voice::stt(&st.team, st.client(), &st.speech, content_type, body.to_vec()).await
}
async fn agui_run(State(st): State<St>, headers: HeaderMap, body: Bytes) -> Response {
    let input: agui::RunInput = match serde_json::from_slice(&body) {
        Ok(i) => i,
        Err(e) => return bad(format!("invalid run input: {e}")),
    };
    let language = headers.get(agui::LANGUAGE_HEADER).and_then(|v| v.to_str().ok()).map(str::to_string);
    Sse::new(stream(st, input, language)).keep_alive(KeepAlive::default()).into_response()
}

fn stream(st: St, input: agui::RunInput, language: Option<String>) -> impl Stream<Item = Result<Event, Infallible>> {
    async_stream::stream! {
        let root = st.team.orchestrator().map(|a| a.id.clone()).unwrap_or_default();
        let mut map = agui::Mapper::new(&input, &root);
        yield Ok(Event::default().data(map.start().to_string()));
        let permit = match st.runs.try_acquire() {
            Ok(p) => p,
            Err(_) => {
                for v in map.finish(&Err("Too many runs in progress. Try again in a moment.".into())) {
                    yield Ok(Event::default().data(v.to_string()));
                }
                return;
            }
        };
        let runner = match st.runner() {
            Ok(r) => r,
            Err(e) => {
                for v in map.finish(&Err(e)) {
                    yield Ok(Event::default().data(v.to_string()));
                }
                return;
            }
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let cancel = CancellationToken::new();
        let _stop = cancel.clone().drop_guard();
        let sink: sarvam_studio_core::Sink = Arc::new(move |e| { let _ = tx.send(e); });
        let mut task = tokio::spawn(runner.run(agui::with_language(agui::history(&input), language.as_deref()), cancel, sink));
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

/// Load the team and serve it until Ctrl-C or SIGTERM.
pub async fn serve(cfg: Config) -> Result<(), String> {
    let text = std::fs::read_to_string(&cfg.team_file).map_err(|e| format!("can't read {}: {e}", cfg.team_file.display()))?;
    let team = Team::load(&text).map_err(|p| format!("{} has problems:\n{}", cfg.team_file.display(), p.iter().map(|p| format!("  {p}")).collect::<Vec<_>>().join("\n")))?;
    let api_key = std::env::var(sarvam_sdk::client::API_KEY_ENV).ok().filter(|k| !k.is_empty()).ok_or_else(|| format!("set {} to your Sarvam API key", sarvam_sdk::client::API_KEY_ENV))?;
    let home = cfg.home.clone().unwrap_or_else(|| cfg.team_file.parent().map(|p| p.to_path_buf()).filter(|p| !p.as_os_str().is_empty()).unwrap_or_else(|| PathBuf::from(".")));
    let auth = std::env::var(AUTH_ENV).ok().filter(|v| !v.is_empty());
    let name = team.name.clone();
    let st = Headless::new(team, home, api_key, std::env::var(BASE_URL_ENV).ok().filter(|v| !v.is_empty()), auth.clone());
    st.client()?;

    let listener = tokio::net::TcpListener::bind((cfg.host.as_str(), cfg.port)).await.map_err(|e| format!("can't listen on {}:{}: {e}", cfg.host, cfg.port))?;
    let addr = listener.local_addr().map_err(|e| e.to_string())?;
    eprintln!("team \"{name}\" listening on http://{addr} (POST /invocations, POST /agui, GET /ping){}", if auth.is_some() { ", bearer token required" } else { "" });
    if auth.is_none() && !addr.ip().is_loopback() {
        eprintln!("warning: listening on a non-loopback address with no {AUTH_ENV}; anyone who can reach it can run the team");
    }
    let pool = st.pool.clone();
    let r = axum::serve(listener, router(st)).with_graceful_shutdown(shutdown_signal()).await.map_err(|e| e.to_string());
    pool.shutdown().await;
    r
}

async fn shutdown_signal() {
    #[cfg(unix)]
    {
        let mut term = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()).expect("SIGTERM handler");
        tokio::select! {
            _ = tokio::signal::ctrl_c() => {}
            _ = term.recv() => {}
        }
    }
    #[cfg(not(unix))]
    {
        let _ = tokio::signal::ctrl_c().await;
    }
}
