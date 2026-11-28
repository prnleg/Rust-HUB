//! Now Playing for the Bluetooth speaker: what the phone plays (AVRCP via BlueZ `MediaPlayer1`),
//! with album art looked up by hub-server (`/api/cover`), and A / ← / → controlling the phone.
//!
//! Read with `busctl` (BlueZ's D-Bus allows everyone to read): no D-Bus library in the shell.
//! Every 3 s while nothing plays, every 1 s while a phone is connected.

use std::time::{Duration, Instant};

use serde_json::Value;
use slint::{ComponentHandle, SharedString};

use crate::nav::Action;
use crate::{App, AppWindow, Msg, content};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Track {
    /// D-Bus path of the phone's player (for Play/Pause/Next/Previous).
    pub player: String,
    /// Phone name ("iPhone de ...").
    pub device: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
}

fn var<'a>(v: &'a Value, k: &str) -> Option<&'a Value> {
    v.get(k).and_then(|x| x.get("data"))
}

fn text(v: &Value, k: &str) -> String {
    var(v, k)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn num(v: &Value, k: &str) -> u64 {
    var(v, k).and_then(Value::as_u64).unwrap_or(0)
}

/// Name of a connected Bluetooth device that is not a game controller (a phone, ...).
fn audio_device(objects: &serde_json::Map<String, Value>) -> Option<String> {
    objects.values().find_map(|i| {
        let d = i.get("org.bluez.Device1")?;
        let connected = var(d, "Connected").and_then(Value::as_bool) == Some(true);
        (connected && text(d, "Icon") != "input-gaming").then(|| text(d, "Alias"))
    })
}

/// (the first phone player BlueZ knows, connected non-controller device).
fn read() -> (Option<Track>, Option<String>) {
    let Some(objects) = objects() else {
        return (None, None);
    };
    (track(&objects), audio_device(&objects))
}

fn objects() -> Option<serde_json::Map<String, Value>> {
    let out = std::process::Command::new("busctl")
        .args([
            "--system",
            "--json=short",
            "call",
            "org.bluez",
            "/",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
        ])
        .output()
        .ok()?;
    let v: Value = serde_json::from_slice(&out.stdout).ok()?;
    v.pointer("/data/0")?.as_object().cloned()
}

fn track(objects: &serde_json::Map<String, Value>) -> Option<Track> {
    let (path, ifaces) = objects
        .iter()
        .find(|(_, i)| i.get("org.bluez.MediaPlayer1").is_some())?;
    let p = ifaces.get("org.bluez.MediaPlayer1")?;
    let track = var(p, "Track").cloned().unwrap_or(Value::Null);
    let device_path = var(p, "Device").and_then(Value::as_str).unwrap_or("");
    let device = objects
        .get(device_path)
        .and_then(|d| d.get("org.bluez.Device1"))
        .map(|d| text(d, "Alias"))
        .unwrap_or_default();
    Some(Track {
        player: path.clone(),
        device,
        title: text(&track, "Title"),
        artist: text(&track, "Artist"),
        album: text(&track, "Album"),
        playing: text(p, "Status") == "playing",
        position_ms: num(p, "Position"),
        duration_ms: num(&track, "Duration"),
    })
}

/// Poll on a worker thread; `send` gets every change (None = no phone player), `device` every
/// change of the connected Bluetooth device (status bar).
pub fn spawn(
    send: impl Fn(Option<Track>) + Send + 'static,
    device: impl Fn(Option<String>) + Send + 'static,
) {
    std::thread::Builder::new()
        .name("nowplaying".into())
        .spawn(move || {
            let mut last: Option<Track> = None;
            let mut last_dev: Option<Option<String>> = None;
            loop {
                let (t, dev) = read();
                if t != last {
                    send(t.clone());
                }
                if last_dev.as_ref() != Some(&dev) {
                    device(dev.clone());
                    last_dev = Some(dev);
                }
                let wait = if t.is_some() { 1 } else { 3 };
                last = t;
                std::thread::sleep(Duration::from_secs(wait));
            }
        })
        .expect("spawn nowplaying thread");
}

/// Ask the phone to Play / Pause / Next / Previous (fire and forget).
fn command(player: &str, method: &'static str) {
    let player = player.to_string();
    std::thread::spawn(move || {
        let _ = std::process::Command::new("busctl")
            .args([
                "--system",
                "call",
                "org.bluez",
                &player,
                "org.bluez.MediaPlayer1",
                method,
            ])
            .output();
    });
}

fn mmss(ms: u64) -> String {
    let s = ms / 1000;
    format!("{}:{:02}", s / 60, s % 60)
}

#[derive(Default)]
pub struct NowPlaying {
    pub track: Option<Track>,
    /// When `track.position_ms` was read (the phone only reports it on changes).
    at: Option<Instant>,
    pub open: bool,
    /// "artist|album" of the cover being shown / asked for.
    cover_key: String,
    pub cover_path: Option<String>,
    pub backdrop_path: Option<String>,
}

impl App {
    /// Position now: last report + time since, while playing.
    fn np_position(&self) -> u64 {
        let Some(t) = &self.np.track else { return 0 };
        let extra = match (t.playing, self.np.at) {
            (true, Some(at)) => at.elapsed().as_millis() as u64,
            _ => 0,
        };
        let p = t.position_ms + extra;
        if t.duration_ms > 0 {
            p.min(t.duration_ms)
        } else {
            p
        }
    }

    /// Progress line (called every second while the page is open).
    pub fn np_tick(&self, ui: &AppWindow) {
        let Some(t) = &self.np.track else { return };
        let pos = self.np_position();
        ui.set_np_pos(mmss(pos).into());
        ui.set_np_dur(
            if t.duration_ms > 0 {
                mmss(t.duration_ms)
            } else {
                String::new()
            }
            .into(),
        );
        ui.set_np_progress(if t.duration_ms > 0 {
            pos as f32 / t.duration_ms as f32
        } else {
            0.0
        });
    }

    pub fn on_nowplaying(&mut self, ui: &AppWindow, t: Option<Track>) {
        let Some(t) = t else {
            // Phone gone.
            if self.np.open {
                self.np_close(ui);
            }
            self.np = Default::default();
            return;
        };
        let old = self.np.track.clone();
        let new_song = old
            .as_ref()
            .is_none_or(|o| o.title != t.title || o.artist != t.artist);
        let started = t.playing && !old.as_ref().is_some_and(|o| o.playing);
        self.np.at = Some(Instant::now());
        ui.set_np_title(if t.title.is_empty() {
            "Bluetooth audio".into()
        } else {
            t.title.as_str().into()
        });
        ui.set_np_artist(t.artist.as_str().into());
        ui.set_np_album(t.album.as_str().into());
        ui.set_np_device(if t.device.is_empty() {
            SharedString::from("Playing via Bluetooth")
        } else {
            format!("Playing from {}", t.device).into()
        });
        ui.set_np_playing(t.playing);
        let key = format!(
            "{}|{}|{}",
            t.artist,
            t.album,
            if t.album.is_empty() { &t.title } else { "" }
        );
        self.np.track = Some(t.clone());
        self.np_tick(ui);
        if key != self.np.cover_key {
            self.np.cover_key = key;
            self.np.cover_path = None;
            self.np.backdrop_path = None;
            ui.set_np_has_cover(false);
            ui.set_np_has_bg(false);
            self.np_fetch_cover(ui, &t);
        }
        if (new_song || started) && t.playing && !self.np.open {
            let idle = self.saver.last_input.elapsed() >= Duration::from_secs(10);
            if (idle || self.saver.active) && self.details.is_none() && self.login.is_none() {
                self.np_open(ui);
            } else if new_song && !t.title.is_empty() {
                self.show_toast(ui, format!("♪ {} — {}", t.title, t.artist));
            }
        }
    }

    fn np_fetch_cover(&self, ui: &AppWindow, t: &Track) {
        let Some(base) = self.base.clone() else {
            return;
        };
        if t.artist.is_empty() {
            return;
        }
        let (artist, album, title, key) = (
            t.artist.clone(),
            t.album.clone(),
            t.title.clone(),
            self.np.cover_key.clone(),
        );
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let r = content::fetch_cover(&base, &artist, &album, &title);
            if let Ok(mut q) = crate::INBOX.lock() {
                q.push(Msg::NpCover(key, r));
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
        });
    }

    pub fn on_np_cover(&mut self, key: String, r: Option<(String, String)>) {
        if key != self.np.cover_key {
            return;
        }
        let Some((cover, backdrop)) = r else { return };
        self.np.cover_path = Some(cover.clone());
        self.np.backdrop_path = Some(backdrop.clone());
        if let Some(l) = &self.hero_loader {
            l.request(&cover);
            l.request(&backdrop);
        }
    }

    /// A cover / backdrop image arrived (routed by path prefix).
    pub fn np_image(&mut self, ui: &AppWindow, path: String, img: slint::Image) {
        if self.np.cover_path.as_deref() == Some(path.as_str()) {
            ui.set_np_cover(img);
            ui.set_np_has_cover(true);
        } else if self.np.backdrop_path.as_deref() == Some(path.as_str()) {
            ui.set_np_bg(img);
            ui.set_np_has_bg(true);
        }
    }

    pub fn np_open(&mut self, ui: &AppWindow) {
        if self.saver.active {
            self.wake(ui);
        }
        self.np.open = true;
        ui.set_np_open(true);
        let weak = ui.as_weak();
        // The tick itself runs through the inbox (it needs the App).
        self.np_timer.start(
            slint::TimerMode::Repeated,
            Duration::from_secs(1),
            move || {
                if let Some(ui) = weak.upgrade() {
                    if let Ok(mut q) = crate::INBOX.lock() {
                        q.push(Msg::NpTick);
                    }
                    ui.invoke_inbox();
                }
            },
        );
    }

    pub fn np_close(&mut self, ui: &AppWindow) {
        self.np.open = false;
        self.np_timer.stop();
        ui.set_np_open(false);
        self.saver.last_input = Instant::now();
    }

    /// Something plays and the screen is idle: Now Playing instead of the screensaver.
    pub fn np_wants_screen(&self) -> bool {
        self.np.track.as_ref().is_some_and(|t| t.playing)
    }

    /// Input while Now Playing is open: A = play/pause, ← / → = previous / next, anything else closes.
    pub fn np_action(&mut self, ui: &AppWindow, action: Action) {
        let Some(t) = self.np.track.clone() else {
            self.np_close(ui);
            return;
        };
        self.saver.last_input = Instant::now();
        match action {
            Action::Select => {
                // Show the new state at once; the phone confirms on the next poll.
                let playing = !t.playing;
                let pos = self.np_position();
                if let Some(tr) = self.np.track.as_mut() {
                    tr.position_ms = pos;
                    tr.playing = playing;
                }
                self.np.at = Some(Instant::now());
                ui.set_np_playing(playing);
                command(&t.player, if t.playing { "Pause" } else { "Play" });
            }
            Action::Left => command(&t.player, "Previous"),
            Action::Right => command(&t.player, "Next"),
            Action::Up | Action::Down => {}
            _ => {
                self.np_close(ui);
                self.show_toast(ui, "Now Playing again: Y on the tab bar".into());
            }
        }
    }

    /// Snapshot mode: show a made-up track with real artwork.
    pub fn np_demo(&mut self, ui: &AppWindow, base: &str) {
        let t = Track {
            player: String::new(),
            device: "iPhone".into(),
            title: "Instant Crush".into(),
            artist: "Daft Punk".into(),
            album: "Random Access Memories".into(),
            playing: true,
            position_ms: 83_000,
            duration_ms: 337_000,
        };
        self.on_nowplaying(ui, Some(t.clone()));
        self.np_open(ui);
        if let Some((c, b)) = content::fetch_cover(base, &t.artist, &t.album, &t.title) {
            for p in [c.clone(), b.clone()] {
                if let Ok(d) = content::load(base, &p) {
                    self.np.cover_path = Some(c.clone());
                    self.np.backdrop_path = Some(b.clone());
                    self.np_image(ui, p, slint::Image::from_rgb8(d.buf));
                }
            }
        }
    }
}
