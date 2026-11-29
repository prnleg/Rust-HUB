//! hub-server v0: the Rust-HUB "brain" on the home server.
//!
//! - Reads Stremio add-ons (manifest URLs in HUB_ADDONS), builds Home / Movies / Series rows.
//! - Serves images already sized for the TV (posters, hero backdrops with fades baked in).
//!
//! Settings: /etc/rust-hub/hub.toml + env overrides (see settings.rs).

mod account;
mod addons;
mod api;
mod backup;
mod cover;
#[cfg(feature = "torrent")]
mod engine;
mod gameart;
mod history;
mod images;
mod netguard;
mod settings;
mod title;
mod tracks;
mod transcode;
mod tv;
mod weather;
mod youtube;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use tokio::sync::{Mutex, Semaphore};

const HOME_TTL: Duration = Duration::from_secs(30 * 60);

pub struct AppState {
    http: reqwest::Client,
    /// For URLs that come from clients / add-ons: redirects must stay on the public internet.
    web: reqwest::Client,
    /// Shared secret the Pi sends as `x-hub-key` (HUB_KEY). Every route but /health needs it.
    key: Option<String>,
    /// Built-in torrent engine (feature `torrent`, engine.url = "builtin").
    #[cfg(feature = "torrent")]
    engine: Option<Arc<engine::Engine>>,
    /// Add-ons from HUB_ADDONS (used alone when no Stremio account is signed in).
    addons: Vec<String>,
    account: account::Account,
    /// Live TV (Pluto TV, M3U lists).
    tv: Arc<tv::Tv>,
    home: Mutex<Option<(Instant, Arc<hub_protocol::Home>)>>,
    cache_dir: PathBuf,
    /// Image work is CPU heavy: at most 2 at a time (the server runs other things).
    img_jobs: Semaphore,
    weather: weather::WeatherCache,
    /// Parsed manifests (resources per add-on), refreshed every 6 h.
    addon_info: Mutex<Option<(Instant, Arc<Vec<addons::AddonInfo>>)>>,
    sessions: transcode::Sessions,
    covers: cover::Covers,
    game_art: gameart::GameArt,
    history: history::History,
}

pub type Shared = Arc<AppState>;

