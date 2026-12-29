//! Text to speech for the chat page, shared by the local and the exported server.
//!
//! The browser sends text; this checks it, cuts it into pieces the API accepts,
//! and returns base64 audio for each piece, to be played in order.
use sarvam_sdk::{SarvamClient, SpeechToTextRequest, TextToSpeechRequest};

/// Languages Sarvam's text to speech speaks, as `(code, English name)`.
pub const LANGUAGES: &[(&str, &str)] = &[
    ("en-IN", "English"),
    ("hi-IN", "Hindi"),
    ("bn-IN", "Bengali"),
    ("gu-IN", "Gujarati"),
    ("kn-IN", "Kannada"),
    ("ml-IN", "Malayalam"),
    ("mr-IN", "Marathi"),
    ("od-IN", "Odia"),
    ("pa-IN", "Punjabi"),
    ("ta-IN", "Tamil"),
    ("te-IN", "Telugu"),
];
/// Characters sent in one call. The API takes 2,500; shorter pieces start playing sooner.
pub const CHUNK_CHARS: usize = 1_500;
/// The most one reply may speak: a cost cap, since each call is billed to the team's owner.
pub const MAX_TEXT_CHARS: usize = 6_000;

pub fn supported(code: &str) -> bool {
    LANGUAGES.iter().any(|(c, _)| *c == code)
}
pub fn language_name(code: &str) -> Option<&'static str> {
    LANGUAGES.iter().find(|(c, _)| *c == code).map(|(_, n)| *n)
}
/// A speaker name as the API writes it: lowercase letters, digits and `_`, up to 40.
pub fn valid_speaker(s: &str) -> bool {
    (1..=40).contains(&s.len()) && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}
