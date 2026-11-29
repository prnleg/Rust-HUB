//! JSON types between hub-server and the rust-hub shell.
//! Image fields are server-relative paths (e.g. `/img/poster/<key>`), already sized for the TV.

use serde::{Deserialize, Serialize};

/// Poster size on the Pi: card 128x192 logical px at 1.5x scale.
pub const POSTER_W: u32 = 192;
pub const POSTER_H: u32 = 288;
/// Hero backdrop: 1280x300 logical px at 1.5x scale, fades baked in.
pub const HERO_W: u32 = 1920;
pub const HERO_H: u32 = 450;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Home {
    pub tabs: Vec<Tab>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct YtPlay {
    /// Video (or combined) stream URL.
    pub url: String,
    /// Separate audio stream (mpv --audio-file), when the video has none.
    pub audio: Option<String>,
    pub title: String,
    /// `url` is a hub-server transcode path (60 fps video -> 1080p30); play like a transcoded movie.
    #[serde(default)]
    pub transcode: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Account {
    pub signed_in: bool,
    pub email: String,
    /// Number of add-ons in the account.
    pub addons: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Tab {
    /// "Home", "Movies", "Series"
    pub name: String,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Row {
    pub title: String,
    /// 16:9 cards (continue watching) instead of 2:3 posters.
    #[serde(default)]
    pub wide: bool,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Item {
    /// IMDb id (tt...) or add-on specific id.
    pub id: String,
    /// "movie" | "series"
    pub kind: String,
    pub name: String,
    /// "Movie · 2024 · 2 h 46 min · 8.5"
    pub meta: String,
    pub description: String,
    pub poster: Option<String>,
    pub hero: Option<String>,
    /// 0..1 watched, for continue watching.
    #[serde(default)]
    pub progress: f32,
}

/// Screensaver backdrop: 1280x720 (the Pi GPU scales it to 1080p), darkened, clock area faded.
pub const WALL_W: u32 = 1280;
pub const WALL_H: u32 = 720;

/// Current weather at the house (location found once from the public IP, or set by hand).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Weather {
    pub temp_c: f32,
    /// WMO weather code (0 clear, 1-3 clouds, 45/48 fog, 51-67 rain, 71-77 snow, 80-82 showers, 95-99 storm).
    pub code: u8,
    pub city: String,
}

impl Weather {
    pub fn label(&self) -> &'static str {
        match self.code {
            0 => "Clear",
            1 | 2 => "Partly cloudy",
            3 => "Cloudy",
            45 | 48 => "Fog",
            51..=57 => "Drizzle",
            61..=67 => "Rain",
            71..=77 => "Snow",
            80..=82 => "Showers",
            95..=99 => "Storm",
            _ => "",
        }
    }
}

/// Title page: details + (for series) seasons and episodes.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Meta {
    pub item: Item,
    pub genres: Vec<String>,
    pub seasons: Vec<Season>,
    /// Continue here (from the watch history), if started.
    #[serde(default)]
    pub resume: Option<Resume>,
    /// YouTube id of the first trailer (Cinemeta `trailerStreams` / `trailers`).
    #[serde(default)]
    pub trailer: Option<String>,
    /// In the Stremio account's library ("My list")? None when not signed in.
    #[serde(default)]
    pub in_library: Option<bool>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Season {
    pub number: u32,
    pub episodes: Vec<Episode>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Episode {
    /// Stream id, e.g. "tt11280740:1:3".
    pub id: String,
    pub season: u32,
    pub episode: u32,
    pub title: String,
    pub overview: String,
    /// "2022-02-18"
    pub released: String,
}

/// Playable options for a movie or episode, best first.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Streams {
    pub options: Vec<StreamOption>,
    /// Index into `options` of the recommended one (direct play, good seeders).
    pub best: Option<usize>,
    pub subtitles: Vec<Subtitle>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct StreamOption {
    /// Release name (first line of the add-on's title).
    pub title: String,
    /// "1080p", "720p", "2160p", "SD"
    pub quality: String,
    /// "H.264", "HEVC", "AV1", ...
    pub codec: String,
    /// The Pi decodes it directly (H.264 <= 1080p). Otherwise the server converts it.
    pub direct: bool,
    pub size: String,
    pub seeders: u32,
    /// "PT · EN", "Dual audio", ...
    pub languages: String,
    /// Where it came from ("Torrentio · 1337x").
    pub source: String,
    /// URL mpv on the Pi opens.
    pub url: String,
    /// `url` is hub-server's transcoder: seeking = reopen with `&t=<seconds>`.
    #[serde(default)]
    pub transcode: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Subtitle {
    /// ISO 639-2 as the add-on sends it ("pob" = Brazilian Portuguese, "por", "eng").
    pub lang: String,
    pub url: String,
}

/// Where to resume a title (part of `Meta` when there is history).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Resume {
    /// Movie id, or the episode id ("tt…:1:3").
    pub video_id: String,
    /// "S1 E3" (empty for movies)
    pub label: String,
    /// Episode title (empty for movies)
    pub episode_title: String,
    /// Seconds (0 = start of the next episode)
    pub position: f64,
    pub duration: f64,
}

/// Sent by the player while watching (POST /api/progress).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Progress {
    /// "movie" | "series"
    pub kind: String,
    /// Movie or series id (what the title page opens).
    pub id: String,
    /// Movie id or episode id.
    pub video_id: String,
    pub name: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub episode_title: String,
    #[serde(default)]
    pub poster: Option<String>,
    #[serde(default)]
    pub hero: Option<String>,
    pub position: f64,
    pub duration: f64,
}

/// Live TV tab: big groups (Open TV, News, Sports, Cooking, ...) with their lists inside.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TvGuide {
    /// Channels played lately (may be empty).
    pub recent: Row,
    /// Channels marked with Y (may be empty).
    #[serde(default)]
    pub favorites: Row,
    pub groups: Vec<TvGroup>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct TvGroup {
    /// "Open TV", "Sports", ...
    pub name: String,
    /// Tile picture: what's on one of its channels (hub-server image path).
    pub image: Option<String>,
    pub channels: usize,
    /// Lists inside the group (the source's categories), wide cards.
    pub rows: Vec<Row>,
}
