//! Built-in torrent streaming engine (cargo feature `torrent`): replaces stremio-server on a
//! standalone device. One file of a torrent is streamed over HTTP with Range support (mpv seeks
//! inside it), pieces are fetched in playback order by librqbit.
//!
//!   GET /engine/{hash}/{idx}?sig=..               the file (206 with Range)
//!   GET /engine/{hash}/{idx}/stats.json?sig=..    {"peers": n, "downloadSpeed": bytes/s}
//!
//! `sig` = first 16 hex of sha256(key:hash/idx): links handed to the player only work for that
//! one file, and the key itself never travels in a URL. Downloaded data is deleted after 30 min
//! without playback (small SD cards).

use std::collections::{HashMap, HashSet};
use std::io::SeekFrom;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use librqbit::api::TorrentIdOrHash;
use librqbit::{AddTorrent, AddTorrentOptions, ManagedTorrent, Session, SessionOptions};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncSeekExt};
use tokio::sync::Mutex;
use tokio_util::io::ReaderStream;

use crate::Shared;

/// Public trackers added to every magnet (Torrentio gives only the hash; DHT is slow to start).
const TRACKERS: [&str; 6] = [
    "udp://tracker.opentrackr.org:1337/announce",
    "udp://open.demonii.com:1337/announce",
    "udp://open.stealth.si:80/announce",
    "udp://tracker.torrent.eu.org:451/announce",
    "udp://exodus.desync.com:6969/announce",
    "udp://tracker.openbittorrent.com:6969/announce",
];
const IDLE_DELETE: Duration = Duration::from_secs(30 * 60);

struct Entry {
    handle: Arc<ManagedTorrent>,
    files: HashSet<usize>,
    last_used: Instant,
}

pub struct Engine {
    session: Arc<Session>,
    torrents: Mutex<HashMap<String, Entry>>,
}

