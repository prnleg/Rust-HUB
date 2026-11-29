//! Live TV: Pluto TV (free channels for this server's country) and M3U channel lists (e.g.
//! tvheadend with an antenna tuner). One "TV" tab: a row per category, wide cards showing what's
//! on now; channels also come up in Search.
//!
//!   GET /api/tv               -> Tab "TV"
//!   GET /api/tv/play/{id}     -> YtPlay {url, title} (a fresh stream link; plays like YouTube)
//!
//! Ids: `pluto-<channel id>` / `m3u-<n>` (index into the merged M3U channels) / `ytlive-<handle>`
//! (a broadcaster's first live on YouTube, from `tv_youtube`) / `ytlive-<handle>~<video id>`
//! (its other lives running at the same time).
//!
//! Row order: "Watched recently", "Open TV" (antenna channels, broadcasters' live streams,
//! Pluto's own national category), then Pluto's categories.

use std::sync::Arc;
use std::time::{Duration, Instant};

use hub_protocol::{Item, Row, YtPlay};
use serde_json::Value;
use tokio::sync::Mutex;

use crate::images;

const PLUTO_BOOT: &str = "https://boot.pluto.tv/v4/start";
const CHANNELS_TTL: Duration = Duration::from_secs(30 * 60);
const GUIDE_TTL: Duration = Duration::from_secs(5 * 60);
/// How often the broadcasters' live streams are checked (on the air? what's on?).
const LIVE_EVERY: Duration = Duration::from_secs(15 * 60);
const OPEN_TV: &str = "Open TV";
const RECENT: &str = "Watched recently";
/// Pluto categories that are the country's open TV (merged into "Open TV").
const PLUTO_OPEN: [&str; 2] = ["TV Brasileira", "Local News"];

#[derive(Clone, Debug, Default)]
pub struct Channel {
    pub id: String,
    pub name: String,
    pub group: String,
    /// Card picture (16:9) and logo.
    pub image: Option<String>,
    /// Stream URL (M3U only; Pluto links are made per play).
    pub url: String,
    pub now: String,
    /// Next programme: (start ISO UTC, title).
    pub next: Option<(String, String)>,
    pub now_image: Option<String>,
}

struct Session {
    token: String,
    params: String,
    stitcher: String,
    channels_api: String,
    until: Instant,
}

#[derive(Default)]
pub struct Tv {
    session: Mutex<Option<Session>>,
    channels: Mutex<Option<(Instant, Arc<Vec<Channel>>)>>,
    guide: Mutex<Option<Instant>>,
    /// Broadcasters on the air now: handle -> lives (video id, title).
    live: Mutex<std::collections::HashMap<String, Vec<(String, String)>>>,
    /// Recently played channel ids, newest first (also in `<cache>/tv-recent.json`).
    recent: Mutex<Vec<String>>,
    /// Favorite channel ids, in the order added (also in `<cache>/tv-favorites.json`).
    favorites: Mutex<Option<Vec<String>>>,
}

fn uuid() -> String {
    let mut b = [0u8; 16];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let _ = f.read_exact(&mut b);
    }
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h: String = b.iter().map(|x| format!("{x:02x}")).collect();
    format!(
        "{}-{}-{}-{}-{}",
        &h[0..8],
        &h[8..12],
        &h[12..16],
        &h[16..20],
        &h[20..32]
    )
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or("").to_string()
}

/// `{"path": url}` or a plain string.
fn path(v: Option<&Value>) -> Option<String> {
    let v = v?;
    v.get("path")
        .and_then(Value::as_str)
        .or_else(|| v.as_str())
        .filter(|p| p.starts_with("https://"))
        .map(str::to_string)
}

