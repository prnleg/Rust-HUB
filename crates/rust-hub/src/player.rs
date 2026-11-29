//! `rust-hub --player` (hub-player.service): plays what the menu wrote to /tmp/hub-play.json with
//! mpv, full screen, then becomes mpv (exec). Replaces a Python wrapper: starts in a few ms
//! instead of ~0.5 s (the binary is usually still cached from the menu).
//!
//! /tmp/hub-play.json: {"url", "title", "transcode", "start", "audio", "prefs", "subs", ...}

use std::os::unix::process::CommandExt;

const REQ: &str = "/tmp/hub-play.json";
const ERROR_FILE: &str = "/tmp/hub-play-error";
const CONF: &str = "/opt/rust-hub/share/player"; // hub.lua + input.conf

/// Only plain http(s) links reach mpv (no file://, lavfi://, edl://, options, ...).
fn web_url(u: &str) -> bool {
    (u.starts_with("http://") || u.starts_with("https://")) && !u.contains([' ', '\n', '\r', '\t'])
}

fn fail(msg: &str) -> ! {
    eprintln!("hub-player: {msg}");
    let _ = std::fs::write(ERROR_FILE, msg);
    std::process::exit(1);
}

/// Length of a transcoded stream (seek bar), from hub-server's /api/probe; 0 if unknown.
fn probe(url: &str, key: &str) -> f64 {
    let probe = url.replacen("/api/transcode?", "/api/probe?", 1);
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(std::time::Duration::from_secs(25)))
        .build()
        .new_agent();
    agent
        .get(&probe)
        .header("x-hub-key", key)
        .call()
        .ok()
        .and_then(|mut r| r.body_mut().read_to_string().ok())
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v["duration"].as_f64())
        .unwrap_or(0.0)
}

pub fn run() -> ! {
    let key = crate::cfg().server_key();
    let text =
        std::fs::read_to_string(REQ).unwrap_or_else(|e| fail(&format!("no play request ({e})")));
    let mut req: serde_json::Value =
        serde_json::from_str(&text).unwrap_or_else(|e| fail(&format!("bad play request ({e})")));
    let s = |v: &serde_json::Value, k: &str| v[k].as_str().unwrap_or("").to_string();

    let mut url = s(&req, "url");
    if !web_url(&url) {
        fail("This source can't be played (not a web link).");
    }
    let start = req["start"].as_f64().unwrap_or(0.0);
    let transcode = req["transcode"].as_bool() == Some(true);
    if transcode {
        // hub-server transcoder: learn the length once (seek bar), give the stream a session id
        // (a seek reopens it with &t=, and the server stops the previous ffmpeg of the session).
        // Joined live streams (copy=1) have no length.
        let duration = if url.contains("&copy=1") {
            0.0
        } else {
            probe(&url, &key)
        };
        let session: String = {
            let mut b = [0u8; 6];
            if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
                use std::io::Read;
                let _ = f.read_exact(&mut b);
            }
            b.iter().map(|x| format!("{x:02x}")).collect()
        };
        req["duration"] = duration.into();
        req["session"] = session.clone().into();
        url = format!("{url}&s={session}&t={start:.1}");
        let _ = std::fs::write(REQ, req.to_string());
    }

    // Settings → Playback (the menu writes them into the request).
    let prefs = &req["prefs"];
    let sub_lang = prefs["sub_lang"].as_str().unwrap_or("pob");
    let slang = match sub_lang {
        "eng" => "eng,en",
        "off" => "none",
        _ => "pob,pt-BR,por,pt,eng,en",
    };
    let sub_size = prefs["sub_size"].as_u64().unwrap_or(46);

    let mut args: Vec<String> = [
        "--fs",
        "--vo=gpu",
        "--gpu-context=drm",
        "--hwdec=v4l2m2m", // zero-copy H.264
        "--ao=alsa",
        "--input-ipc-server=/tmp/mpv.sock",
        "--input-gamepad=yes",
        "--input-default-bindings=no", // only our controller map
        "--input-ar-delay=400",
        "--input-ar-rate=6",
        "--load-stats-overlay=no",
        // Not "immediate": creating the window costs ~3.5 s on a Pi 3 (GPU start); with "yes"
        // the stream starts loading at the same time.
        "--force-window=yes",
        "--keep-open=no",
        "--idle=yes", // hub.lua quits (tries backup sources first)
        "--network-timeout=40",
        "--cache=yes",
        "--demuxer-max-bytes=50MiB",
        "--demuxer-max-back-bytes=20MiB",
        "--osd-font=Inter",
        "--osd-font-size=40",
        "--osd-bar=no", // hub.lua draws the seek bar
        "--sub-border-size=2.5",
        "--subs-with-matching-audio=no",
    ]
    .iter()
    .map(|a| a.to_string())
    .collect();
    args.push(format!("--input-conf={CONF}/input.conf"));
    args.push(format!("--script={CONF}/hub.lua"));
    args.push(format!("--sub-font-size={sub_size}"));
    args.push(format!("--slang={slang}"));
    args.push(format!("--force-media-title={}", s(&req, "title")));
    if sub_lang == "off" {
        args.push("--sid=no".into());
    }
    if prefs["audio_lang"].as_str() == Some("por") {
        args.push("--alang=por,pt,pob,pt-BR".into());
    }
    // YouTube video: separate audio stream.
    let audio = s(&req, "audio");
    if web_url(&audio) {
        args.push(format!("--audio-file={audio}"));
    }
    if start > 0.0 && !transcode {
        args.push(format!("--start={start:.1}")); // resume (transcoded streams use &t=)
    }
    if !key.is_empty() {
        // hub.lua: progress reports; it also adds the key per file to hub-server's own links.
        args.push(format!("--script-opts=hub-key={key}"));
    }
    // "--" ends the options: a link can never be read as an mpv option.
    args.push("--".into());
    args.push(url);
    let err = std::process::Command::new("mpv").args(&args).exec();
    fail(&format!("can't start mpv: {err}"));
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_web_links() {
        assert!(super::web_url("https://x/a.m3u8"));
        assert!(!super::web_url("file:///etc/passwd"));
        assert!(!super::web_url("http://x/a b"));
        assert!(!super::web_url("--o=/tmp/x"));
    }
}
