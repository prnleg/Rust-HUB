//! YouTube through yt-dlp (in the hub-server image, updated daily): search results as a wide row,
//! and play URLs the Pi can decode (H.264 <= 1080p30 video + m4a audio, played together by mpv).
//! Nothing YouTube-related runs on the Pi.

use std::time::Duration;

use hub_protocol::{Item, Row, YtPlay};
use serde_json::Value;
use tokio::process::Command;

use crate::images;

const SEARCH_RESULTS: usize = 20;
/// H.264 (the Pi's hardware decoder), at most 1080p30, plus AAC audio; fallbacks: any MP4.
const FORMAT: &str = "bv*[vcodec^=avc1][height<=1080][fps<=30]+ba[ext=m4a][audio_channels<=2]/bv*[vcodec^=avc1][height<=1080][fps<=30]+ba[ext=m4a]/b[ext=mp4][height<=1080]/b";

async fn yt_dlp(args: &[&str], timeout: Duration) -> Result<Value, String> {
    let run = Command::new("yt-dlp")
        .args(["--ignore-config", "--no-warnings", "-J"])
        .args(args)
        .kill_on_drop(true)
        .output();
    let out = tokio::time::timeout(timeout, run)
        .await
        .map_err(|_| "YouTube took too long".to_string())?
        .map_err(|e| format!("yt-dlp: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        let line = err
            .lines()
            .rev()
            .find(|l| l.contains("ERROR"))
            .unwrap_or("yt-dlp failed");
        return Err(line.trim().to_string());
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("yt-dlp json: {e}"))
}

pub fn valid_id(id: &str) -> bool {
    id.len() == 11
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

fn duration(secs: f64) -> String {
    let s = secs as u64;
    let (h, m, s) = (s / 3600, s % 3600 / 60, s % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

fn views(n: f64) -> String {
    match n {
        n if n >= 1e9 => format!("{:.1}B views", n / 1e9),
        n if n >= 1e6 => format!("{:.1}M views", n / 1e6),
        n if n >= 1e3 => format!("{:.0}K views", n / 1e3),
        n => format!("{n:.0} views"),
    }
}

/// One "YouTube" row (wide cards) for a search text; live streams and shorts are skipped.
pub async fn search(query: &str) -> Result<Row, String> {
    let q = format!("ytsearch{SEARCH_RESULTS}:{query}");
    let v = yt_dlp(&["--flat-playlist", "--", &q], Duration::from_secs(25)).await?;
    let entries = v
        .get("entries")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let items = entries
        .iter()
        .filter_map(|e| {
            let id = e.get("id")?.as_str()?.to_string();
            let secs = e.get("duration").and_then(Value::as_f64)?; // None = live stream
            if !valid_id(&id) || secs < 61.0 {
                return None; // shorts
            }
            let title = e.get("title")?.as_str()?.to_string();
            let channel = e
                .get("channel")
                .or_else(|| e.get("uploader"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let mut meta = vec![channel.to_string(), duration(secs)];
            if let Some(n) = e.get("view_count").and_then(Value::as_f64) {
                meta.push(views(n));
            }
            let thumb = format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg");
            Some(Item {
                id,
                kind: "youtube".into(),
                name: title,
                meta: meta
                    .into_iter()
                    .filter(|m| !m.is_empty())
                    .collect::<Vec<_>>()
                    .join(" · "),
                description: String::new(),
                poster: Some(images::path(images::Kind::Thumb, &thumb)),
                hero: None,
                progress: 0.0,
            })
        })
        .collect();
    Ok(Row {
        title: "YouTube".into(),
        wide: true,
        items,
    })
}

/// Direct media URLs for one video (valid for a few hours, from this network's address).
/// Resolved links, so a second ask (or the menu's look-ahead while a card is focused) is
/// instant: (time resolved, links) by video id. Videos: 1 h, lives: 20 min (links last ~6 h).
static LINKS: std::sync::Mutex<
    Option<std::collections::HashMap<String, (std::time::Instant, YtPlay)>>,
> = std::sync::Mutex::new(None);

fn cached(key: &str, ttl: Duration) -> Option<YtPlay> {
    let g = LINKS.lock().ok()?;
    let (at, p) = g.as_ref()?.get(key)?;
    (at.elapsed() < ttl).then(|| p.clone())
}

fn remember(key: &str, p: &YtPlay) {
    if let Ok(mut g) = LINKS.lock() {
        let m = g.get_or_insert_with(Default::default);
        if m.len() > 300 {
            m.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(3600));
        }
        m.insert(key.to_string(), (std::time::Instant::now(), p.clone()));
    }
}

pub async fn play(id: &str) -> Result<YtPlay, String> {
    if let Some(p) = cached(id, Duration::from_secs(3600)) {
        return Ok(p);
    }
    let p = play_uncached(id).await?;
    remember(id, &p);
    Ok(p)
}

async fn play_uncached(id: &str) -> Result<YtPlay, String> {
    let url = format!("https://www.youtube.com/watch?v={id}");
    let v = yt_dlp(
        &["--no-playlist", "-f", FORMAT, "--", &url],
        Duration::from_secs(40),
    )
    .await?;
    let title = v
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("YouTube")
        .to_string();
    let s = |f: &Value| f.get("url").and_then(Value::as_str).map(str::to_string);
    let num = |f: &Value, k: &str| f.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    if let Some(fs) = v.get("requested_formats").and_then(Value::as_array)
        && let Some(video) = fs.first().and_then(s)
    {
        let audio = fs.get(1).and_then(s);
        // 60 fps videos often have 1080p only at 60 fps, which the Pi can't decode in time:
        // then hub-server converts the best 1080p stream to 1080p30 H.264 (transcoder, D44).
        let chosen = fs.first().map(|f| num(f, "height")).unwrap_or(0.0);
        let better = v
            .get("formats")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|f| {
                let h = num(f, "height");
                h > chosen
                    && h <= 1080.0
                    && f.get("protocol").and_then(Value::as_str) == Some("https")
                    && f.get("vcodec")
                        .and_then(Value::as_str)
                        .is_some_and(|c| c != "none")
            })
            // highest first; among equals prefer H.264 (cheapest to decode on the server)
            .max_by_key(|f| {
                let avc = f
                    .get("vcodec")
                    .and_then(Value::as_str)
                    .is_some_and(|c| c.starts_with("avc1"));
                (num(f, "height") as u32, avc)
            });
        if let (Some(b), Some(a)) = (better.and_then(s), audio.as_deref()) {
            return Ok(YtPlay {
                url: format!(
                    "/api/transcode?src={}&audio={}",
                    crate::addons::percent(&b),
                    crate::addons::percent(a)
                ),
                audio: None,
                title,
                transcode: true,
            });
        }
        return Ok(YtPlay {
            url: video,
            audio,
            title,
            transcode: false,
        });
    }
    let url = s(&v).ok_or("No playable format")?;
    Ok(YtPlay {
        url,
        audio: None,
        title,
        transcode: false,
    })
}

/// Keep yt-dlp current (YouTube changes often): at start and every 24 h.
pub fn spawn_updater() {
    tokio::spawn(async {
        loop {
            match Command::new("yt-dlp").arg("-U").output().await {
                Ok(o) => eprintln!(
                    "yt-dlp -U: {}",
                    String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .last()
                        .unwrap_or("")
                ),
                Err(e) => eprintln!("yt-dlp -U: {e}"),
            }
            tokio::time::sleep(Duration::from_secs(24 * 3600)).await;
        }
    });
}

pub fn valid_handle(handle: &str) -> bool {
    !handle.is_empty()
        && handle.len() <= 64
        && handle
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
}

/// Lives running now on a channel (its Live tab): (video id, title), newest first.
pub async fn lives_now(handle: &str) -> Result<Vec<(String, String)>, String> {
    if !valid_handle(handle) {
        return Err("bad channel handle".into());
    }
    let url = format!("https://www.youtube.com/@{handle}/streams");
    let v = yt_dlp(
        &["--flat-playlist", "-I", "1:10", "--", &url],
        Duration::from_secs(40),
    )
    .await?;
    Ok(v.get("entries")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|e| e.get("live_status").and_then(Value::as_str) == Some("is_live"))
        .filter_map(|e| {
            let id = e.get("id")?.as_str()?.to_string();
            valid_id(&id).then(|| {
                let t = e
                    .get("title")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                (id, t)
            })
        })
        .collect())
}

/// A live video's play links: H.264 video ≤ 1080p30 + the best audio-only HLS track, joined
/// by hub-server. Err when it's off the air. Returns (video id, title, links).
pub async fn live(video_id: &str) -> Result<(String, String, YtPlay), String> {
    if !valid_id(video_id) {
        return Err("bad video id".into());
    }
    let key = format!("live:{video_id}");
    if let Some(p) = cached(&key, Duration::from_secs(20 * 60)) {
        return Ok((video_id.to_string(), p.title.clone(), p));
    }
    let r = live_uncached(video_id).await?;
    remember(&key, &r.2);
    Ok(r)
}

async fn live_uncached(video_id: &str) -> Result<(String, String, YtPlay), String> {
    let url = format!("https://www.youtube.com/watch?v={video_id}");
    let v = yt_dlp(&["--no-playlist", "--", &url], Duration::from_secs(40)).await?;
    if v.get("is_live").and_then(Value::as_bool) != Some(true) {
        return Err("off the air".into());
    }
    let id = v
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let title = v
        .get("title")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let formats: Vec<&Value> = v
        .get("formats")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .collect();
    let s = |f: &Value, k: &str| f.get(k).and_then(Value::as_str).unwrap_or("").to_string();
    let n = |f: &Value, k: &str| f.get(k).and_then(Value::as_f64).unwrap_or(0.0);
    let video = formats
        .iter()
        .filter(|f| s(f, "vcodec").starts_with("avc1") && n(f, "height") <= 1080.0)
        .filter(|f| n(f, "fps") <= 30.5)
        .max_by(|a, b| n(a, "height").total_cmp(&n(b, "height")))
        .ok_or("no H.264 stream")?;
    // Audio-only HLS tracks have no video codec; the last one listed is the best.
    let audio = formats
        .iter()
        .rev()
        .find(|f| s(f, "vcodec") == "none" && !s(f, "url").is_empty())
        .map(|f| s(f, "url"));
    // Video and audio are separate live streams; a Pi can't keep two live streams in sync
    // (stalls, drifts). hub-server joins them into one MPEG-TS without re-encoding (copy=1).
    let muxed = !(s(video, "acodec").is_empty() || s(video, "acodec") == "none");
    let play = match (muxed, audio) {
        (false, Some(a)) => YtPlay {
            url: format!(
                "/api/transcode?src={}&audio={}&copy=1",
                crate::addons::percent(&s(video, "url")),
                crate::addons::percent(&a)
            ),
            audio: None,
            title: title.clone(),
            transcode: true,
        },
        _ => YtPlay {
            url: s(video, "url"),
            audio: None,
            title: title.clone(),
            transcode: false,
        },
    };
    Ok((id, title, play))
}