impl Tv {
    async fn pluto_session(
        &self,
        http: &reqwest::Client,
    ) -> Result<(String, String, String, String), String> {
        let mut g = self.session.lock().await;
        if let Some(s) = g.as_ref().filter(|s| s.until > Instant::now()) {
            return Ok((
                s.token.clone(),
                s.params.clone(),
                s.stitcher.clone(),
                s.channels_api.clone(),
            ));
        }
        let url = format!(
            "{PLUTO_BOOT}?appName=web&appVersion=9.0.0&deviceVersion=120.0.0&deviceModel=web\
             &deviceMake=chrome&deviceType=web&clientID={}&clientModelNumber=1.0&serverSideAds=false",
            uuid()
        );
        let v: Value = http
            .get(url)
            .send()
            .await
            .map_err(|e| format!("pluto boot: {e}"))?
            .json()
            .await
            .map_err(|e| format!("pluto boot: {e}"))?;
        let token = s(&v, "sessionToken");
        if token.is_empty() {
            return Err("pluto boot: no session".into());
        }
        let refresh = v["refreshInSec"]
            .as_u64()
            .unwrap_or(3600)
            .clamp(600, 8 * 3600);
        let new = Session {
            token,
            params: s(&v, "stitcherParams"),
            stitcher: v["servers"]["stitcher"]
                .as_str()
                .unwrap_or("https://cfd-v4-service-channel-stitcher-use1-1.prd.pluto.tv")
                .trim_end_matches('/')
                .to_string(),
            channels_api: v["servers"]["channels"]
                .as_str()
                .unwrap_or("https://service-channels.clusters.pluto.tv")
                .trim_end_matches('/')
                .to_string(),
            until: Instant::now() + Duration::from_secs(refresh / 2),
        };
        let out = (
            new.token.clone(),
            new.params.clone(),
            new.stitcher.clone(),
            new.channels_api.clone(),
        );
        *g = Some(new);
        Ok(out)
    }

    async fn pluto_channels(&self, http: &reqwest::Client) -> Result<Vec<Channel>, String> {
        let (token, _, _, api) = self.pluto_session(http).await?;
        let get = |url: String| {
            let token = token.clone();
            async move {
                http.get(url)
                    .bearer_auth(token)
                    .send()
                    .await
                    .map_err(|e| e.to_string())?
                    .json::<Value>()
                    .await
                    .map_err(|e| e.to_string())
            }
        };
        let (chs, cats) = tokio::join!(
            get(format!(
                "{api}/v2/guide/channels?channelIds=&offset=0&limit=1000&sort=number%3Aasc"
            )),
            get(format!("{api}/v2/guide/categories"))
        );
        let chs = chs.map_err(|e| format!("pluto channels: {e}"))?;
        // channel id -> category name (first category wins)
        let mut group: std::collections::HashMap<String, String> = Default::default();
        if let Ok(c) = cats {
            for cat in c["data"].as_array().into_iter().flatten() {
                let name = s(cat, "name");
                for id in cat["channelIDs"].as_array().into_iter().flatten() {
                    if let Some(id) = id.as_str() {
                        group.entry(id.to_string()).or_insert_with(|| name.clone());
                    }
                }
            }
        }
        Ok(chs["data"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|c| {
                let id = s(c, "id");
                if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
                    return None;
                }
                let img = |t: &str| {
                    c["images"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .find(|i| s(i, "type") == t)
                        .and_then(|i| path(i.get("url")))
                };
                let g = group.get(&id).cloned().unwrap_or_else(|| "Pluto TV".into());
                Some(Channel {
                    group: if PLUTO_OPEN.contains(&g.as_str()) {
                        OPEN_TV.into()
                    } else {
                        g
                    },
                    name: s(c, "name"),
                    image: img("featuredImage").or_else(|| img("colorLogoPNG")),
                    id: format!("pluto-{id}"),
                    ..Default::default()
                })
            })
            .collect())
    }

