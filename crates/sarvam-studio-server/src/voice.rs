//! `POST .../tts`: speak a reply. Shared by the local and the exported server.
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use sarvam_sdk::SarvamClient;
use sarvam_studio_core::{speech, Team};
use serde::Deserialize;
use serde_json::{json, Value};
use tokio::sync::Semaphore;

/// Speech calls at once. Each one is billed to the team's owner.
pub const MAX_SPEECH: usize = 4;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Body {
    text: String,
    language: String,
}
fn fail(status: StatusCode, msg: impl Into<String>) -> Response {
    (status, Json(json!({"error": msg.into()}))).into_response()
}
/// What the chat page may know about the team's chat settings. No speaker name,
/// and nothing else from the team file.
pub fn public_settings(team: &Team) -> Value {
    let Some(chat) = &team.chat else { return Value::Null };
    json!({
        "languages": chat.languages.iter().filter_map(|c| speech::language_name(c).map(|n| json!({"code": c, "name": n}))).collect::<Vec<_>>(),
        "voice": {"input": chat.voice.input, "output": chat.voice.output},
    })
}
/// The longest recording taken: what a 30 second clip needs, and the server's body limit.
pub const MAX_AUDIO_BYTES: usize = 1024 * 1024;
/// POST .../stt: a recording in, what was said out.
pub async fn stt(team: &Team, client: Result<SarvamClient, String>, gate: &Semaphore, content_type: Option<&str>, audio: Vec<u8>) -> Response {
    if !team.chat.as_ref().is_some_and(|c| c.voice.input) {
        return fail(StatusCode::FORBIDDEN, "this team doesn't listen");
    }
    if content_type.and_then(speech::audio_file_name).is_none() {
        return fail(StatusCode::UNSUPPORTED_MEDIA_TYPE, "send the recording as audio/webm, audio/ogg, audio/wav, audio/mpeg, audio/mp4, audio/aac or audio/flac");
    }
    if audio.is_empty() {
        return fail(StatusCode::BAD_REQUEST, "the recording is empty");
    }
    if audio.len() > MAX_AUDIO_BYTES {
        return fail(StatusCode::PAYLOAD_TOO_LARGE, "the recording is too large; keep it under 30 seconds");
    }
    let Ok(_permit) = gate.try_acquire() else { return fail(StatusCode::TOO_MANY_REQUESTS, "too many recordings are being processed; try again in a moment") };
    let client = match client {
        Ok(c) => c,
        Err(e) => return fail(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match speech::transcribe(&client, audio, content_type.unwrap_or_default()).await {
        Ok(t) if t.text.is_empty() => fail(StatusCode::UNPROCESSABLE_ENTITY, "nothing was heard; try again closer to the microphone"),
        Ok(t) => Json(json!({"text": t.text, "language": t.language})).into_response(),
        Err(e) => fail(StatusCode::BAD_GATEWAY, e),
    }
}
/// Check the request against the team's settings, then speak it.
pub async fn tts(team: &Team, client: Result<SarvamClient, String>, gate: &Semaphore, body: &[u8]) -> Response {
    let voice = team.chat.as_ref().map(|c| &c.voice).filter(|v| v.output);
    let Some(voice) = voice else { return fail(StatusCode::FORBIDDEN, "this team doesn't speak its replies") };
    let b: Body = match serde_json::from_slice(body) {
        Ok(b) => b,
        Err(e) => return fail(StatusCode::BAD_REQUEST, format!("send {{\"text\": \"...\", \"language\": \"hi-IN\"}}: {e}")),
    };
    if !speech::supported(&b.language) {
        return fail(StatusCode::BAD_REQUEST, format!("speech isn't available in '{}'", b.language.chars().take(12).collect::<String>()));
    }
    // Checked here, before anything is billed: these are the caller's mistakes, not Sarvam's.
    let spoken = speech::plain_text(&b.text);
    if spoken.is_empty() {
        return fail(StatusCode::BAD_REQUEST, "there is nothing to speak");
    }
    if spoken.chars().count() > speech::MAX_TEXT_CHARS {
        return fail(StatusCode::PAYLOAD_TOO_LARGE, format!("replies longer than {} characters aren't spoken", speech::MAX_TEXT_CHARS));
    }
    let Ok(_permit) = gate.try_acquire() else { return fail(StatusCode::TOO_MANY_REQUESTS, "too many replies are being spoken; try again in a moment") };
    let client = match client {
        Ok(c) => c,
        Err(e) => return fail(StatusCode::INTERNAL_SERVER_ERROR, e),
    };
    match speech::speak(&client, &b.text, &b.language, voice.speaker.as_deref()).await {
        Ok(audio) => Json(json!({"audio": audio, "format": "wav", "language": b.language})).into_response(),
        Err(e) => fail(StatusCode::BAD_GATEWAY, e),
    }
}
