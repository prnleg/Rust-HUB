//! hub-server settings: `/etc/rust-hub/hub.toml` (`[hub_server]`, `[engine]`, `[server]`), with
//! environment overrides for Docker: HUB_LISTEN / HUB_PORT, HUB_PUBLIC, HUB_ENGINE (HUB_STREMIO),
//! HUB_ADDONS, HUB_CACHE, HUB_KEY, HUB_PLUTO (on/off), HUB_TV_M3U (whitespace-separated URLs),
//! HUB_TV_YOUTUBE ("Name=@handle;Name=@handle"), HUB_ALLOW (IPs / CIDR ranges, space or comma separated).
//! Features switch off when their tool isn't installed.

use std::path::PathBuf;
use std::sync::OnceLock;

pub struct Settings {
    pub listen: String,
    /// How the player reaches this server (transcoder links).
    pub public_url: String,
    /// Torrent engine: "builtin" or a stremio-server URL.
    pub engine: String,
    pub addons: Vec<String>,
    pub cache_dir: PathBuf,
    /// Shared key (`x-hub-key`); None = open API (warned at start).
    pub key: Option<String>,
    /// ffmpeg present and allowed.
    pub transcode: bool,
    /// yt-dlp present and allowed.
    pub youtube: bool,
    /// Built-in engine caps in bytes/s (0 = none).
    #[cfg_attr(not(feature = "torrent"), allow(dead_code))]
    pub engine_down_bps: u32,
    #[cfg_attr(not(feature = "torrent"), allow(dead_code))]
    pub engine_up_bps: u32,
    /// Live TV sources.
    pub pluto: bool,
    pub tv_m3u: Vec<String>,
    /// (name, YouTube handle without "@") of live broadcasters.
    pub tv_youtube: Vec<(String, String)>,
    /// Clients allowed to connect (empty = any); loopback always.
    pub allow: Vec<crate::netguard::Range>,
}

fn env(k: &str) -> Option<String> {
    std::env::var(k).ok().filter(|v| !v.trim().is_empty())
}

fn has_tool(name: &str) -> bool {
    std::process::Command::new(name)
        .arg("-version")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok()
}

pub fn get() -> &'static Settings {
    static S: OnceLock<Settings> = OnceLock::new();
    S.get_or_init(|| {
        let c = hub_config::load();
        let listen = env("HUB_LISTEN")
            .or_else(|| env("HUB_PORT").map(|p| format!("0.0.0.0:{p}")))
            .unwrap_or(c.hub_server.listen.clone());
        let public_url = env("HUB_PUBLIC").unwrap_or_else(|| {
            if c.hub_server.public_url.is_empty() {
                c.server.url.clone()
            } else {
                c.hub_server.public_url.clone()
            }
        });
        let engine = env("HUB_ENGINE")
            .or_else(|| env("HUB_STREMIO"))
            .unwrap_or(c.engine.url.clone());
        let addons = env("HUB_ADDONS")
            // Whitespace-separated: add-on URLs can contain commas (Torrentio options).
            .map(|v| v.split_whitespace().map(str::to_string).collect())
            .unwrap_or(c.hub_server.addons.clone());
        let cache_dir = env("HUB_CACHE")
            .map(PathBuf::from)
            .unwrap_or(c.hub_server.cache_dir.clone());
        let key = env("HUB_KEY")
            .or_else(|| Some(c.server_key()))
            .filter(|k| k.len() >= 16);
        Settings {
            listen,
            public_url: public_url.trim_end_matches('/').to_string(),
            engine: engine.trim_end_matches('/').to_string(),
            addons,
            cache_dir,
            key,
            transcode: c.hub_server.transcode && has_tool("ffmpeg"),
            youtube: c.hub_server.youtube && has_tool("yt-dlp"),
            engine_down_bps: c.hub_server.engine_download_mbps.saturating_mul(125_000),
            engine_up_bps: c.hub_server.engine_upload_mbps.saturating_mul(125_000),
            pluto: env("HUB_PLUTO").map_or(c.hub_server.pluto_tv, |v| v != "off" && v != "0"),
            tv_m3u: env("HUB_TV_M3U")
                .map(|v| v.split_whitespace().map(str::to_string).collect())
                .unwrap_or(c.hub_server.tv_playlists.clone()),
            tv_youtube: env("HUB_TV_YOUTUBE")
                .map(|v| v.split(';').map(str::to_string).collect::<Vec<_>>())
                .unwrap_or(c.hub_server.tv_youtube.clone())
                .iter()
                .filter_map(|e| {
                    let (name, h) = e.split_once('=')?;
                    let h = h.trim().trim_start_matches('@');
                    (!name.trim().is_empty() && !h.is_empty())
                        .then(|| (name.trim().to_string(), h.to_string()))
                })
                .collect(),
            allow: env("HUB_ALLOW")
                .map(|v| {
                    v.split([' ', ',', '\n', '\t'])
                        .filter(|x| !x.is_empty())
                        .map(str::to_string)
                        .collect::<Vec<_>>()
                })
                .unwrap_or(c.hub_server.allow.clone())
                .iter()
                .filter_map(|r| {
                    let p = crate::netguard::Range::parse(r);
                    if p.is_none() {
                        eprintln!("HUB_ALLOW: ignoring '{r}' (not an IP or range)");
                    }
                    p
                })
                .collect(),
        }
    })
}

impl Settings {
    /// stremio-server's host:port (the one private address the transcoder may read); empty for
    /// the built-in engine.
    pub fn engine_hostport(&self) -> Vec<String> {
        // Built-in engine: the transcoder reads from this server itself.
        let base = if self.engine == "builtin" {
            &self.public_url
        } else {
            &self.engine
        };
        reqwest::Url::parse(base)
            .ok()
            .and_then(|u| Some(format!("{}:{}", u.host_str()?, u.port_or_known_default()?)))
            .into_iter()
            .collect()
    }

    /// Base URL the player streams torrents from.
    pub fn engine_url(&self) -> String {
        if self.engine == "builtin" {
            format!("{}/engine", self.public_url)
        } else {
            self.engine.clone()
        }
    }
}