    /// Now / next for Pluto channels (in place).
    async fn pluto_guide(&self, http: &reqwest::Client, chans: &mut [Channel]) {
        let Ok((token, _, _, api)) = self.pluto_session(http).await else {
            return;
        };
        let now = chrono_now();
        let ids: Vec<String> = chans
            .iter()
            .filter_map(|c| c.id.strip_prefix("pluto-").map(str::to_string))
            .collect();
        for chunk in ids.chunks(100) {
            let url = format!(
                "{api}/v2/guide/timelines?start={now}&channelIds={}&duration=240",
                chunk.join(",")
            );
            let Ok(r) = http.get(url).bearer_auth(&token).send().await else {
                continue;
            };
            let Ok(v) = r.json::<Value>().await else {
                continue;
            };
            for t in v["data"].as_array().into_iter().flatten() {
                let id = format!("pluto-{}", s(t, "channelId"));
                let Some(c) = chans.iter_mut().find(|c| c.id == id) else {
                    continue;
                };
                let tl: Vec<&Value> = t["timelines"].as_array().into_iter().flatten().collect();
                // Timelines are sorted; the first one that hasn't ended is "now".
                let cur = tl.iter().position(|x| s(x, "stop") > now);
                if let Some(i) = cur {
                    c.now = s(tl[i], "title");
                    let e = &tl[i]["episode"];
                    c.now_image = path(e.get("poster16_9"))
                        .or_else(|| path(e.get("featuredImage")))
                        .or_else(|| path(e["series"].get("featuredImage")));
                    if let Some(n) = tl.get(i + 1) {
                        c.next = Some((s(n, "start"), s(n, "title")));
                    }
                }
            }
        }
    }

    async fn m3u_channels(&self, http: &reqwest::Client) -> Vec<Channel> {
        let mut out = Vec::new();
        for url in &crate::settings::get().tv_m3u {
            let Ok(r) = http.get(url).send().await else {
                eprintln!("tv: can't read {url}");
                continue;
            };
            let Ok(text) = r.text().await else { continue };
            out.extend(parse_m3u(&text));
        }
        for (i, c) in out.iter_mut().enumerate() {
            c.id = format!("m3u-{i}");
        }
        out
    }

    /// All channels with a fresh enough guide.
    pub async fn channels(&self, http: &reqwest::Client) -> Arc<Vec<Channel>> {
        let fresh = {
            let g = self.channels.lock().await;
            let guide_ok = self
                .guide
                .lock()
                .await
                .is_some_and(|t| t.elapsed() < GUIDE_TTL);
            g.as_ref()
                .filter(|(t, _)| t.elapsed() < CHANNELS_TTL && guide_ok)
                .map(|(_, c)| c.clone())
        };
        if let Some(c) = fresh {
            return c;
        }
        let mut all = Vec::new();
        if crate::settings::get().pluto {
            match self.pluto_channels(http).await {
                Ok(mut p) => {
                    self.pluto_guide(http, &mut p).await;
                    all.extend(p);
                }
                Err(e) => eprintln!("tv: {e}"),
            }
        }
        // Antenna / own lists first: they're the "real" TV channels.
        let mut m3u = self.m3u_channels(http).await;
        m3u.extend(all);
        let all = Arc::new(m3u);
        *self.channels.lock().await = Some((Instant::now(), all.clone()));
        *self.guide.lock().await = Some(Instant::now());
        all
    }

    /// `watched` = false for the menu's look-ahead (not added to "Watched recently").
    pub async fn play(
        &self,
        http: &reqwest::Client,
        id: &str,
        watched: bool,
    ) -> Result<YtPlay, String> {
        if watched {
            self.remember(id).await;
        }
        if let Some(rest) = id.strip_prefix("ytlive-") {
            let (handle, vid) = match rest.split_once('~') {
                Some((h, v)) => (h, Some(v.to_string())),
                None => (rest, None),
            };
            let vid = match vid {
                Some(v) => v,
                None => self
                    .live
                    .lock()
                    .await
                    .get(handle)
                    .and_then(|l| l.first().map(|(v, _)| v.clone()))
                    .ok_or("off the air")?,
            };
            let (_, _, mut p) = crate::youtube::live(&vid).await?;
            if let Some((name, _)) = crate::settings::get()
                .tv_youtube
                .iter()
                .find(|(_, h)| h == handle)
            {
                p.title = name.clone();
            }
            return Ok(p);
        }
        let chans = self.channels(http).await;
        let c = chans.iter().find(|c| c.id == id).ok_or("unknown channel")?;
        let url = if let Some(pid) = id.strip_prefix("pluto-") {
            let (token, params, stitcher, _) = self.pluto_session(http).await?;
            format!(
                "{stitcher}/v2/stitch/hls/channel/{pid}/master.m3u8?{params}&jwt={token}&masterJWTPassthrough=true"
            )
        } else {
            c.url.clone()
        };
        Ok(YtPlay {
            url,
            audio: None,
            title: c.name.clone(),
            transcode: false,
        })
    }
}

