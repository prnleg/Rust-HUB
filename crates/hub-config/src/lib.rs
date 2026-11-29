//! Rust-HUB configuration: one TOML file shared by every part.
//!
//! Search order: `$RUST_HUB_CONFIG`, `/etc/rust-hub/hub.toml`, `~/.config/rust-hub/hub.toml`.
//! Every key is optional; the defaults describe a **standalone** device (everything on this box,
//! hub-server on localhost). A "split" setup (Pi + a home server) only sets `server.url` and
//! `engine.url`. See `config/hub.example.toml`.

use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[derive(Default)]
pub struct Config {
    pub server: Server,
    pub engine: Engine,
    pub games: Games,
    pub ui: Ui,
    pub remote: Remote,
    pub airplay: Airplay,
    pub hub_server: HubServer,
}

/// AirPlay receiver (UxPlay).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[derive(Default)]
pub struct Airplay {
    /// GStreamer audio sink, e.g. "alsasink device=plughw:CARD=b1,DEV=0"; "" = automatic.
    pub audio_sink: String,
    /// Extra UxPlay options for this hardware, e.g. "-rpifb -bt709" on a Raspberry Pi 3.
    pub extra_args: String,
}

/// Where the shell / player / remote find hub-server.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Server {
    /// hub-server base URL, as this device reaches it.
    pub url: String,
    /// File holding the shared key (`x-hub-key`); empty file / missing = no key sent.
    pub key_file: PathBuf,
}

