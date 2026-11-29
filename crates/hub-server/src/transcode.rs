//! Our own transcoder (D21): HEVC / AV1 / 10-bit / 4K -> H.264 8-bit <= 1080p + AAC stereo,
//! as ONE muxed MPEG-TS stream the Pi's mpv plays and hardware-decodes.
//!
//! Seeking = the player asks again with `t=<seconds>`; ffmpeg jumps there in the source (HTTP range
//! requests on stremio-server) and starts a fresh stream. A new request with the same session id
//! stops the previous ffmpeg; a disconnected player stops it too (broken pipe).
//!
//!   GET /api/transcode?src=<url>&t=<seconds>&s=<session>   -> video/mp2t (chunked)
//!       optional &audio=<url>: separate audio source (YouTube DASH)
//!   GET /api/probe?src=<url>                                -> {"duration": seconds}

use std::collections::HashMap;
use std::process::Stdio;

use axum::body::Body;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use tokio::process::{Child, Command};
use tokio::sync::Mutex;
use tokio_util::io::ReaderStream;

use crate::Shared;

/// Running ffmpeg per player session (so a seek replaces the old one).
#[derive(Default)]
pub struct Sessions(Mutex<HashMap<String, Child>>);

#[derive(Deserialize)]
pub struct TranscodeQuery {
    src: String,
    #[serde(default)]
    t: f64,
    #[serde(default)]
    s: String,
    /// Separate audio input (YouTube: video and audio are different streams).
    #[serde(default)]
    audio: String,
    /// 1 = only join the inputs (already H.264 + AAC, e.g. a YouTube live): no re-encoding.
    #[serde(default)]
    copy: u8,
}

fn stremio_hostport() -> Vec<String> {
    crate::settings::get().engine_hostport()
}

fn allowed(src: &str) -> bool {
    // Only plain http(s) sources (stremio-server, direct links); no files, pipes or other protocols.
    src.starts_with("http://") || src.starts_with("https://")
}