/// `tz` = the TV's offset from UTC in minutes (Brazil: -180).
impl Tv {
    /// Check every broadcaster's live stream (background task, every 15 min).
    pub fn spawn_live_checks(self: &Arc<Self>) {
        let list = crate::settings::get().tv_youtube.clone();
        if list.is_empty() || !crate::settings::get().youtube {
            return;
        }
        let tv = self.clone();
        tokio::spawn(async move {
            loop {
                for (name, handle) in &list {
                    match crate::youtube::lives_now(handle).await {
                        Ok(lives) if !lives.is_empty() => {
                            tv.live.lock().await.insert(handle.clone(), lives);
                        }
                        Ok(_) | Err(_) => {
                            if tv.live.lock().await.remove(handle).is_some() {
                                eprintln!("tv: {name} went off the air");
                            }
                        }
                    }
                }
                tokio::time::sleep(LIVE_EVERY).await;
            }
        });
    }

    /// Broadcasters on the air, as channels of the "Open TV" row (one card per live).
    async fn live_channels(&self) -> Vec<Channel> {
        let live = self.live.lock().await;
        let mut out = Vec::new();
        for (name, handle) in &crate::settings::get().tv_youtube {
            let Some(lives) = live.get(handle) else {
                continue;
            };
            for (i, (vid, title)) in lives.iter().enumerate() {
                out.push(Channel {
                    id: if i == 0 {
                        format!("ytlive-{handle}")
                    } else {
                        format!("ytlive-{handle}~{vid}")
                    },
                    name: if i == 0 {
                        name.clone()
                    } else {
                        format!("{name} ({})", i + 1)
                    },
                    group: OPEN_TV.into(),
                    now: title.clone(),
                    now_image: crate::youtube::valid_id(vid)
                        .then(|| format!("https://i.ytimg.com/vi/{vid}/mqdefault_live.jpg")),
                    ..Default::default()
                });
            }
        }
        out
    }

    /// Everything for the tab / search: live broadcasters + antenna / M3U + Pluto.
    pub async fn all(&self, http: &reqwest::Client) -> Vec<Channel> {
        let base = self.channels(http).await;
        // Antenna first, then broadcasters live on YouTube, then Pluto.
        let (antenna, rest): (Vec<Channel>, Vec<Channel>) =
            base.iter().cloned().partition(|c| c.id.starts_with("m3u-"));
        let mut v = antenna;
        v.extend(self.live_channels().await);
        v.extend(rest);
        v
    }

    fn recent_file() -> std::path::PathBuf {
        crate::settings::get().cache_dir.join("tv-recent.json")
    }

    pub async fn recent(&self) -> Vec<String> {
        let mut r = self.recent.lock().await;
        if r.is_empty()
            && let Ok(t) = std::fs::read_to_string(Self::recent_file())
        {
            *r = serde_json::from_str(&t).unwrap_or_default();
        }
        r.clone()
    }

    pub async fn favorites(&self) -> Vec<String> {
        let mut f = self.favorites.lock().await;
        if f.is_none() {
            let path = crate::settings::get().cache_dir.join("tv-favorites.json");
            *f = Some(
                std::fs::read_to_string(path)
                    .ok()
                    .and_then(|t| serde_json::from_str(&t).ok())
                    .unwrap_or_default(),
            );
        }
        f.clone().unwrap_or_default()
    }

    /// Add / remove a favorite; true = it is a favorite now.
    pub async fn toggle_favorite(&self, id: &str) -> bool {
        let _ = self.favorites().await;
        let mut g = self.favorites.lock().await;
        let f = g.get_or_insert_with(Vec::new);
        let now = if let Some(i) = f.iter().position(|x| x == id) {
            f.remove(i);
            false
        } else {
            f.push(id.to_string());
            f.truncate(50);
            true
        };
        let path = crate::settings::get().cache_dir.join("tv-favorites.json");
        let _ = std::fs::write(path, serde_json::to_string(&*f).unwrap_or_default());
        now
    }

    async fn remember(&self, id: &str) {
        let _ = self.recent().await;
        let mut r = self.recent.lock().await;
        r.retain(|x| x != id);
        r.insert(0, id.to_string());
        r.truncate(12);
        let _ = std::fs::write(
            Self::recent_file(),
            serde_json::to_string(&*r).unwrap_or_default(),
        );
    }
}