/// Link signature for one file (see module docs).
pub fn sig(key: &str, hash: &str, idx: usize) -> String {
    let d = Sha256::digest(format!("{key}:{}/{idx}", hash.to_lowercase()).as_bytes());
    d.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

fn valid_hash(h: &str) -> bool {
    h.len() == 40 && h.bytes().all(|b| b.is_ascii_hexdigit())
}

impl Engine {
    pub async fn start(dir: PathBuf) -> Result<Arc<Self>, String> {
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        let session = Session::new_with_opts(
            dir,
            SessionOptions {
                fastresume: false,
                persistence: None,
                ratelimits: librqbit::limits::LimitsConfig {
                    download_bps: std::num::NonZeroU32::new(crate::settings::get().engine_down_bps),
                    upload_bps: std::num::NonZeroU32::new(crate::settings::get().engine_up_bps),
                },
                ..Default::default()
            },
        )
        .await
        .map_err(|e| format!("torrent engine: {e:#}"))?;
        let engine = Arc::new(Self {
            session,
            torrents: Mutex::new(HashMap::new()),
        });
        // Housekeeping: drop (and delete) torrents nobody played for a while.
        let e = engine.clone();
        tokio::spawn(async move {
            loop {
                tokio::time::sleep(Duration::from_secs(300)).await;
                let old: Vec<(String, Arc<ManagedTorrent>)> = {
                    let mut g = e.torrents.lock().await;
                    let stale: Vec<String> = g
                        .iter()
                        .filter(|(_, v)| v.last_used.elapsed() > IDLE_DELETE)
                        .map(|(k, _)| k.clone())
                        .collect();
                    stale
                        .into_iter()
                        .filter_map(|k| g.remove(&k).map(|v| (k, v.handle)))
                        .collect()
                };
                for (hash, h) in old {
                    eprintln!("engine: removing idle torrent {hash}");
                    let _ = e.session.delete(TorrentIdOrHash::Id(h.id()), true).await;
                }
            }
        });
        Ok(engine)
    }

    /// The torrent, added on first use, with `idx` among the files it downloads.
    async fn torrent(&self, hash: &str, idx: usize) -> Result<Arc<ManagedTorrent>, String> {
        let hash = hash.to_lowercase();
        {
            let mut g = self.torrents.lock().await;
            if let Some(e) = g.get_mut(&hash) {
                e.last_used = Instant::now();
                if e.files.insert(idx) {
                    self.session
                        .update_only_files(&e.handle, &e.files)
                        .await
                        .map_err(|e| e.to_string())?;
                }
                return Ok(e.handle.clone());
            }
        }
        let magnet = format!(
            "magnet:?xt=urn:btih:{hash}{}",
            TRACKERS
                .iter()
                .map(|t| format!("&tr={}", crate::addons::percent(t)))
                .collect::<String>()
        );
        let added = self
            .session
            .add_torrent(
                AddTorrent::from_url(magnet),
                Some(AddTorrentOptions {
                    only_files: Some(vec![idx]),
                    overwrite: true,
                    ..Default::default()
                }),
            )
            .await
            .map_err(|e| format!("add torrent: {e:#}"))?;
        let handle = added.into_handle().ok_or("torrent not added")?;
        tokio::time::timeout(Duration::from_secs(60), handle.wait_until_initialized())
            .await
            .map_err(|_| "no peers answered within 60 s".to_string())?
            .map_err(|e| e.to_string())?;
        self.torrents.lock().await.insert(
            hash,
            Entry {
                handle: handle.clone(),
                files: HashSet::from([idx]),
                last_used: Instant::now(),
            },
        );
        Ok(handle)
    }
}

#[derive(serde::Deserialize)]
pub struct SigQuery {
    #[serde(default)]
    sig: String,
}

fn check(st: &Shared, hash: &str, idx: usize, given: &str) -> Result<Arc<Engine>, Response> {
    let Some(engine) = st.engine.clone() else {
        return Err((StatusCode::NOT_FOUND, "built-in engine is off").into_response());
    };
    if !valid_hash(hash) {
        return Err(StatusCode::BAD_REQUEST.into_response());
    }
    let key = st.key.clone().unwrap_or_default();
    if key.is_empty() || given != sig(&key, hash, idx) {
        return Err(StatusCode::UNAUTHORIZED.into_response());
    }
    Ok(engine)
}

/// `bytes=a-b` / `bytes=a-` -> (start, end inclusive).
fn range(headers: &HeaderMap, len: u64) -> Option<(u64, u64)> {
    let v = headers
        .get(header::RANGE)?
        .to_str()
        .ok()?
        .strip_prefix("bytes=")?;
    let (a, b) = v.split_once('-')?;
    let start: u64 = a.trim().parse().ok()?;
    let end: u64 = if b.trim().is_empty() {
        len.checked_sub(1)?
    } else {
        b.trim().parse::<u64>().ok()?.min(len.checked_sub(1)?)
    };
    (start <= end).then_some((start, end))
}

pub async fn stream(
    State(st): State<Shared>,
    Path((hash, idx)): Path<(String, usize)>,
    Query(q): Query<SigQuery>,
    headers: HeaderMap,
) -> Response {
    let engine = match check(&st, &hash, idx, &q.sig) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let handle = match engine.torrent(&hash, idx).await {
        Ok(h) => h,
        Err(e) => {
            eprintln!("engine {hash}/{idx}: {e}");
            return (StatusCode::BAD_GATEWAY, e).into_response();
        }
    };
    let mut file = match handle.stream(idx).await {
        Ok(f) => f,
        Err(e) => return (StatusCode::NOT_FOUND, e.to_string()).into_response(),
    };
    let len = file.len();
    let (status, start, end) = match range(&headers, len) {
        Some((a, b)) => (StatusCode::PARTIAL_CONTENT, a, b),
        None => (StatusCode::OK, 0, len.saturating_sub(1)),
    };
    if file.seek(SeekFrom::Start(start)).await.is_err() {
        return StatusCode::RANGE_NOT_SATISFIABLE.into_response();
    }
    let count = end + 1 - start;
    let mut resp = Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/octet-stream")
        .header(header::ACCEPT_RANGES, "bytes")
        .header(header::CONTENT_LENGTH, count)
        .header(header::CACHE_CONTROL, "no-store");
    if status == StatusCode::PARTIAL_CONTENT {
        resp = resp.header(header::CONTENT_RANGE, format!("bytes {start}-{end}/{len}"));
    }
    resp.body(Body::from_stream(ReaderStream::with_capacity(
        file.take(count),
        64 * 1024,
    )))
    .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// Same shape the player reads from stremio-server: peers + download speed.
pub async fn stats(
    State(st): State<Shared>,
    Path((hash, idx)): Path<(String, usize)>,
    Query(q): Query<SigQuery>,
) -> Response {
    let engine = match check(&st, &hash, idx, &q.sig) {
        Ok(e) => e,
        Err(r) => return r,
    };
    let g = engine.torrents.lock().await;
    let Some(e) = g.get(&hash.to_lowercase()) else {
        return axum::Json(serde_json::json!({"peers": 0, "downloadSpeed": 0})).into_response();
    };
    let s = e.handle.stats();
    let (peers, speed) = s.live.as_ref().map_or((0, 0.0), |l| {
        (
            l.snapshot.peer_stats.live,
            l.download_speed.mbps * 1024.0 * 1024.0,
        )
    });
    axum::Json(serde_json::json!({"peers": peers, "downloadSpeed": speed})).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranges() {
        let mut h = HeaderMap::new();
        h.insert(header::RANGE, "bytes=100-".parse().unwrap());
        assert_eq!(range(&h, 1000), Some((100, 999)));
        h.insert(header::RANGE, "bytes=0-1999".parse().unwrap());
        assert_eq!(range(&h, 1000), Some((0, 999)));
        h.insert(header::RANGE, "bytes=900-100".parse().unwrap());
        assert_eq!(range(&h, 1000), None);
    }

    #[test]
    fn signatures_are_per_file() {
        let h = "0123456789abcdef0123456789abcdef01234567";
        assert_ne!(sig("k", h, 0), sig("k", h, 1));
        assert_eq!(sig("k", h, 0), sig("k", &h.to_uppercase(), 0));
        assert_eq!(sig("k", h, 0).len(), 16);
    }
}
