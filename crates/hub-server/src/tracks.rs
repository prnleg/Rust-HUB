//! Audio and subtitle tracks of a stream, before playing it (stream picker):
//!
//!   GET /api/tracks?src=<stream url> -> {"audio": ["Portuguese 5.1", "English 5.1"], "subs": ["Portuguese"]}
//!
//! `ffprobe` reads only the file's header (a few MB through stremio-server / the built-in engine).
//! For our own transcoder URLs the original source inside them is probed. Results are cached.

use std::collections::HashMap;
use std::sync::Mutex;

use axum::extract::Query;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::process::Command;

static CACHE: Mutex<Option<HashMap<String, Value>>> = Mutex::new(None);
const CACHE_MAX: usize = 300;

#[derive(Deserialize)]
pub struct TracksQuery {
    src: String,
}

/// `.../api/transcode?src=X&...` -> X; anything else unchanged.
fn inner_source(src: &str) -> String {
    if src.contains("/api/transcode?")
        && let Ok(u) = reqwest::Url::parse(src)
        && let Some((_, v)) = u.query_pairs().find(|(k, _)| k == "src")
    {
        return v.into_owned();
    }
    src.to_string()
}

fn language(code: &str) -> String {
    match code {
        "por" | "pob" | "pt" | "pt-BR" => "Portuguese",
        "eng" | "en" => "English",
        "spa" | "es" => "Spanish",
        "fre" | "fra" | "fr" => "French",
        "ger" | "deu" | "de" => "German",
        "ita" | "it" => "Italian",
        "jpn" | "ja" => "Japanese",
        "kor" | "ko" => "Korean",
        "chi" | "zho" | "zh" => "Chinese",
        "rus" | "ru" => "Russian",
        "hin" | "hi" => "Hindi",
        "ara" | "ar" => "Arabic",
        "pol" | "pl" => "Polish",
        "tur" | "tr" => "Turkish",
        "dut" | "nld" | "nl" => "Dutch",
        "" | "und" => "Unknown",
        other => return other.to_uppercase(),
    }
    .to_string()
}

/// ffprobe JSON -> the labels shown in the picker.
pub fn labels(probe: &Value) -> Value {
    let mut audio = Vec::new();
    let mut subs = Vec::new();
    for s in probe["streams"].as_array().into_iter().flatten() {
        let tags = &s["tags"];
        let lang = language(tags["language"].as_str().unwrap_or(""));
        let title = tags["title"].as_str().unwrap_or("").trim().to_string();
        match s["codec_type"].as_str() {
            Some("audio") => {
                let ch = match s["channels"].as_u64() {
                    Some(1) => " mono",
                    Some(2) => " stereo",
                    Some(6) => " 5.1",
                    Some(8) => " 7.1",
                    _ => "",
                };
                // A title like "Commentary" / "Dublado" says more than the language alone.
                let mut l = format!("{lang}{ch}");
                if !title.is_empty() && title.len() <= 24 && !title.eq_ignore_ascii_case(&lang) {
                    l.push_str(&format!(" ({title})"));
                }
                audio.push(l);
            }
            Some("subtitle") => {
                if !subs.contains(&lang) {
                    subs.push(lang);
                }
            }
            _ => {}
        }
    }
    json!({ "audio": audio, "subs": subs })
}

pub async fn tracks(Query(q): Query<TracksQuery>) -> Response {
    let src = inner_source(&q.src);
    if !(src.starts_with("http://") || src.starts_with("https://")) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if let Some(v) = CACHE.lock().unwrap().as_ref().and_then(|c| c.get(&src)) {
        return axum::Json(v.clone()).into_response();
    }
    // Same rule as the transcoder: stremio-server / the engine or the public internet only.
    if let Err(e) =
        crate::netguard::check_url(&src, &crate::settings::get().engine_hostport()).await
    {
        eprintln!("tracks: refused: {e}");
        return StatusCode::FORBIDDEN.into_response();
    }
    let out = tokio::time::timeout(
        std::time::Duration::from_secs(40),
        Command::new("ffprobe")
            .args(["-v", "error", "-of", "json"])
            .args([
                "-show_entries",
                "stream=codec_type,channels:stream_tags=language,title",
            ])
            .args(["-protocol_whitelist", "http,https,tcp,tls,crypto"])
            .args(["-probesize", "8M", "-analyzeduration", "0"])
            .args(["-rw_timeout", "30000000", &src])
            .kill_on_drop(true)
            .output(),
    )
    .await;
    let Ok(Ok(out)) = out else {
        return (StatusCode::GATEWAY_TIMEOUT, "probe timed out").into_response();
    };
    let Ok(probe) = serde_json::from_slice::<Value>(&out.stdout) else {
        return (StatusCode::BAD_GATEWAY, "probe failed").into_response();
    };
    let v = labels(&probe);
    if v["audio"].as_array().is_some_and(|a| !a.is_empty()) {
        let mut c = CACHE.lock().unwrap();
        let c = c.get_or_insert_with(HashMap::new);
        if c.len() >= CACHE_MAX {
            c.clear();
        }
        c.insert(src, v.clone());
    }
    axum::Json(v).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_from_probe() {
        let p = json!({"streams": [
            {"codec_type": "video"},
            {"codec_type": "audio", "channels": 6, "tags": {"language": "por", "title": "Dublado"}},
            {"codec_type": "audio", "channels": 2, "tags": {"language": "eng"}},
            {"codec_type": "subtitle", "tags": {"language": "por"}},
            {"codec_type": "subtitle", "tags": {"language": "por", "title": "Forced"}},
        ]});
        let v = labels(&p);
        assert_eq!(
            v["audio"],
            json!(["Portuguese 5.1 (Dublado)", "English stereo"])
        );
        assert_eq!(v["subs"], json!(["Portuguese"]));
    }

    #[test]
    fn transcoder_urls_probe_the_source() {
        let u = "http://h:7070/api/transcode?src=http%3A%2F%2Fs%3A11470%2Fab%2F0&s=x";
        assert_eq!(inner_source(u), "http://s:11470/ab/0");
        assert_eq!(inner_source("http://s:11470/ab/0"), "http://s:11470/ab/0");
    }
}
