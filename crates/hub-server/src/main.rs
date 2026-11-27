//! hub-server v0: the Rust-HUB "brain" on the home server.
//!
//! - Reads Stremio add-ons (manifest URLs in HUB_ADDONS), builds Home / Movies / Series rows.
//! - Serves images already sized for the TV (posters, hero backdrops with fades baked in).
//!
//! Env: HUB_ADDONS (whitespace-separated manifest URLs), HUB_PORT (7070), HUB_CACHE (/cache).

mod addons;
mod history;
mod images;
mod title;
mod transcode;
mod weather;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Json, Router};
use tokio::sync::{Mutex, Semaphore};

const HOME_TTL: Duration = Duration::from_secs(30 * 60);

pub struct AppState {
    http: reqwest::Client,
    addons: Vec<String>,
    home: Mutex<Option<(Instant, Arc<hub_protocol::Home>)>>,
    cache_dir: PathBuf,
    /// Image work is CPU heavy: at most 2 at a time (the server runs other things).
    img_jobs: Semaphore,
    weather: weather::WeatherCache,
    /// Parsed manifests (resources per add-on), refreshed every 6 h.
    addon_info: Mutex<Option<(Instant, Arc<Vec<addons::AddonInfo>>)>>,
    sessions: transcode::Sessions,
    history: history::History,
}

pub type Shared = Arc<AppState>;

#[tokio::main]
async fn main() {
    let addons: Vec<String> = std::env::var("HUB_ADDONS")
        .unwrap_or_else(|_| "https://v3-cinemeta.strem.io/manifest.json".into())
        // Whitespace-separated: add-on URLs can contain commas (Torrentio options).
        .split_whitespace()
        .map(str::to_string)
        .collect();
    let port: u16 = std::env::var("HUB_PORT")
        .ok()
        .and_then(|p| p.parse().ok())
        .unwrap_or(7070);
    let cache_dir = PathBuf::from(std::env::var("HUB_CACHE").unwrap_or_else(|_| "/cache".into()));
    std::fs::create_dir_all(cache_dir.join("img")).expect("create cache dir");

    let http = reqwest::Client::builder()
        .user_agent("rust-hub/0.1")
        .timeout(Duration::from_secs(15))
        .build()
        .expect("http client");

    let history = history::History::load(cache_dir.join("history.json"));
    let state = Arc::new(AppState {
        http,
        addons,
        home: Mutex::new(None),
        cache_dir,
        img_jobs: Semaphore::new(2),
        weather: weather::WeatherCache::default(),
        addon_info: Mutex::new(None),
        sessions: transcode::Sessions::default(),
        history,
    });

    let app = Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/api/home", get(home))
        .route("/api/weather", get(weather_handler))
        .route("/api/meta/{kind}/{id}", get(meta_handler))
        .route("/api/streams/{kind}/{id}", get(streams_handler))
        .route("/api/transcode", get(transcode::transcode))
        .route("/api/progress", axum::routing::post(progress_handler))
        .route("/api/probe", get(transcode::probe))
        .route("/img/{kind}/{key}", get(image))
        .with_state(state);

    let listener = tokio::net::TcpListener::bind(("0.0.0.0", port))
        .await
        .expect("bind");
    eprintln!("hub-server listening on :{port}");
    axum::serve(listener, app).await.expect("serve");
}

async fn home(State(st): State<Shared>) -> Response {
    let cached = {
        let c = st.home.lock().await;
        c.as_ref()
            .filter(|(at, _)| at.elapsed() < HOME_TTL)
            .map(|(_, h)| h.clone())
    };
    let h = match cached {
        Some(h) => h,
        None => {
            let h = Arc::new(addons::build_home(&st.http, &st.addons).await);
            *st.home.lock().await = Some((Instant::now(), h.clone()));
            h
        }
    };
    // "Continue watching" is live (not cached): first row on Home.
    let mut h = h.as_ref().clone();
    if let (Some(row), Some(tab)) = (st.history.row().await, h.tabs.first_mut()) {
        tab.rows.insert(0, row);
    }
    Json(h).into_response()
}

async fn image(State(st): State<Shared>, Path((kind, key)): Path<(String, String)>) -> Response {
    let Some(kind) = images::Kind::parse(&kind) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match images::get(&st, kind, &key).await {
        Ok(bytes) => (
            [
                (header::CONTENT_TYPE, "image/jpeg"),
                (header::CACHE_CONTROL, "public, max-age=604800"),
            ],
            bytes,
        )
            .into_response(),
        Err(e) => {
            eprintln!("img {key}: {e}");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

async fn weather_handler(State(st): State<Shared>) -> Response {
    match weather::get(&st.http, &st.cache_dir, &st.weather).await {
        Ok(w) => Json(w).into_response(),
        Err(e) => {
            eprintln!("weather: {e}");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

async fn addon_info(st: &AppState) -> Arc<Vec<addons::AddonInfo>> {
    let mut g = st.addon_info.lock().await;
    if let Some((at, a)) = g.as_ref()
        && at.elapsed() < Duration::from_secs(6 * 3600)
        && !a.is_empty()
    {
        return a.clone();
    }
    let a = Arc::new(addons::load_addons(&st.http, &st.addons).await);
    *g = Some((Instant::now(), a.clone()));
    a
}

async fn meta_handler(
    State(st): State<Shared>,
    Path((kind, id)): Path<(String, String)>,
) -> Response {
    let a = addon_info(&st).await;
    match title::meta(&st.http, &a, &kind, &id).await {
        Ok(mut m) => {
            m.resume = st.history.resume(&id).await;
            Json(m).into_response()
        }
        Err(e) => {
            eprintln!("meta {kind}/{id}: {e}");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

async fn streams_handler(
    State(st): State<Shared>,
    Path((kind, id)): Path<(String, String)>,
) -> Response {
    let a = addon_info(&st).await;
    Json(title::streams(&st.http, &a, &kind, &id).await).into_response()
}

async fn progress_handler(
    State(st): State<Shared>,
    Json(p): Json<hub_protocol::Progress>,
) -> Response {
    // Finished an episode? Find the next one so "Continue watching" moves on.
    let mut next = None;
    if p.kind == "series" && p.duration > 0.0 && p.position / p.duration >= 0.92 {
        let a = addon_info(&st).await;
        if let Ok(m) = title::meta(&st.http, &a, "series", &p.id).await {
            let eps: Vec<_> = m.seasons.iter().flat_map(|s| s.episodes.iter()).collect();
            if let Some(i) = eps.iter().position(|e| e.id == p.video_id)
                && let Some(n) = eps.get(i + 1)
            {
                next = Some((
                    n.id.clone(),
                    format!("S{} E{}", n.season, n.episode),
                    n.title.clone(),
                ));
            }
        }
    }
    st.history.update(p, next).await;
    StatusCode::NO_CONTENT.into_response()
}