#[tokio::main]
async fn main() {
    let conf = settings::get();
    let addons = conf.addons.clone();
    let cache_dir = conf.cache_dir.clone();
    std::fs::create_dir_all(cache_dir.join("img")).expect("create cache dir");
    eprintln!(
        "engine: {} · transcode: {} · youtube: {}",
        conf.engine, conf.transcode, conf.youtube
    );
    if conf.engine == "builtin" && !cfg!(feature = "torrent") {
        eprintln!(
            "WARNING: engine.url = \"builtin\" but this build has no torrent engine (feature `torrent`): torrent streams are hidden"
        );
    }

    let http = reqwest::Client::builder()
        .user_agent("rust-hub/0.1")
        .timeout(Duration::from_secs(15))
        .build()
        .expect("http client");

    let history = history::History::load(cache_dir.join("history.json"));
    let account = account::Account::load(cache_dir.join("stremio.json"));
    let key = conf.key.clone();
    if key.is_none() {
        eprintln!("WARNING: HUB_KEY not set: the API is open to the whole network");
    }
    let state = Arc::new(AppState {
        http,
        web: netguard::untrusted_client(),
        key,
        #[cfg(feature = "torrent")]
        engine: if conf.engine == "builtin" {
            match engine::Engine::start(conf.cache_dir.join("torrents")).await {
                Ok(e) => Some(e),
                Err(e) => {
                    eprintln!("{e}");
                    None
                }
            }
        } else {
            None
        },
        addons,
        account,
        tv: Arc::new(tv::Tv::default()),
        home: Mutex::new(None),
        cache_dir,
        img_jobs: Semaphore::new(2),
        weather: weather::WeatherCache::default(),
        addon_info: Mutex::new(None),
        sessions: transcode::Sessions::default(),
        covers: cover::Covers::default(),
        game_art: gameart::GameArt::default(),
        history,
    });

    let api = Router::new()
        .route("/api/home", get(api::home))
        .route("/api/weather", get(api::weather_handler))
        .route("/api/meta/{kind}/{id}", get(api::meta_handler))
        .route("/api/streams/{kind}/{id}", get(api::streams_handler))
        .route("/api/similar/{kind}/{id}", get(api::similar_handler))
        .route("/api/search", get(api::search_handler))
        .route("/api/youtube/play/{id}", get(api::youtube_play))
        .route("/api/youtube/info/{id}", get(api::youtube_info))
        .route("/api/tv", get(api::tv_handler))
        .route("/api/tv/play/{id}", get(api::tv_play))
        .route(
            "/api/tv/favorite/{id}",
            axum::routing::post(api::tv_favorite),
        )
        .route("/api/cover", get(api::cover_handler))
        .route("/api/refresh", axum::routing::post(api::refresh_handler))
        .route(
            "/api/history/clear",
            axum::routing::post(api::history_clear),
        )
        .route(
            "/api/history/remove/{id}",
            axum::routing::post(api::history_remove),
        )
        .route("/api/speedtest", get(api::speedtest))
        .route("/api/library", axum::routing::post(api::library_handler))
        .route("/api/gameart", get(api::gameart_handler))
        .route("/api/account", get(api::account_get))
        .route(
            "/api/account/login",
            axum::routing::post(api::account_login),
        )
        .route(
            "/api/account/logout",
            axum::routing::post(api::account_logout),
        )
        .route("/api/transcode", get(transcode::transcode))
        .route("/api/progress", axum::routing::post(api::progress_handler))
        .route("/api/probe", get(transcode::probe))
        .route("/api/tracks", get(tracks::tracks))
        .route("/img/{kind}/{key}", get(api::image))
        .route(
            "/api/backup/{name}",
            axum::routing::post(backup::put)
                .layer(axum::extract::DefaultBodyLimit::max(backup::MAX)),
        )
        .route("/api/backup/{name}/latest", get(backup::latest))
        .route_layer(axum::middleware::from_fn_with_state(
            state.clone(),
            require_key,
        ))
        // Request bodies are tiny JSON: 64 KB is plenty.
        .layer(axum::extract::DefaultBodyLimit::max(64 * 1024));
    let app = Router::new().route("/health", get(|| async { "ok" }));
    // Torrent engine links are signed per file (no key header from the player).
    #[cfg(feature = "torrent")]
    let app = app
        .route("/engine/{hash}/{idx}", get(engine::stream))
        .route("/engine/{hash}/{idx}/stats.json", get(engine::stats));
    state.tv.spawn_live_checks();
    // HUB_ALLOW: only these clients connect at all (on top of the key), /health included.
    let app = app
        .merge(api)
        .layer(axum::middleware::from_fn(allow_client))
        .with_state(state);
    if !conf.allow.is_empty() {
        eprintln!("clients allowed: {:?}", conf.allow);
    }

    if conf.youtube {
        youtube::spawn_updater();
    }
    let listener = tokio::net::TcpListener::bind(conf.listen.as_str())
        .await
        .expect("bind");
    eprintln!("hub-server listening on {}", conf.listen);
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await
    .expect("serve");
}

/// Drop connections from addresses outside HUB_ALLOW before anything else runs.
async fn allow_client(
    axum::extract::ConnectInfo(peer): axum::extract::ConnectInfo<std::net::SocketAddr>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    if netguard::client_allowed(peer.ip(), &settings::get().allow) {
        next.run(req).await
    } else {
        StatusCode::FORBIDDEN.into_response()
    }
}

/// Every route except /health: `x-hub-key` must match HUB_KEY (compared in constant time).
async fn require_key(
    State(st): State<Shared>,
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Response {
    let Some(key) = &st.key else {
        return next.run(req).await;
    };
    let given = req
        .headers()
        .get("x-hub-key")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");
    let same = given.len() == key.len()
        && given
            .bytes()
            .zip(key.bytes())
            .fold(0u8, |acc, (a, b)| acc | (a ^ b))
            == 0;
    if same {
        next.run(req).await
    } else {
        StatusCode::UNAUTHORIZED.into_response()
    }
}