fn card(c: &Channel, tz: i32) -> Item {
    let mut meta = Vec::new();
    if !c.now.is_empty() {
        meta.push(format!("Now: {}", c.now));
    }
    if let Some((start, title)) = &c.next {
        meta.push(format!("{} {title}", local_hhmm(start, tz)));
    }
    let pic = c.now_image.as_ref().or(c.image.as_ref());
    Item {
        id: c.id.clone(),
        kind: "tv".into(),
        name: c.name.clone(),
        meta: meta.join(" · "),
        description: String::new(),
        poster: pic.map(|u| images::path(images::Kind::Thumb, u)),
        hero: None,
        progress: 0.0,
    }
}

/// Big groups, in tab order. A channel lands in one by keywords in its name (cooking, building,
/// sports, kids, news, music: they hide inside broad categories like "Lifestyle"), else by its
/// category. Words in Portuguese and English (Pluto's names for Brazil and the US / Europe).
const GROUPS: [&str; 15] = [
    OPEN_TV,
    "News",
    "Sports",
    "Movies",
    "Series",
    "Novelas & Reality",
    "Kids & Anime",
    "Cooking",
    "Home & Building",
    "Music",
    "Nature & Science",
    "Crime & Mystery",
    "Comedy",
    "Lifestyle",
    "More",
];

const NAME_WORDS: [(&str, &[&str]); 6] = [
    (
        "Cooking",
        &[
            "cozinha", "chef", "receita", "gourmet", "culinar", "comida", "food", "kitchen",
            "cook", "bake", "confeit",
        ],
    ),
    (
        "Home & Building",
        &[
            "casa", "reforma", "constru", "obra", "decora", "jardim", "home", "house", "diy",
            "garden", "fixer", "renova",
        ],
    ),
    (
        "Sports",
        &[
            "esporte", "sport", "futebol", "football", "soccer", "nfl", "nba", "ufc", "racing",
            "motor", "surf", "skate", "golf", "tenis", "tennis", "poker", "billiard", "sinuca",
        ],
    ),
    (
        "Kids & Anime",
        &[
            "kids",
            "infantil",
            "crianca",
            "anime",
            "cartoon",
            "desenho",
            "nick",
            "turma",
            "pokemon",
            "naruto",
            "dragon ball",
        ],
    ),
    (
        "News",
        &["news", "noticia", "jornal", "cnn", "senado", "camara"],
    ),
    (
        "Music",
        &["mtv", "music", "musica", "hits", "karaoke", "clipe"],
    ),
];

const CATEGORY_WORDS: [(&str, &[&str]); 12] = [
    (
        "Movies",
        &[
            "filme",
            "cine",
            "movie",
            "film",
            "boas festas",
            "natal",
            "christmas",
        ],
    ),
    (
        "Series",
        &[
            "serie",
            "jornada nas estrelas",
            "star trek",
            "retro",
            "classic",
            "drama",
        ],
    ),
    ("Novelas & Reality", &["novela", "reality", "realit"]),
    ("News", &["noticia", "news"]),
    ("Sports", &["esporte", "sport"]),
    (
        "Kids & Anime",
        &[
            "anime", "kids", "infantil", "familia", "family", "nick", "cartoon",
        ],
    ),
    ("Music", &["mtv", "musica", "music"]),
    (
        "Nature & Science",
        &[
            "natureza",
            "nature",
            "curiosidade",
            "ciencia",
            "science",
            "history",
            "historia",
            "viagem",
            "travel",
            "animal",
        ],
    ),
    (
        "Crime & Mystery",
        &[
            "misterio",
            "sobrenatural",
            "investiga",
            "crime",
            "true crime",
            "mystery",
        ],
    ),
    ("Comedy", &["comedia", "comedy", "south park", "humor"]),
    ("Lifestyle", &["estilo de vida", "lifestyle"]),
    ("Movies", &["acao", "action", "terror", "horror"]),
];

