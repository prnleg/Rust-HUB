//! Talking to hub-server: home rows (JSON) and images (JPEG, already sized for the TV).
//! Network + JPEG decode run on worker threads; results are handed to the UI thread.

use std::sync::{Arc, Mutex, mpsc};

use slint::{Rgb8Pixel, SharedPixelBuffer};

pub fn server_url() -> String {
    std::env::var("HUB_SERVER").unwrap_or_else(|_| crate::cfg().server.url.clone())
}

/// Shared secret for hub-server (`x-hub-key`): HUB_SERVER_KEY, else server.key_file.
pub fn server_key() -> &'static str {
    static KEY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    KEY.get_or_init(|| {
        std::env::var("HUB_SERVER_KEY")
            .ok()
            .map(|k| k.trim().to_string())
            .unwrap_or_else(|| crate::cfg().server_key())
    })
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    let mut resp = ureq::get(url)
        .header("x-hub-key", server_key())
        .call()
        .map_err(|e| format!("{url}: {e}"))?;
    resp.body_mut()
        .with_config()
        .limit(20 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("{url}: {e}"))
}

pub fn fetch_home(base: &str) -> Result<hub_protocol::Home, String> {
    let bytes = get(&format!("{base}/api/home?tz={}", tz_minutes()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("home json: {e}"))
}

pub fn fetch_meta(base: &str, kind: &str, id: &str) -> Result<hub_protocol::Meta, String> {
    let bytes = get(&format!("{base}/api/meta/{kind}/{id}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("meta json: {e}"))
}

pub fn fetch_streams(base: &str, kind: &str, id: &str) -> Result<hub_protocol::Streams, String> {
    let bytes = get(&format!("{base}/api/streams/{kind}/{id}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("streams json: {e}"))
}

/// Percent-encode for a query value.
fn enc(q: &str) -> String {
    q.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// Stream picker: "Audio: Portuguese 5.1 · English stereo  ·  Subtitles: Portuguese".
pub fn fetch_tracks(base: &str, url: &str) -> Result<String, String> {
    let bytes = get(&format!("{base}/api/tracks?src={}", enc(url)))?;
    let v: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|e| format!("tracks json: {e}"))?;
    let list = |k: &str| -> Vec<String> {
        v[k].as_array()
            .into_iter()
            .flatten()
            .filter_map(|x| x.as_str().map(str::to_string))
            .collect()
    };
    let (audio, subs) = (list("audio"), list("subs"));
    if audio.is_empty() {
        return Err("no audio tracks found".into());
    }
    let mut s = format!("Audio: {}", audio.join(" · "));
    if !subs.is_empty() {
        s.push_str(&format!(
            "   ·   Subtitles in the file: {}",
            subs.join(", ")
        ));
    }
    Ok(s)
}

/// "More like this" for a title (genres comma-separated).
pub fn fetch_similar(
    base: &str,
    kind: &str,
    id: &str,
    genres: &str,
) -> Result<hub_protocol::Row, String> {
    let bytes = get(&format!("{base}/api/similar/{kind}/{id}?g={}", enc(genres)))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("similar json: {e}"))
}

pub fn fetch_search(base: &str, q: &str) -> Result<hub_protocol::Tab, String> {
    let enc = enc(q);
    let bytes = get(&format!("{base}/api/search?q={enc}&tz={}", tz_minutes()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("search json: {e}"))
}

/// POST JSON; a non-2xx answer becomes Err(<body text>) (hub-server puts the reason there).
fn post(url: &str, body: &str) -> Result<Vec<u8>, String> {
    let mut resp = ureq::post(url)
        .header("x-hub-key", server_key())
        .config()
        .http_status_as_error(false)
        .timeout_global(Some(std::time::Duration::from_secs(30)))
        .build()
        .header("content-type", "application/json")
        .send(body)
        .map_err(|e| format!("hub-server: {e}"))?;
    let ok = resp.status().is_success();
    let bytes = resp.body_mut().read_to_vec().map_err(|e| e.to_string())?;
    if ok {
        Ok(bytes)
    } else {
        Err(String::from_utf8_lossy(&bytes).trim().to_string())
    }
}

/// The TV's offset from UTC in minutes (`date +%z`, read once): programme times on TV cards.
pub fn tz_minutes() -> i32 {
    static TZ: std::sync::OnceLock<i32> = std::sync::OnceLock::new();
    *TZ.get_or_init(|| {
        let z = std::process::Command::new("date")
            .arg("+%z")
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_default();
        let sign = if z.starts_with('-') { -1 } else { 1 };
        let d: String = z.chars().filter(char::is_ascii_digit).collect();
        match (d.get(0..2), d.get(2..4)) {
            (Some(h), Some(m)) => {
                sign * (h.parse::<i32>().unwrap_or(0) * 60 + m.parse::<i32>().unwrap_or(0))
            }
            _ => 0,
        }
    })
}

/// Live TV tab (Pluto TV, antenna / M3U channels).
pub fn fetch_tv(base: &str) -> Result<hub_protocol::TvGuide, String> {
    let bytes = get(&format!("{base}/api/tv?tz={}", tz_minutes()))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("tv json: {e}"))
}

/// Ask hub-server to resolve (and cache) a YouTube / TV link ahead of A. Result ignored.
pub fn prefetch(base: &str, id: &str) {
    let tv = ["pluto-", "m3u-", "ytlive-"]
        .iter()
        .any(|p| id.starts_with(p));
    let url = if tv {
        format!("{base}/api/tv/play/{id}?prefetch=1")
    } else {
        format!("{base}/api/youtube/play/{id}")
    };
    let _ = get(&url);
}

/// A play link for YouTube (`kind` "youtube") or a TV channel ("tv").
pub fn fetch_youtube(base: &str, id: &str) -> Result<hub_protocol::YtPlay, String> {
    let path = if ["pluto-", "m3u-", "ytlive-"]
        .iter()
        .any(|p| id.starts_with(p))
    {
        "tv/play"
    } else {
        "youtube/play"
    };
    let mut resp = ureq::get(&format!("{base}/api/{path}/{id}"))
        .header("x-hub-key", server_key())
        .config()
        .http_status_as_error(false)
        .build()
        .call()
        .map_err(|e| format!("hub-server: {e}"))?;
    let ok = resp.status().is_success();
    let bytes = resp.body_mut().read_to_vec().map_err(|e| e.to_string())?;
    if !ok {
        return Err(String::from_utf8_lossy(&bytes).trim().to_string());
    }
    serde_json::from_slice(&bytes).map_err(|e| format!("youtube json: {e}"))
}

/// Album art for Now Playing: (cover path, blurred backdrop path).
pub fn fetch_cover(base: &str, artist: &str, album: &str, title: &str) -> Option<(String, String)> {
    let enc = |s: &str| -> String {
        s.bytes()
            .map(|b| {
                if b.is_ascii_alphanumeric() {
                    (b as char).to_string()
                } else {
                    format!("%{b:02X}")
                }
            })
            .collect()
    };
    let bytes = get(&format!(
        "{base}/api/cover?artist={}&album={}&title={}",
        enc(artist),
        enc(album),
        enc(title)
    ))
    .ok()?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    Some((
        v.get("cover")?.as_str()?.to_string(),
        v.get("backdrop")?.as_str()?.to_string(),
    ))
}

pub fn post_json(base: &str, path: &str, body: &str) -> Result<(), String> {
    post(&format!("{base}{path}"), body).map(|_| ())
}

/// Steam box art for a Sunshine app name (poster path), if hub-server finds that exact game.
pub fn fetch_game_art(base: &str, name: &str) -> Option<String> {
    let enc: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    let bytes = get(&format!("{base}/api/gameart?name={enc}")).ok()?;
    let v: serde_json::Value = serde_json::from_slice(&bytes).ok()?;
    Some(v.get("poster")?.as_str()?.to_string())
}

/// POST without a body (hub-server actions: refresh, clear history).
/// POST without a body, JSON answer.
pub fn post_empty_json(base: &str, path: &str) -> Result<serde_json::Value, String> {
    let b = post(&format!("{base}{path}"), "")?;
    serde_json::from_slice(&b).map_err(|e| format!("json: {e}"))
}

pub fn post_empty(base: &str, path: &str) -> Result<(), String> {
    post(&format!("{base}{path}"), "{}").map(|_| ())
}

/// Download 20 MB from hub-server: Mbit/s.
pub fn speed_test(base: &str) -> Result<f64, String> {
    let t = std::time::Instant::now();
    let mut resp = ureq::get(&format!("{base}/api/speedtest?mb=20"))
        .header("x-hub-key", server_key())
        .call()
        .map_err(|e| e.to_string())?;
    let n = resp
        .body_mut()
        .with_config()
        .limit(60 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| e.to_string())?
        .len();
    Ok(n as f64 * 8.0 / 1e6 / t.elapsed().as_secs_f64())
}

pub fn fetch_account(base: &str) -> Result<hub_protocol::Account, String> {
    let bytes = get(&format!("{base}/api/account"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("account json: {e}"))
}

/// Stremio sign-in through hub-server (it keeps only the auth key).
pub fn login(base: &str, email: &str, password: &str) -> Result<hub_protocol::Account, String> {
    let body = serde_json::json!({"email": email, "password": password}).to_string();
    let bytes = post(&format!("{base}/api/account/login"), &body)?;
    serde_json::from_slice(&bytes).map_err(|e| format!("account json: {e}"))
}

pub fn logout(base: &str) -> Result<hub_protocol::Account, String> {
    let bytes = post(&format!("{base}/api/account/logout"), "{}")?;
    serde_json::from_slice(&bytes).map_err(|e| format!("account json: {e}"))
}

pub fn fetch_weather(base: &str) -> Result<hub_protocol::Weather, String> {
    let bytes = get(&format!("{base}/api/weather"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("weather json: {e}"))
}

/// A decoded image, ready to become a `slint::Image` on the UI thread.
pub struct Decoded {
    pub path: String,
    pub buf: SharedPixelBuffer<Rgb8Pixel>,
    /// Average colour (for gradients while/where images aren't shown).
    pub avg: [u8; 3],
}

pub fn load(base: &str, path: &str) -> Result<Decoded, String> {
    // The skin's background colour: hub-server bakes fades / rounded corners in it.
    let bytes = get(&format!("{base}{path}?bg={}", crate::skin::bg_hex()))?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .map_err(|e| format!("{path}: {e}"))?
        .to_rgb8();
    let (w, h) = img.dimensions();
    let raw = img.as_raw();
    let (mut sum, mut n) = ([0u64; 3], 0u64);
    for px in raw.as_chunks::<3>().0.iter().step_by(16) {
        for c in 0..3 {
            sum[c] += px[c] as u64;
        }
        n += 1;
    }
    let avg = if n == 0 {
        [40, 40, 48]
    } else {
        sum.map(|s| (s / n) as u8)
    };
    Ok(Decoded {
        path: path.to_string(),
        buf: SharedPixelBuffer::clone_from_slice(raw, w, h),
        avg,
    })
}

/// A small pool of worker threads fetching + decoding images.
#[derive(Clone)]
pub struct Loader {
    tx: mpsc::Sender<String>,
}

impl Loader {
    pub fn spawn(
        name: &str,
        base: String,
        threads: usize,
        done: impl Fn(Result<Decoded, String>) + Send + Sync + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<String>();
        let rx = Arc::new(Mutex::new(rx));
        let done = Arc::new(done);
        for i in 0..threads {
            let (rx, done, base) = (rx.clone(), done.clone(), base.clone());
            std::thread::Builder::new()
                .name(format!("{name}-{i}"))
                .spawn(move || {
                    loop {
                        let Ok(path) = rx.lock().map(|r| r.recv()) else {
                            return;
                        };
                        let Ok(path) = path else { return };
                        done(load(&base, &path).map_err(|e| format!("{path}|{e}")));
                    }
                })
                .expect("spawn loader");
        }
        Self { tx }
    }

    pub fn request(&self, path: &str) {
        let _ = self.tx.send(path.to_string());
    }
}