pub async fn transcode(State(st): State<Shared>, Query(q): Query<TranscodeQuery>) -> Response {
    if !allowed(&q.src) || (!q.audio.is_empty() && !allowed(&q.audio)) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    // Sources: stremio-server or the public internet (YouTube), never anything else on the LAN.
    if let Err(e) = crate::netguard::check_url(&q.src, &stremio_hostport()).await {
        eprintln!("transcode: refused src: {e}");
        return StatusCode::FORBIDDEN.into_response();
    }
    if !q.audio.is_empty()
        && let Err(e) = crate::netguard::check_url(&q.audio, &[]).await
    {
        eprintln!("transcode: refused audio: {e}");
        return StatusCode::FORBIDDEN.into_response();
    }
    let start = format!("{:.3}", q.t.max(0.0));
    const THREADS: &str = "6";
    let mut cmd = Command::new("ffmpeg");
    cmd.args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        // Network protocols only: a crafted playlist can't make ffmpeg read local files.
        .args(["-protocol_whitelist", "http,https,tcp,tls,crypto"])
        // Few threads: ffmpeg's default (one per CPU, for the decoder *and* the encoder) used
        // 84 threads and ~1 GB on a 16-thread server — the container's limit — and then crawled.
        // 6 + 6: 1080p60 -> 30 at 1.7x real time on a busy 8-core server, ~400 MB.
        .args(["-threads", THREADS])
        // Seek in the source before decoding (fast: byte-range requests).
        .args(["-ss", &start])
        .args([
            "-reconnect",
            "1",
            "-reconnect_streamed",
            "1",
            "-reconnect_delay_max",
            "5",
        ])
        // Live join: look at less data before starting (the streams are known H.264 + AAC).
        .args(if q.copy == 1 {
            &["-analyzeduration", "500000", "-probesize", "500000"][..]
        } else {
            &[][..]
        })
        .args(["-i", &q.src]);
    if q.audio.is_empty() {
        cmd.args(["-map", "0:v:0", "-map", "0:a?"]);
    } else {
        cmd.args(["-ss", &start])
            .args([
                "-reconnect",
                "1",
                "-reconnect_streamed",
                "1",
                "-reconnect_delay_max",
                "5",
            ])
            .args(["-protocol_whitelist", "http,https,tcp,tls,crypto"])
            .args(if q.copy == 1 {
                &["-analyzeduration", "500000", "-probesize", "500000"][..]
            } else {
                &[][..]
            })
            .args(["-i", &q.audio])
            .args(["-map", "0:v:0", "-map", "1:a:0"]);
    }
    if q.copy == 1 {
        // Remux only: copy both streams into one MPEG-TS (near-zero CPU).
        cmd.args(["-sn", "-dn", "-c", "copy", "-f", "mpegts", "pipe:1"])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .kill_on_drop(true);
        return run(st, q, cmd, &start).await;
    }
    cmd.args(["-sn", "-dn", "-threads", THREADS, "-filter_threads", "2"])
        // The Pi decodes 1080p at 30 fps at most (1080p60 dropped ~90% of frames).
        .args(["-fpsmax", "30"])
        // Video: H.264 High@4.1, 8-bit, at most 1920x1080, capped bitrate for the Pi's Wi-Fi.
        .args([
            "-vf",
            "scale='min(1920,iw)':-2:flags=bicubic,format=yuv420p",
        ])
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-tune",
            "film",
            "-profile:v",
            "high",
            "-level",
            "4.1",
        ])
        .args([
            "-crf",
            "21",
            "-maxrate",
            "8M",
            "-bufsize",
            "16M",
            "-g",
            "48",
            "-keyint_min",
            "24",
        ])
        // Audio: every track -> AAC stereo (keeps the Y audio menu working).
        .args(["-c:a", "aac", "-ac", "2", "-b:a", "192k"])
        .args(["-max_muxing_queue_size", "1024", "-f", "mpegts", "pipe:1"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .kill_on_drop(true);
    run(st, q, cmd, &start).await
}

/// Start ffmpeg and stream its MPEG-TS output; one ffmpeg per player session.
async fn run(st: Shared, q: TranscodeQuery, mut cmd: Command, start: &str) -> Response {
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("transcode: ffmpeg: {e}");
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
    };
    let Some(stdout) = child.stdout.take() else {
        return StatusCode::INTERNAL_SERVER_ERROR.into_response();
    };
    eprintln!(
        "transcode: session {} from {start}s",
        if q.s.is_empty() { "-" } else { &q.s }
    );
    // Replace (and stop) the previous ffmpeg of this session.
    if !q.s.is_empty() {
        let mut map = st.sessions.0.lock().await;
        // Forget sessions whose ffmpeg already ended (player went away).
        map.retain(|_, c| matches!(c.try_wait(), Ok(None)));
        if let Some(mut old) = map.insert(q.s.clone(), child) {
            let _ = old.start_kill();
        }
    } else {
        // No session: keep the child alive for as long as the response streams.
        tokio::spawn(async move {
            let _ = child.wait().await;
        });
    }
    (
        [
            (header::CONTENT_TYPE, "video/mp2t"),
            (header::CACHE_CONTROL, "no-store"),
        ],
        Body::from_stream(ReaderStream::with_capacity(stdout, 64 * 1024)),
    )
        .into_response()
}

#[derive(Deserialize)]
pub struct ProbeQuery {
    src: String,
}

pub async fn probe(Query(q): Query<ProbeQuery>) -> Response {
    if !allowed(&q.src) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    if crate::netguard::check_url(&q.src, &stremio_hostport())
        .await
        .is_err()
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let out = Command::new("ffprobe")
        .args([
            "-v",
            "error",
            "-show_entries",
            "format=duration",
            "-of",
            "default=nw=1:nk=1",
        ])
        .args(["-protocol_whitelist", "http,https,tcp,tls,crypto"])
        .args(["-rw_timeout", "20000000", &q.src])
        .output()
        .await;
    let duration = out
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.trim().parse::<f64>().ok())
        .unwrap_or(0.0);
    axum::Json(serde_json::json!({ "duration": duration })).into_response()
}