fn big_group(c: &Channel) -> &'static str {
    if c.group == OPEN_TV {
        return OPEN_TV;
    }
    let (name, cat) = (fold(&c.name), fold(&c.group));
    let by_cat = CATEGORY_WORDS
        .iter()
        .find(|(_, w)| w.iter().any(|w| cat.contains(w)))
        .map(|(g, _)| *g);
    // Movie / series channels stay there ("Filmes de Luta" is films, not sports).
    if matches!(by_cat, Some("Movies" | "Series")) {
        return by_cat.unwrap_or("More");
    }
    NAME_WORDS
        .iter()
        .find(|(_, w)| w.iter().any(|w| name.contains(w)))
        .map(|(g, _)| *g)
        .or(by_cat)
        .unwrap_or("More")
}

/// The TV tab: recent channels + big groups, each with the source's categories as lists.
pub fn guide(
    chans: &[Channel],
    recent: &[String],
    favorites: &[String],
    tz: i32,
) -> hub_protocol::TvGuide {
    let favs: Vec<Item> = favorites
        .iter()
        .filter_map(|id| chans.iter().find(|c| c.id == *id))
        .map(|c| card(c, tz))
        .collect();
    let watched: Vec<Item> = recent
        .iter()
        .filter_map(|id| chans.iter().find(|c| c.id == *id))
        .map(|c| card(c, tz))
        .collect();
    let mut groups: Vec<hub_protocol::TvGroup> = Vec::new();
    for g in GROUPS {
        let members: Vec<&Channel> = chans.iter().filter(|c| big_group(c) == g).collect();
        if members.is_empty() {
            continue;
        }
        let mut rows: Vec<Row> = Vec::new();
        for c in &members {
            // One list per original category; a group made of one category is one list.
            // Groups picked by channel name (cooking, building) are one list of their own.
            // Open TV: one list per source (antenna first, then YouTube lives, then Pluto).
            let title = if g == OPEN_TV {
                match c.id.split('-').next() {
                    Some("m3u") => "Antenna".to_string(),
                    Some("ytlive") => "Live on YouTube".to_string(),
                    _ => "Pluto TV".to_string(),
                }
            } else if c.group == g || matches!(g, "Cooking" | "Home & Building") {
                g.to_string()
            } else {
                c.group.clone()
            };
            match rows.iter_mut().find(|r| r.title == title) {
                Some(r) => r.items.push(card(c, tz)),
                None => rows.push(Row {
                    title,
                    wide: true,
                    items: vec![card(c, tz)],
                }),
            }
        }
        let image = members
            .iter()
            .find_map(|c| c.now_image.as_ref().or(c.image.as_ref()))
            .map(|u| images::path(images::Kind::Thumb, u));
        groups.push(hub_protocol::TvGroup {
            name: g.to_string(),
            image,
            channels: members.len(),
            rows,
        });
    }
    hub_protocol::TvGuide {
        recent: Row {
            title: RECENT.into(),
            wide: true,
            items: watched,
        },
        groups,
        favorites: Row {
            title: "Favorites".into(),
            wide: true,
            items: favs,
        },
    }
}

/// Home's "Live TV" row: favorites first, then Open TV channels on the air (max 20).
pub fn home_row(chans: &[Channel], favorites: &[String], tz: i32) -> Option<Row> {
    let mut items: Vec<Item> = favorites
        .iter()
        .filter_map(|id| chans.iter().find(|c| c.id == *id))
        .map(|c| card(c, tz))
        .collect();
    for c in chans.iter().filter(|c| big_group(c) == OPEN_TV) {
        if items.len() >= 20 {
            break;
        }
        if !items.iter().any(|i| i.id == c.id) {
            items.push(card(c, tz));
        }
    }
    (!items.is_empty()).then(|| Row {
        title: "Live TV".into(),
        wide: true,
        items,
    })
}

/// Channels whose name or current programme matches (Search).
pub fn search(chans: &[Channel], q: &str, tz: i32) -> Option<Row> {
    let q = fold(q);
    let items: Vec<Item> = chans
        .iter()
        .filter(|c| fold(&c.name).contains(&q) || fold(&c.now).contains(&q))
        .take(20)
        .map(|c| card(c, tz))
        .collect();
    (!items.is_empty()).then(|| Row {
        title: "TV channels".into(),
        wide: true,
        items,
    })
}

/// Lowercase without accents ("Ação" ~ "acao").
fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

