//! HTTP handlers (routes are listed in main.rs). Every route except /health needs the key.

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::Json;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::{
    AppState, HOME_TTL, Shared, account, addons, cover, gameart, images, settings, title, weather,
    youtube,
};

pub async fn home(
    State(st): State<Shared>,
    axum::extract::Query(q): axum::extract::Query<TzQuery>,
) -> Response {
    let cached = {
        let c = st.home.lock().await;
        c.as_ref()
            .filter(|(at, _)| at.elapsed() < HOME_TTL)
            .map(|(_, h)| h.clone())
    };
    let h = match cached {
        Some(h) => h,
        None => {
            let urls = addon_urls(&st).await;
            let h = Arc::new(addons::build_home(&st.http, &urls).await);
            *st.home.lock().await = Some((Instant::now(), h.clone()));
            h
        }
    };
    // "Continue watching" is live (not cached): first row on Home.
    let mut h = h.as_ref().clone();
    if let Some(tab) = h.tabs.first_mut() {
        // "My list" (Stremio library) second, when signed in.
        if let Some(row) = st
            .account
            .library(&st.http)
            .await
            .filter(|r| !r.items.is_empty())
        {
            tab.rows.insert(0, row);
        }
        if let Some(row) = st.history.row().await {
            tab.rows.insert(0, row);
        }
        // "Live TV" after Continue watching / My list (fresh: what's on changes).
        let chans = st.tv.all(&st.http).await;
        let favs = st.tv.favorites().await;
        if let Some(row) = crate::tv::home_row(&chans, &favs, q.tz.clamp(-720, 840)) {
            let at = tab
                .rows
                .iter()
                .take_while(|r| r.title == "Continue watching" || r.title == "My list")
                .count();
            tab.rows.insert(at, row);
        }
    }
    Json(h).into_response()
}

#[derive(serde::Deserialize)]
pub struct ImageQuery {
    /// Skin background colour "RRGGBB": fades and rounded corners are baked in it.
    #[serde(default)]
    bg: String,
}