/// Drop markdown that would be read out loud: code blocks, link targets and markers.
pub fn plain_text(md: &str) -> String {
    // Fenced code is not worth hearing: keep only what lies outside the fences.
    let outside: String = md.split("```").step_by(2).collect::<Vec<_>>().join(" ");
    let mut out = String::with_capacity(outside.len());
    let chars: Vec<char> = outside.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        // `[label](target)` keeps the label.
        if chars[i] == '[' {
            if let Some(close) = chars[i..].iter().position(|c| *c == ']').map(|p| i + p) {
                if chars.get(close + 1) == Some(&'(') {
                    if let Some(end) = chars[close..].iter().position(|c| *c == ')').map(|p| close + p) {
                        out.extend(&chars[i + 1..close]);
                        i = end + 1;
                        continue;
                    }
                }
            }
        }
        if !matches!(chars[i], '*' | '_' | '#' | '`' | '>' | '|' | '~' | '[' | ']') {
            out.push(chars[i]);
        }
        i += 1;
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn sentences(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars() {
        cur.push(c);
        if matches!(c, '.' | '!' | '?' | '।' | '\n') {
            out.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}
/// Cut a piece longer than `max` at whitespace where possible.
fn split_long(s: &str, max: usize) -> Vec<String> {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        return vec![s.to_string()];
    }
    let mut out = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let mut end = (start + max).min(chars.len());
        if end < chars.len() {
            if let Some(p) = chars[start + 1..end].iter().rposition(|c| c.is_whitespace()) {
                end = start + 1 + p + 1;
            }
        }
        out.push(chars[start..end].iter().collect());
        start = end;
    }
    out
}
/// Pieces of at most `max` characters, cut at the ends of sentences.
pub fn chunks(text: &str, max: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for s in sentences(text) {
        for piece in split_long(&s, max) {
            if !cur.is_empty() && cur.chars().count() + piece.chars().count() > max {
                out.push(std::mem::take(&mut cur).trim().to_string());
            }
            cur.push_str(&piece);
        }
    }
    if !cur.trim().is_empty() {
        out.push(cur.trim().to_string());
    }
    out.retain(|c| !c.is_empty());
    out
}
/// The file name Sarvam needs to tell the audio format, from a recording's media type
/// (`audio/webm;codecs=opus` -> `clip.webm`). `None` for anything that isn't audio we accept.
pub fn audio_file_name(content_type: &str) -> Option<&'static str> {
    let media = content_type.split(';').next().unwrap_or_default().trim().to_ascii_lowercase();
    Some(match media.as_str() {
        "audio/webm" => "clip.webm",
        "audio/ogg" => "clip.ogg",
        "audio/wav" | "audio/x-wav" | "audio/wave" => "clip.wav",
        "audio/mpeg" | "audio/mp3" => "clip.mp3",
        "audio/mp4" | "audio/x-m4a" | "audio/m4a" => "clip.m4a",
        "audio/aac" => "clip.aac",
        "audio/flac" | "audio/x-flac" => "clip.flac",
        _ => return None,
    })
}
/// What was said (empty if nothing was heard), and the language Sarvam heard when it is one we speak.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Transcript {
    pub text: String,
    pub language: Option<String>,
}
/// Turn a recording of up to 30 seconds into text. The language is detected, so someone
/// can answer in a language other than the one the page is set to.
pub async fn transcribe(client: &SarvamClient, audio: Vec<u8>, content_type: &str) -> Result<Transcript, String> {
    let name = audio_file_name(content_type).ok_or("that audio format isn't supported")?;
    if audio.is_empty() {
        return Err("the recording is empty".into());
    }
    let req = SpeechToTextRequest::new(audio, name).language("unknown");
    let r = client.speech_to_text(&req).await.map_err(|e| e.to_string())?;
    Ok(Transcript { text: r.transcript.trim().to_string(), language: r.language_code.filter(|c| supported(c)) })
}
/// Speak `text` in `language`. Returns base64 audio (WAV), one entry per piece, in order.
pub async fn speak(client: &SarvamClient, text: &str, language: &str, speaker: Option<&str>) -> Result<Vec<String>, String> {
    if !supported(language) {
        return Err(format!("speech isn't available in {language}"));
    }
    let text = plain_text(text);
    if text.is_empty() {
        return Err("there is nothing to speak".into());
    }
    if text.chars().count() > MAX_TEXT_CHARS {
        return Err(format!("this is longer than {MAX_TEXT_CHARS} characters, which is the most that is spoken at once"));
    }
    let mut audio = Vec::new();
    for piece in chunks(&text, CHUNK_CHARS) {
        let mut req = TextToSpeechRequest::new(piece, language);
        if let Some(s) = speaker {
            req = req.speaker(s);
        }
        let r = client.text_to_speech(&req).await.map_err(|e| e.to_string())?;
        audio.extend(r.audios);
    }
    Ok(audio)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_and_speakers_are_checked() {
        assert!(supported("hi-IN") && supported("en-IN"));
        assert!(!supported("fr-FR") && !supported("") && !supported("hi"));
        assert_eq!(language_name("ta-IN"), Some("Tamil"));
        assert!(valid_speaker("anushka") && valid_speaker("simran_en_customer"));
        assert!(!valid_speaker("") && !valid_speaker("Anushka") && !valid_speaker("a b") && !valid_speaker(&"a".repeat(41)));
    }
    #[test]
    fn recordings_are_named_by_their_media_type() {
        assert_eq!(audio_file_name("audio/webm"), Some("clip.webm"));
        assert_eq!(audio_file_name("audio/webm;codecs=opus"), Some("clip.webm"));
        assert_eq!(audio_file_name(" Audio/OGG ; codecs=opus"), Some("clip.ogg"));
        assert_eq!(audio_file_name("audio/mp4"), Some("clip.m4a"));
        assert_eq!(audio_file_name("audio/x-wav"), Some("clip.wav"));
        for no in ["", "text/plain", "application/json", "audio/", "video/webm", "image/png", "audio/midi"] {
            assert_eq!(audio_file_name(no), None, "{no:?}");
        }
    }
    #[test]
    fn markdown_is_not_read_aloud() {
        assert_eq!(plain_text("## Refund\n**Approved** for [your order](https://x.example/1)."), "Refund Approved for your order.");
        assert_eq!(plain_text("Run this:\n```sh\nrm -rf /\n```\nThen wait."), "Run this: Then wait.");
        assert_eq!(plain_text("  \n "), "");
        assert_eq!(plain_text("नमस्ते **दुनिया**"), "नमस्ते दुनिया");
        // An unfinished link is left as text, not lost.
        assert_eq!(plain_text("see [here"), "see here");
    }
    #[test]
    fn chunks_end_at_sentences_and_stay_within_the_limit() {
        let text = "One. Two. Three. Four.";
        assert_eq!(chunks(text, 100), vec!["One. Two. Three. Four."]);
        assert_eq!(chunks(text, 10), vec!["One. Two.", "Three.", "Four."]);
        assert!(chunks("", 10).is_empty());
    }
    #[test]
    fn indian_scripts_are_counted_in_characters_not_bytes() {
        let text = "नमस्ते। आप कैसे हैं? मैं ठीक हूँ।";
        let parts = chunks(text, 12);
        assert!(parts.len() > 1);
        assert!(parts.iter().all(|p| p.chars().count() <= 12), "{parts:?}");
        assert_eq!(parts.join(" ").split_whitespace().count(), text.split_whitespace().count(), "no words lost");
    }
    #[test]
    fn one_long_sentence_is_cut_at_spaces() {
        let text = "word ".repeat(100);
        let parts = chunks(text.trim(), 30);
        assert!(parts.len() > 1);
        assert!(parts.iter().all(|p| p.chars().count() <= 30), "{parts:?}");
        assert_eq!(parts.join(" ").split_whitespace().count(), 100, "no words lost");
        // No spaces at all: cut at the limit.
        let solid = "x".repeat(70);
        let parts = chunks(&solid, 30);
        assert_eq!(parts.iter().map(|p| p.len()).collect::<Vec<_>>(), vec![30, 30, 10]);
    }
    #[test]
    fn the_api_limit_is_respected_at_the_edges() {
        let at = "a".repeat(CHUNK_CHARS);
        assert_eq!(chunks(&at, CHUNK_CHARS).len(), 1);
        let over = "a".repeat(CHUNK_CHARS + 1);
        assert_eq!(chunks(&over, CHUNK_CHARS).len(), 2);
        // The API refuses more than 2,500 characters in one call; checked when this compiles.
        const _: () = assert!(CHUNK_CHARS <= 2_500);
    }
}
