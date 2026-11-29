//! Saved preferences (~/.config/rust-hub/settings.json) and the values Settings cycles through.

use std::time::Duration;

use serde::{Deserialize, Serialize};

pub(super) const SAVER_MIN: [u64; 5] = [2, 5, 10, 15, 30];
pub(super) const DARK_MIN: [u64; 4] = [15, 30, 60, 0]; // 0 = never
pub(super) const SUB_LANGS: [&str; 3] = ["pob", "eng", "off"];
pub(super) const SUB_SIZES: [u64; 3] = [38, 46, 56];
/// (label, RESOLUTION, FPS, BITRATE) for hub-moonlight.
pub(super) const GAME_MODES: [(&str, &str, u32, u32); 4] = [
    ("1080p · 30 fps · 15 Mbit/s", "-1080", 30, 15000),
    ("1080p · 60 fps · 10 Mbit/s", "-1080", 60, 10000),
    ("720p · 60 fps · 10 Mbit/s", "-720", 60, 10000),
    // Weak Wi-Fi (2.4 GHz shared with the Bluetooth controller): fewest dropped frames.
    ("720p · 30 fps · 8 Mbit/s", "-720", 30, 8000),
];

pub(super) fn d_saver() -> u64 {
    5
}
pub(super) fn d_dark() -> u64 {
    30
}
pub(super) fn d_sub() -> String {
    "pob".into()
}
pub(super) fn d_size() -> u64 {
    46
}
pub(super) fn d_audio() -> String {
    "original".into()
}
pub(super) fn d_quality() -> u32 {
    1080
}
pub(super) fn d_true() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone)]
pub struct Prefs {
    #[serde(default = "d_saver")]
    pub saver_min: u64,
    /// 0 = never go fully black.
    #[serde(default = "d_dark")]
    pub dark_min: u64,
    /// "pob" / "eng" / "off"
    #[serde(default = "d_sub")]
    pub sub_lang: String,
    #[serde(default = "d_size")]
    pub sub_size: u64,
    /// "original" / "por"
    #[serde(default = "d_audio")]
    pub audio_lang: String,
    /// 1080 or 720
    #[serde(default = "d_quality")]
    pub max_quality: u32,
    #[serde(default = "d_true")]
    pub auto_next: bool,
    /// Index into GAME_MODES.
    #[serde(default)]
    pub game_mode: usize,
    /// Skin chosen in Settings (empty = ui.skin from hub.toml).
    #[serde(default)]
    pub skin: String,
    /// Text size: 0 normal, 1 large, 2 extra large (TEXT_SCALES).
    #[serde(default)]
    pub text_size: usize,
}

/// (name, factor) for Settings → Screen → Text size.
pub const TEXT_SCALES: [(&str, f32); 3] = [("Normal", 1.0), ("Large", 1.12), ("Extra large", 1.25)];

impl Prefs {
    pub fn text_scale(&self) -> f32 {
        TEXT_SCALES[self.text_size.min(TEXT_SCALES.len() - 1)].1
    }
}

impl Default for Prefs {
    fn default() -> Self {
        serde_json::from_str("{}").expect("defaults")
    }
}

pub(super) fn config_path(name: &str) -> std::path::PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    std::path::Path::new(&home)
        .join(".config/rust-hub")
        .join(name)
}

pub(super) fn prefs_path() -> std::path::PathBuf {
    config_path("settings.json")
}

impl Prefs {
    pub fn load() -> Self {
        std::fs::read(prefs_path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub(crate) fn save(&self) {
        let p = prefs_path();
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(b) = serde_json::to_vec_pretty(self) {
            let _ = std::fs::write(p, b);
        }
        // hub-moonlight reads its overrides from here.
        let (_, res, fps, bitrate) = GAME_MODES[self.game_mode.min(GAME_MODES.len() - 1)];
        let _ = std::fs::write(
            config_path("moonlight.env"),
            format!("RESOLUTION={res}\nFPS={fps}\nBITRATE={bitrate}\n"),
        );
    }

    pub fn saver_after(&self) -> Duration {
        Duration::from_secs(self.saver_min * 60)
    }

    /// `Duration::MAX` = never.
    pub fn dark_after(&self) -> Duration {
        if self.dark_min == 0 {
            Duration::MAX
        } else {
            Duration::from_secs(self.dark_min * 60)
        }
    }

    /// Player preferences, passed in /tmp/hub-play.json.
    pub fn player(&self) -> serde_json::Value {
        serde_json::json!({
            "sub_lang": self.sub_lang,
            "sub_size": self.sub_size,
            "audio_lang": self.audio_lang,
        })
    }
}