/// The torrent streaming engine hub-server hands to the player.
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Engine {
    /// "builtin" = hub-server's own torrent engine (`/engine/...`), or the URL of a
    /// stremio-server (e.g. "http://192.168.1.10:11470").
    pub url: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Games {
    /// Gaming PC running Sunshine (IP or name). Empty = no Games tab.
    pub pc_host: String,
    /// Wake-on-LAN MAC; empty = learned automatically while the PC is on.
    pub pc_mac: String,
    /// Retro games (emulators): one folder per system inside (snes, nes, gba, psx, ...).
    pub roms_dir: PathBuf,
}

impl Default for Games {
    fn default() -> Self {
        Self {
            pc_host: String::new(),
            pc_mac: String::new(),
            roms_dir: "/var/lib/rust-hub/roms".into(),
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ui {
    /// Skin id (folder name under a skins directory); "default" is built in.
    pub skin: String,
    /// Extra folders searched for skins (after ~/.config/rust-hub/skins and the system folder).
    pub skin_dirs: Vec<PathBuf>,
    /// AirPlay / Bluetooth speaker name.
    pub device_name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Remote {
    /// Phone remote port (hub-remote).
    pub port: u16,
}

/// hub-server's own settings (when it runs from this file instead of Docker env vars).
#[derive(Debug, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HubServer {
    /// Listen address. Standalone: localhost only.
    pub listen: String,
    /// How the player reaches hub-server (transcoder links). Empty = `server.url`.
    pub public_url: String,
    /// Add-on manifest URLs (used when no Stremio account is signed in).
    pub addons: Vec<String>,
    /// Data folder (images, history, account key).
    pub cache_dir: PathBuf,
    /// Turn features off on small devices even if their tools are installed.
    pub transcode: bool,
    pub youtube: bool,
    /// Built-in torrent engine speed caps in Mbit/s (0 = no cap). On small boards a download cap
    /// keeps the Wi-Fi / SD card free for the stream itself (Pi 3: ~20).
    pub engine_download_mbps: u32,
    pub engine_upload_mbps: u32,
    /// Live TV: Pluto TV's free channels for this server's country (TV tab, Search).
    pub pluto_tv: bool,
    /// Live TV: M3U channel lists, e.g. tvheadend with an antenna tuner
    /// ("http://<server>:9981/playlist/channels.m3u"). Trusted like add-ons: set by the owner.
    pub tv_playlists: Vec<String>,
    /// Live TV: broadcasters' official 24/7 YouTube live streams, "Name=@handle"
    /// (e.g. "CNN Brasil=@CNNbrasil"); shown on the "Open TV" row while they're on the air.
    pub tv_youtube: Vec<String>,
    /// Who may connect: IPs or CIDR ranges (e.g. "192.168.1.0/24", "192.168.1.20"). Empty = anyone
    /// who has the key. This machine (loopback) is always allowed.
    pub allow: Vec<String>,
}

impl Default for Server {
    fn default() -> Self {
        Self {
            url: "http://127.0.0.1:7070".into(),
            key_file: "/etc/rust-hub/server-key".into(),
        }
    }
}

impl Default for Engine {
    fn default() -> Self {
        Self {
            url: "builtin".into(),
        }
    }
}

impl Default for Ui {
    fn default() -> Self {
        Self {
            skin: "default".into(),
            skin_dirs: Vec::new(),
            device_name: "Rust-HUB".into(),
        }
    }
}

impl Default for Remote {
    fn default() -> Self {
        Self { port: 8080 }
    }
}

impl Default for HubServer {
    fn default() -> Self {
        Self {
            listen: "127.0.0.1:7070".into(),
            public_url: String::new(),
            addons: vec!["https://v3-cinemeta.strem.io/manifest.json".into()],
            cache_dir: "/var/lib/rust-hub/server".into(),
            transcode: true,
            youtube: true,
            engine_download_mbps: 0,
            engine_upload_mbps: 4,
            pluto_tv: true,
            tv_playlists: Vec::new(),
            tv_youtube: Vec::new(),
            allow: Vec::new(),
        }
    }
}

/// Files tried in order.
pub fn candidates() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(p) = std::env::var("RUST_HUB_CONFIG") {
        v.push(PathBuf::from(p));
    }
    v.push("/etc/rust-hub/hub.toml".into());
    if let Ok(home) = std::env::var("HOME") {
        v.push(Path::new(&home).join(".config/rust-hub/hub.toml"));
    }
    v
}

/// Parse one file.
pub fn from_file(path: &Path) -> Result<Config, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// The first config file found (an unreadable / invalid file is reported and skipped);
/// defaults when there is none.
pub fn load() -> Config {
    for p in candidates() {
        if !p.exists() {
            continue;
        }
        match from_file(&p) {
            Ok(c) => return c,
            Err(e) => eprintln!("config: {e} (ignored)"),
        }
    }
    Config::default()
}

impl Config {
    /// The shared key, trimmed ("" when there is none).
    pub fn server_key(&self) -> String {
        std::fs::read_to_string(&self.server.key_file)
            .map(|k| k.trim().to_string())
            .unwrap_or_default()
    }

    /// One value by dotted name, as text (for shell scripts: `rust-hub --config games.pc_host`).
    pub fn get(&self, key: &str) -> Option<String> {
        Some(match key {
            "server.url" => self.server.url.clone(),
            "server.key_file" => self.server.key_file.display().to_string(),
            "engine.url" => self.engine.url.clone(),
            "games.pc_host" => self.games.pc_host.clone(),
            "games.pc_mac" => self.games.pc_mac.clone(),
            "games.roms_dir" => self.games.roms_dir.display().to_string(),
            "ui.skin" => self.ui.skin.clone(),
            "ui.device_name" => self.ui.device_name.clone(),
            "remote.port" => self.remote.port.to_string(),
            "airplay.audio_sink" => self.airplay.audio_sink.clone(),
            "airplay.extra_args" => self.airplay.extra_args.clone(),
            "hub_server.listen" => self.hub_server.listen.clone(),
            _ => return None,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_standalone() {
        let c = Config::default();
        assert_eq!(c.server.url, "http://127.0.0.1:7070");
        assert_eq!(c.engine.url, "builtin");
        assert!(c.games.pc_host.is_empty());
    }

    #[test]
    fn partial_file() {
        let c: Config = toml::from_str(
            "[server]\nurl = \"http://10.0.0.2:7070\"\n[games]\npc_host = \"10.0.0.5\"\n",
        )
        .unwrap();
        assert_eq!(c.server.url, "http://10.0.0.2:7070");
        assert_eq!(c.server.key_file, PathBuf::from("/etc/rust-hub/server-key"));
        assert_eq!(c.get("games.pc_host").as_deref(), Some("10.0.0.5"));
        assert_eq!(c.remote.port, 8080);
    }

    #[test]
    fn typos_are_errors() {
        assert!(toml::from_str::<Config>("[server]\nurll = \"x\"\n").is_err());
    }
}