/// `#EXTINF:-1 tvg-logo="…" group-title="…",Name` + URL lines.
pub fn parse_m3u(text: &str) -> Vec<Channel> {
    let attr = |line: &str, k: &str| {
        let key = format!("{k}=\"");
        line.find(&key).and_then(|i| {
            let rest = &line[i + key.len()..];
            rest.find('"').map(|j| rest[..j].to_string())
        })
    };
    let mut out = Vec::new();
    let mut pending: Option<Channel> = None;
    for line in text.lines().map(str::trim) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            let name = info
                .rsplit_once(',')
                .map_or("", |(_, n)| n)
                .trim()
                .to_string();
            pending = Some(Channel {
                name,
                group: attr(info, "group-title").unwrap_or_else(|| OPEN_TV.into()),
                image: attr(info, "tvg-logo").filter(|u| u.starts_with("https://")),
                ..Default::default()
            });
        } else if !line.is_empty()
            && !line.starts_with('#')
            && let Some(mut c) = pending.take()
            && (line.starts_with("http://") || line.starts_with("https://"))
        {
            c.url = line.to_string();
            out.push(c);
        }
    }
    out
}

/// Now as Pluto wants it: "2026-11-28T12:00:00.000Z" (full hour, UTC).
fn chrono_now() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (y, mo, d, h) = civil(secs);
    format!("{y:04}-{mo:02}-{d:02}T{h:02}:00:00.000Z")
}

/// UTC seconds -> (year, month, day, hour). Howard Hinnant's days-from-civil, inverted.
fn civil(secs: u64) -> (i64, u32, u32, u32) {
    let days = (secs / 86400) as i64;
    let h = ((secs % 86400) / 3600) as u32;
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d, h)
}

/// "2026-11-28T14:10:30.000Z" + offset -180 -> "11:10".
fn local_hhmm(iso: &str, tz: i32) -> String {
    let (Some(h), Some(m)) = (
        iso.get(11..13).and_then(|x| x.parse::<i32>().ok()),
        iso.get(14..16).and_then(|x| x.parse::<i32>().ok()),
    ) else {
        return String::new();
    };
    let t = (h * 60 + m + tz).rem_euclid(24 * 60);
    format!("{:02}:{:02}", t / 60, t % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn m3u() {
        let t = "#EXTM3U\n#EXTINF:-1 tvg-logo=\"https://x/l.png\" group-title=\"Abertos\",Globo HD\nhttp://tvh:9981/stream/channel/abc\n#EXTINF:-1,No group\nfile:///etc/passwd\n";
        let c = parse_m3u(t);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].name, "Globo HD");
        assert_eq!(c[0].group, "Abertos");
        assert_eq!(c[0].image.as_deref(), Some("https://x/l.png"));
    }

    #[test]
    fn dates() {
        assert_eq!(civil(0), (1970, 1, 1, 0));
        assert_eq!(civil(1_795_871_890), (2026, 11, 28, 13)); // 13:58 UTC
    }

    #[test]
    fn local_time() {
        assert_eq!(local_hhmm("2026-11-28T14:10:30.000Z", -180), "11:10");
        assert_eq!(local_hhmm("2026-11-28T01:00:00.000Z", -180), "22:00");
    }

    #[test]
    fn groups() {
        let ch = |name: &str, group: &str| Channel {
            name: name.into(),
            group: group.into(),
            ..Default::default()
        };
        assert_eq!(
            big_group(&ch("Pluto TV Cozinha", "Estilo de Vida")),
            "Cooking"
        );
        assert_eq!(
            big_group(&ch("Reforma Total", "Estilo de Vida")),
            "Home & Building"
        );
        assert_eq!(
            big_group(&ch("Pluto TV Filmes de Luta", "Filmes")),
            "Movies"
        );
        assert_eq!(big_group(&ch("Pluto TV Esportes", "Esportes")), "Sports");
        assert_eq!(big_group(&ch("CNN Brasil", OPEN_TV)), OPEN_TV);
        assert_eq!(big_group(&ch("Something", "Weird")), "More");
    }

    #[test]
    fn folding() {
        assert!(fold("Pluto TV Filmes Ação").contains(&fold("acao")));
    }
}