pub async fn image(
    State(st): State<Shared>,
    Path((kind, key)): Path<(String, String)>,
    axum::extract::Query(q): axum::extract::Query<ImageQuery>,
) -> Response {
    let Some(kind) = images::Kind::parse(&kind) else {
        return StatusCode::NOT_FOUND.into_response();
    };
    let bg = images::parse_bg(&q.bg).unwrap_or(images::BG);
    match images::get(&st, kind, &key, bg).await {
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

pub async fn weather_handler(State(st): State<Shared>) -> Response {
    match weather::get(&st.http, &st.cache_dir, &st.weather).await {
        Ok(w) => Json(w).into_response(),
        Err(e) => {
            eprintln!("weather: {e}");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

pub async fn addon_info(st: &AppState) -> Arc<Vec<addons::AddonInfo>> {
    let mut g = st.addon_info.lock().await;
    if let Some((at, a)) = g.as_ref()
        && at.elapsed() < Duration::from_secs(6 * 3600)
        && !a.is_empty()
    {
        return a.clone();
    }
    st.account.refresh_addons(&st.http).await;
    let urls = addon_urls(st).await;
    let a = Arc::new(addons::load_addons(&st.http, &urls).await);
    *g = Some((Instant::now(), a.clone()));
    a
}

pub async fn meta_handler(
    State(st): State<Shared>,
    Path((kind, id)): Path<(String, String)>,
) -> Response {
    let a = addon_info(&st).await;
    match title::meta(&st.http, &a, &kind, &id).await {
        Ok(mut m) => {
            m.resume = st.history.resume(&id).await;
            m.in_library = st.account.in_library(&st.http, &id).await;
            Json(m).into_response()
        }
        Err(e) => {
            eprintln!("meta {kind}/{id}: {e}");
            StatusCode::BAD_GATEWAY.into_response()
        }
    }
}

#[derive(serde::Deserialize)]
pub struct SimilarQuery {
    /// Genres, comma-separated.
    #[serde(default)]
    g: String,
}

/// `/api/similar/{kind}/{id}?g=Action,Drama` -> Row "More like this".
pub async fn similar_handler(
    State(st): State<Shared>,
    Path((kind, id)): Path<(String, String)>,
    axum::extract::Query(q): axum::extract::Query<SimilarQuery>,
) -> Response {
    let genres: Vec<String> =
        q.g.split(',')
            .map(|g| g.trim().chars().take(40).collect::<String>())
            .filter(|g| !g.is_empty())
            .take(2)
            .collect();
    if genres.is_empty() {
        return StatusCode::BAD_REQUEST.into_response();
    }
    Json(addons::similar(&st.http, &kind, &id, &genres).await).into_response()
}

pub async fn streams_handler(
    State(st): State<Shared>,
    Path((kind, id)): Path<(String, String)>,
) -> Response {
    let a = addon_info(&st).await;
    Json(title::streams(&st.http, &a, &kind, &id).await).into_response()
}

pub async fn progress_handler(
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
    st.account.sync_progress(&st.http, &p).await;
    st.history.update(p, next).await;
    StatusCode::NO_CONTENT.into_response()
}

#[derive(serde::Deserialize)]
pub struct SearchQuery {
    q: String,
    /// The TV's offset from UTC in minutes (TV channel programme times).
    #[serde(default)]
    tz: i32,
}

/// `/api/search?q=...` -> a Tab with a Movies row and a Series row (empty rows kept, so the
/// shell can say "no series").
pub async fn search_handler(
    State(st): State<Shared>,
    axum::extract::Query(q): axum::extract::Query<SearchQuery>,
) -> Response {
    // At most 100 characters: every search starts yt-dlp and asks each add-on.
    let short: String = q.q.trim().chars().take(100).collect();
    let query = short.as_str();
    if query.chars().count() < 2 {
        return Json(hub_protocol::Tab {
            name: "Search".into(),
            rows: Vec::new(),
        })
        .into_response();
    }
    let urls = addon_urls(&st).await;
    // Add-ons and YouTube in parallel; a YouTube failure just leaves its row out.
    let yt_on = settings::get().youtube;
    let (mut tab, yt) = tokio::join!(addons::search(&st.http, &urls, query), async {
        if yt_on {
            youtube::search(query).await
        } else {
            Err("YouTube is off on this server".to_string())
        }
    });
    match yt {
        Ok(row) => tab.rows.push(row),
        Err(e) => eprintln!("youtube search: {e}"),
    }
    // Live channels (name or what's on now), right after the movies / series.
    let chans = st.tv.all(&st.http).await;
    if let Some(row) = crate::tv::search(&chans, query, q.tz.clamp(-720, 840)) {
        let at = tab.rows.len().min(2);
        tab.rows.insert(at, row);
    }
    Json(tab).into_response()
}

pub async fn addon_urls(st: &AppState) -> Vec<String> {
    account::merge_addons(st.account.get().await.as_ref(), &st.addons)
}

pub async fn account_info(st: &AppState) -> hub_protocol::Account {
    match st.account.get().await {
        Some(a) => hub_protocol::Account {
            signed_in: true,
            email: a.email,
            addons: a.addons.len(),
        },
        None => hub_protocol::Account::default(),
    }
}

/// Login / logout changes the add-ons: drop the cached home and add-on list.
pub async fn forget_caches(st: &AppState) {
    *st.home.lock().await = None;
    *st.addon_info.lock().await = None;
}

pub async fn account_get(State(st): State<Shared>) -> Response {
    Json(account_info(&st).await).into_response()
}

#[derive(serde::Deserialize)]
pub struct LoginBody {
    email: String,
    password: String,
}

pub async fn account_login(State(st): State<Shared>, Json(b): Json<LoginBody>) -> Response {
    match st
        .account
        .login(&st.http, b.email.trim(), &b.password)
        .await
    {
        Ok(_) => {
            forget_caches(&st).await;
            Json(account_info(&st).await).into_response()
        }
        Err(e) => (StatusCode::UNAUTHORIZED, e).into_response(),
    }
}

pub async fn account_logout(State(st): State<Shared>) -> Response {
    st.account.logout(&st.http).await;
    forget_caches(&st).await;
    Json(account_info(&st).await).into_response()
}

pub async fn youtube_play(Path(id): Path<String>) -> Response {
    if !settings::get().youtube {
        return (StatusCode::NOT_FOUND, "YouTube is off on this server").into_response();
    }
    if !youtube::valid_id(&id) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    match youtube::play(&id).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => {
            eprintln!("youtube {id}: {e}");
            (StatusCode::BAD_GATEWAY, e).into_response()
        }
    }
}

#[derive(serde::Deserialize)]
pub struct TzQuery {
    /// The TV's offset from UTC in minutes (programme times).
    #[serde(default)]
    tz: i32,
}

/// `/api/tv?tz=-180` -> the TV tab: big groups with lists inside, recent channels.
pub async fn tv_handler(
    State(st): State<Shared>,
    axum::extract::Query(q): axum::extract::Query<TzQuery>,
) -> Response {
    let chans = st.tv.all(&st.http).await;
    let (recent, favs) = (st.tv.recent().await, st.tv.favorites().await);
    Json(crate::tv::guide(
        &chans,
        &recent,
        &favs,
        q.tz.clamp(-720, 840),
    ))
    .into_response()
}

/// `POST /api/tv/favorite/{id}` -> {"favorite": bool} (toggles).
pub async fn tv_favorite(State(st): State<Shared>, Path(id): Path<String>) -> Response {
    if id.len() > 96
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let fav = st.tv.toggle_favorite(&id).await;
    Json(serde_json::json!({ "favorite": fav })).into_response()
}

#[derive(serde::Deserialize)]
pub struct PrefetchQuery {
    /// 1 = the menu is only looking ahead (focused card): resolve, but don't count as watched.
    #[serde(default)]
    prefetch: u8,
}

/// `/api/tv/play/{id}` -> a stream link for one channel (same shape as YouTube).
pub async fn tv_play(
    State(st): State<Shared>,
    Path(id): Path<String>,
    axum::extract::Query(q): axum::extract::Query<PrefetchQuery>,
) -> Response {
    if id.len() > 96
        || !id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.~".contains(&b))
    {
        return StatusCode::BAD_REQUEST.into_response();
    }
    match st.tv.play(&st.http, &id, q.prefetch != 1).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => {
            eprintln!("tv {id}: {e}");
            (StatusCode::BAD_GATEWAY, e).into_response()
        }
    }
}

/// `/api/youtube/info/{id}` -> three text lines: title, channel, thumbnail URL (YouTube oEmbed).
/// Plain text so the phone remote (no JSON library) can read it.
pub async fn youtube_info(State(st): State<Shared>, Path(id): Path<String>) -> Response {
    if !youtube::valid_id(&id) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let url = format!(
        "https://www.youtube.com/oembed?format=json&url=https://www.youtube.com/watch?v={id}"
    );
    let v: serde_json::Value = match st.http.get(&url).send().await {
        Ok(r) if r.status().is_success() => r.json().await.unwrap_or_default(),
        _ => return StatusCode::NOT_FOUND.into_response(),
    };
    let line = |k: &str| {
        v[k].as_str()
            .unwrap_or("")
            .replace(['\r', '\n'], " ")
            .trim()
            .to_string()
    };
    format!(
        "{}\n{}\nhttps://i.ytimg.com/vi/{id}/mqdefault.jpg\n",
        line("title"),
        line("author_name")
    )
    .into_response()
}

#[derive(serde::Deserialize)]
pub struct CoverQuery {
    #[serde(default)]
    artist: String,
    #[serde(default)]
    album: String,
    #[serde(default)]
    title: String,
}

/// `/api/cover?artist=&album=&title=` -> {"cover": "/img/cover/..", "backdrop": "/img/blur/.."}
pub async fn cover_handler(
    State(st): State<Shared>,
    axum::extract::Query(q): axum::extract::Query<CoverQuery>,
) -> Response {
    match cover::find(
        &st.http,
        &st.covers,
        q.artist.trim(),
        q.album.trim(),
        q.title.trim(),
    )
    .await
    {
        Some((cover, backdrop)) => {
            Json(serde_json::json!({"cover": cover, "backdrop": backdrop})).into_response()
        }
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

/// Settings → Refresh: re-read the account's add-ons and rebuild catalogs on the next /api/home.
pub async fn refresh_handler(State(st): State<Shared>) -> Response {
    st.account.refresh_addons(&st.http).await;
    forget_caches(&st).await;
    StatusCode::NO_CONTENT.into_response()
}

pub async fn history_clear(State(st): State<Shared>) -> Response {
    st.history.clear().await;
    StatusCode::NO_CONTENT.into_response()
}

pub async fn history_remove(State(st): State<Shared>, Path(id): Path<String>) -> Response {
    st.history.remove(&id).await;
    StatusCode::NO_CONTENT.into_response()
}

#[derive(serde::Deserialize)]
pub struct SpeedQuery {
    #[serde(default)]
    mb: u32,
}

/// `/api/speedtest?mb=N`: N MB (max 50) of zeros, to measure the Pi's Wi-Fi throughput.
pub async fn speedtest(axum::extract::Query(q): axum::extract::Query<SpeedQuery>) -> Response {
    static CHUNK: [u8; 64 * 1024] = [0; 64 * 1024];
    let chunks = q.mb.clamp(1, 50) as usize * 16;
    let stream = futures::stream::iter(
        (0..chunks)
            .map(|_| Ok::<_, std::convert::Infallible>(axum::body::Bytes::from_static(&CHUNK))),
    );
    (
        [(header::CACHE_CONTROL, "no-store")],
        axum::body::Body::from_stream(stream),
    )
        .into_response()
}

#[derive(serde::Deserialize)]
pub struct LibraryBody {
    kind: String,
    id: String,
    name: String,
    /// Our image path (`/img/poster/...`); the source URL is stored in the account.
    #[serde(default)]
    poster: String,
    add: bool,
}

/// Title page → "My list" button: add to / remove from the Stremio library.
pub async fn library_handler(State(st): State<Shared>, Json(b): Json<LibraryBody>) -> Response {
    match st
        .account
        .set_in_library(&st.http, &b.kind, &b.id, &b.name, &b.poster, b.add)
        .await
    {
        Ok(()) => StatusCode::NO_CONTENT.into_response(),
        Err(e) => (StatusCode::BAD_GATEWAY, e).into_response(),
    }
}

#[derive(serde::Deserialize)]
pub struct GameArtQuery {
    name: String,
}

/// `/api/gameart?name=<Sunshine app>` -> {"poster": "/img/poster/..."} or 404.
pub async fn gameart_handler(
    State(st): State<Shared>,
    axum::extract::Query(q): axum::extract::Query<GameArtQuery>,
) -> Response {
    match gameart::find(&st.http, &st.game_art, q.name.trim()).await {
        Some(p) => Json(serde_json::json!({"poster": p})).into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}
