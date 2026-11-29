//! Settings tab (a vertical list: A changes / opens the focused entry) and the Stremio sign-in
//! screen (two fields + on-screen keyboard).
//!
//! Preferences live in `~/.config/rust-hub/settings.json` on the Pi. The Stremio password goes
//! to hub-server once (LAN) and on to api.strem.io; only hub-server keeps the auth key.

mod login;
mod prefs;
mod sysinfo;

pub use login::Login;
pub use prefs::Prefs;
use prefs::{DARK_MIN, GAME_MODES, SAVER_MIN, SUB_LANGS, SUB_SIZES};
use sysinfo::*;

use std::time::{Duration, Instant};

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::nav::Action;
use crate::{App, AppWindow, Msg, content, demo};

/// The code a new phone types while pairing (written by hub-bt-speaker pair).
const PASSKEY: &str = "/run/hub-bt-pair/passkey";

/// One settings row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Id {
    SubLang,
    SubSize,
    AudioLang,
    MaxQuality,
    AutoNext,
    Skin,
    TextSize,
    ScreenRes,
    Saver,
    Dark,
    NowPlaying,
    Speaker,
    PairPhone,
    PairController,
    Controller,
    GameQuality,
    WakePc,
    PcInfo,
    Account,
    Refresh,
    ClearContinue,
    Network,
    PhoneRemote,
    SpeedTest,
    Storage,
    Power,
    About,
    RestartHub,
    Reboot,
    Shutdown,
}

use Id::*;

/// Categories (left column) and their rows (right).
pub const CATS: [(&str, &[Id]); 6] = [
    (
        "Playback",
        &[SubLang, SubSize, AudioLang, MaxQuality, AutoNext],
    ),
    ("Screen", &[Skin, TextSize, ScreenRes, Saver, Dark]),
    (
        "Bluetooth",
        &[NowPlaying, Speaker, PairPhone, PairController, Controller],
    ),
    ("Games", &[GameQuality, WakePc, PcInfo]),
    ("Stremio", &[Account, Refresh, ClearContinue]),
    (
        "System",
        &[
            Network,
            PhoneRemote,
            SpeedTest,
            Storage,
            Power,
            About,
            RestartHub,
            Reboot,
            Shutdown,
        ],
    ),
];

fn label(id: Id) -> &'static str {
    match id {
        SubLang => "Subtitles",
        SubSize => "Subtitle size",
        AudioLang => "Audio language",
        MaxQuality => "Best stream quality",
        AutoNext => "Play next episode",
        Skin => "Skin",
        TextSize => "Text size",
        ScreenRes => "Screen resolution",
        Saver => "Screensaver",
        Dark => "Black screen",
        NowPlaying => "Now Playing",
        Speaker => "Bluetooth speaker",
        PairPhone => "Pair a phone",
        PairController => "Pair a controller",
        Controller => "Controller",
        GameQuality => "Stream quality",
        WakePc => "Wake the PC",
        PcInfo => "Gaming PC",
        Account => "Stremio account",
        Refresh => "Refresh add-ons and catalogs",
        ClearContinue => "Clear Continue watching",
        Network => "Network",
        PhoneRemote => "Phone remote",
        SpeedTest => "Speed to the server",
        Storage => "Storage",
        Power => "Power supply",
        About => "This Pi",
        RestartHub => "Restart Rust-HUB",
        Reboot => "Restart the Pi",
        Shutdown => "Shut down",
    }
}

/// One line under the list explaining the focused row.
fn hint(id: Id) -> &'static str {
    match id {
        SubLang => {
            "Picked automatically when a video starts (not when the audio is already Portuguese)."
        }
        SubSize => "Size of subtitles in the player.",
        AudioLang => {
            "Original keeps the film's own audio; Portuguese picks a dubbed track when there is one."
        }
        MaxQuality => {
            "720p starts faster and needs less Wi-Fi. A on the title page always uses this choice."
        }
        AutoNext => "At the end of an episode, the next one starts after a short countdown.",
        Skin => {
            "The look of Rust-HUB. Make your own: docs/skins.md (folder ~/.config/rust-hub/skins)."
        }
        TextSize => "Bigger text for reading from the sofa (titles, descriptions, Settings).",
        ScreenRes => {
            "Too big or blurry? The TV was probably off at start: A reads it again and restarts."
        }
        Saver => "Idle time before the slideshow starts.",
        Dark => "Idle time before the screen goes fully black.",
        NowPlaying => "What the phone plays, with controls. Also: Y on the tab bar.",
        Speaker => "Phones can play music on the TV (Bluetooth speaker). Uses ~8 MB while on.",
        PairPhone => {
            "Visible to phones for 2 minutes; a new phone types the code shown here. Paired phones just connect."
        }
        PairController => {
            "Hold the controller's pair button until it flashes fast, then press A here."
        }
        Controller => "Battery shows when the controller reports it.",
        GameQuality => "The TV shows 30 fps; 60 fps needs a strong Wi-Fi signal.",
        WakePc => "Sends Wake-on-LAN. The PC needs it enabled (BIOS + network adapter).",
        PcInfo => "The Pi learns the PC's address while it is on.",
        Account => "Your add-ons and library come from this account.",
        Refresh => "Reload add-ons from your account and rebuild the rows.",
        ClearContinue => "Removes every title from Continue watching (press A twice).",
        Network => "Wi-Fi name, signal (closer to 0 is better) and address.",
        PhoneRemote => "Shows a QR code: scan it with the phone camera to pair that phone.",
        SpeedTest => "Downloads 20 MB from the home server. Movies need ~10 Mbit/s, 4K files more.",
        Storage => "Free space on the SD card.",
        Power => "Low voltage causes crashes: use a 5 V 2.5 A power supply.",
        About => "Temperature, free memory, uptime.",
        RestartHub => "Restarts the home screen (a few seconds).",
        Reboot => "Press A twice.",
        Shutdown => "Press A twice. Unplug only after the green light stops.",
    }
}

fn next_in<T: PartialEq + Copy>(list: &[T], cur: T) -> T {
    let i = list
        .iter()
        .position(|v| *v == cur)
        .map_or(0, |i| (i + 1) % list.len());
    list[i]
}

/// Focus inside the Settings tab: a category, or one of its rows.
#[derive(Default)]
pub struct SettingsFocus {
    pub cat: usize,
    /// None = the category list has the focus.
    pub row: Option<usize>,
    /// Rows that need a second A press: (row, time of the first press).
    confirm: Option<(Id, Instant)>,
    /// Last speed test result.
    speed: Option<String>,
    /// Values that need a program to read (Bluetooth, network, power, ...): read on a worker
    /// thread when a category is shown, so moving through Settings never waits for them.
    facts: std::collections::HashMap<Id, String>,
}

/// Rows whose value comes from running a program (slow on a Pi 3: 50-300 ms each).
fn is_fact(id: Id) -> bool {
    matches!(
        id,
        Speaker | PairPhone | PairController | Controller | Network | Storage | Power | About
    )
}

/// Read one such value (worker thread).
fn fact(id: Id) -> String {
    match id {
        Speaker => match bt_status().as_str() {
            "on" | "pairing" => "On",
            "off" => "Off",
            _ => "Not available",
        }
        .into(),
        PairPhone => match bt_status().as_str() {
            "pairing" => match sysinfo::read_trim(PASSKEY) {
                Some(c) if c.len() == 6 => {
                    format!("Code {} {} · type it on the phone", &c[..3], &c[3..])
                }
                _ => "Visible for 2 min…".into(),
            },
            "" => "—".into(),
            _ => "A to start".into(),
        },
        PairController => if run(
            "systemctl",
            &["is-active", "hub-bt-pair-controller.service"],
        ) == "active"
        {
            "Searching…"
        } else {
            "A to start"
        }
        .into(),
        Controller => controller(),
        Network => network(),
        Storage => storage(),
        Power => power(),
        About => about(),
        _ => String::new(),
    }
}

impl App {
    pub fn settings_tab(&self) -> Option<usize> {
        self.tabs
            .iter()
            .position(|t| matches!(t.page, demo::Page::Settings))
    }

    pub(crate) fn value(&self, id: Id) -> String {
        let p = &self.prefs;
        match id {
            SubLang => match p.sub_lang.as_str() {
                "eng" => "English",
                "off" => "Off",
                _ => "Portuguese (Brazil)",
            }
            .into(),
            SubSize => match p.sub_size {
                38 => "Small",
                56 => "Large",
                _ => "Medium",
            }
            .into(),
            AudioLang => if p.audio_lang == "por" {
                "Portuguese"
            } else {
                "Original"
            }
            .into(),
            MaxQuality => format!("{}p", p.max_quality),
            AutoNext => if p.auto_next { "On" } else { "Off" }.into(),
            Skin => crate::skin::list()
                .into_iter()
                .find(|(id, _)| *id == self.skin.id)
                .map(|(_, n)| n)
                .unwrap_or_else(|| self.skin.id.clone()),
            TextSize => prefs::TEXT_SCALES[p.text_size.min(prefs::TEXT_SCALES.len() - 1)]
                .0
                .into(),
            ScreenRes => crate::screen::describe(),
            Saver => format!("After {} min", p.saver_min),
            Dark => {
                if p.dark_min == 0 {
                    "Never".into()
                } else {
                    format!("After {} min idle", p.dark_min)
                }
            }
            NowPlaying => match &self.np.track {
                Some(t) if !t.title.is_empty() => {
                    format!("♪ {} — {} · A to open", t.title, t.artist)
                }
                Some(_) => "A phone is connected · A to open".into(),
                None => "Nothing playing".into(),
            },
            Speaker | PairPhone | PairController | Controller | Network | Storage | Power
            | About => self
                .set
                .facts
                .get(&id)
                .cloned()
                .unwrap_or_else(|| "…".into()),
            GameQuality => GAME_MODES[p.game_mode.min(GAME_MODES.len() - 1)].0.into(),
            WakePc => if pc_mac().is_some() {
                "A to send"
            } else {
                "Not available yet"
            }
            .into(),
            PcInfo => {
                let state = if self.pc_online { "On" } else { "Off" };
                match pc_mac() {
                    Some(m) => format!("{state} · {} · {m}", crate::games::pc_host()),
                    None => format!("{state} · {}", crate::games::pc_host()),
                }
            }
            Account => match &self.account {
                Some(a) if a.signed_in => format!("{} · {} add-ons", a.email, a.addons),
                Some(_) => "Not signed in · A to sign in".into(),
                None => "Checking…".into(),
            },
            Refresh => "A to refresh".into(),
            ClearContinue => "A twice".into(),
            PhoneRemote => "A: show the pairing code".into(),
            SpeedTest => self.set.speed.clone().unwrap_or_else(|| "A to test".into()),
            RestartHub | Reboot | Shutdown => String::new(),
        }
    }

    /// Push categories, the rows of the selected category and the focus to the UI.
    pub fn settings_sync(&self, ui: &AppWindow) {
        let cat = self.set.cat.min(CATS.len() - 1);
        let (_, ids) = CATS[cat];
        let rows: Vec<crate::SettingRow> = ids
            .iter()
            .map(|id| crate::SettingRow {
                label: label(*id).into(),
                value: self.value(*id).into(),
            })
            .collect();
        ui.set_set_cats(ModelRc::new(VecModel::from(
            CATS.iter()
                .map(|(n, _)| SharedString::from(*n))
                .collect::<Vec<_>>(),
        )));
        ui.set_set_cat(cat as i32);
        ui.set_set_rows(ModelRc::new(VecModel::from(rows)));
        let on_page = self.settings_tab() == Some(self.nav.tab) && !self.nav.in_tabs;
        ui.set_set_row(match (on_page, self.set.row) {
            (true, Some(r)) => r as i32,
            _ => -1,
        });
        ui.set_set_cat_focus(on_page && self.set.row.is_none());
        ui.set_set_hint(match self.set.row {
            Some(r) => hint(ids[r.min(ids.len() - 1)]).into(),
            None => SharedString::new(),
        });
    }

    /// Input on the Settings tab. false = let `Nav` handle it (tabs).
    pub fn settings_action(&mut self, ui: &AppWindow, action: Action) -> bool {
        if self.settings_tab() != Some(self.nav.tab) {
            return false;
        }
        if matches!(action, Action::PrevTab | Action::NextTab | Action::Home) {
            self.set.row = None;
            self.nav.in_tabs = true;
            return false;
        }
        if self.nav.in_tabs {
            if matches!(action, Action::Down | Action::Select) {
                self.nav.in_tabs = false;
                self.set.row = None;
                self.sync(ui);
                self.settings_sync(ui);
                return true;
            }
            return false;
        }
        let n_rows = CATS[self.set.cat].1.len();
        let cat_before = self.set.cat;
        match (self.set.row, action) {
            (None, Action::Up) if self.set.cat == 0 => self.nav.in_tabs = true,
            (None, Action::Up) => self.set.cat -= 1,
            (None, Action::Down) if self.set.cat + 1 < CATS.len() => self.set.cat += 1,
            (None, Action::Right | Action::Select) => self.set.row = Some(0),
            (None, Action::Back) => self.nav.in_tabs = true,
            (Some(r), Action::Up) if r > 0 => self.set.row = Some(r - 1),
            (Some(r), Action::Down) if r + 1 < n_rows => self.set.row = Some(r + 1),
            (Some(_), Action::Left | Action::Back) => self.set.row = None,
            (Some(r), Action::Select) => {
                let id = CATS[self.set.cat].1[r];
                self.settings_activate(ui, id);
            }
            _ => return true,
        }
        if self.set.cat != cat_before {
            self.refresh_facts(ui);
        }
        self.sync(ui);
        self.settings_sync(ui);
        true
    }

    /// Read the shown category's slow values on a worker thread (-> `Msg::Facts`).
    pub(crate) fn refresh_facts(&self, ui: &AppWindow) {
        let ids: Vec<Id> = CATS[self.set.cat.min(CATS.len() - 1)]
            .1
            .iter()
            .copied()
            .filter(|id| is_fact(*id))
            .collect();
        if ids.is_empty() {
            return;
        }
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let facts = ids.into_iter().map(|id| (id, fact(id))).collect();
            if let Ok(mut q) = crate::INBOX.lock() {
                q.push(Msg::Facts(facts));
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
        });
    }

    pub fn on_facts(&mut self, ui: &AppWindow, facts: Vec<(Id, String)>) {
        self.set.facts.extend(facts);
        if self.settings_tab() == Some(self.nav.tab) {
            self.settings_sync(ui);
        }
    }

    /// Second press within 4 s?
    pub(crate) fn confirmed(&mut self, ui: &AppWindow, id: Id, what: &str) -> bool {
        let now = Instant::now();
        if self
            .set
            .confirm
            .is_some_and(|(c, t)| c == id && now - t < Duration::from_secs(4))
        {
            self.set.confirm = None;
            true
        } else {
            self.set.confirm = Some((id, now));
            self.show_toast(ui, format!("Press A again to {what}"));
            false
        }
    }

    pub(crate) fn settings_activate(&mut self, ui: &AppWindow, id: Id) {
        let p = &mut self.prefs;
        match id {
            SubLang => p.sub_lang = next_in(&SUB_LANGS, p.sub_lang.as_str()).into(),
            SubSize => p.sub_size = next_in(&SUB_SIZES, p.sub_size),
            AudioLang => {
                p.audio_lang = if p.audio_lang == "por" {
                    "original"
                } else {
                    "por"
                }
                .into()
            }
            MaxQuality => p.max_quality = if p.max_quality == 720 { 1080 } else { 720 },
            AutoNext => p.auto_next = !p.auto_next,
            GameQuality => p.game_mode = (p.game_mode + 1) % GAME_MODES.len(),
            Skin => {
                let all = crate::skin::list();
                let i = all
                    .iter()
                    .position(|(id, _)| *id == self.skin.id)
                    .map_or(0, |i| (i + 1) % all.len());
                let id = all[i].0.clone();
                self.skin = crate::skin::use_skin(ui, &id);
                self.prefs.skin = id;
                // Posters / backdrops are baked in the skin's background colour: load them again.
                self.imgs = crate::Images::default();
                self.build_pages(ui);
                self.sync(ui);
            }
            TextSize => {
                p.text_size = (p.text_size + 1) % prefs::TEXT_SCALES.len();
                let scale = p.text_scale();
                ui.global::<crate::Theme>().set_text_scale(scale);
            }
            Saver => {
                p.saver_min = next_in(&SAVER_MIN, p.saver_min);
                if std::env::var("RUST_HUB_SAVER_SECS").is_err() {
                    self.saver.after = self.prefs.saver_after();
                }
            }
            Dark => {
                p.dark_min = next_in(&DARK_MIN, p.dark_min);
                if std::env::var("RUST_HUB_DARK_SECS").is_err() {
                    self.saver.dark_after = self.prefs.dark_after();
                }
            }
            NowPlaying => {
                if self.np.track.is_some() {
                    self.np_open(ui);
                } else {
                    self.show_toast(ui, "Nothing is playing from a phone".into());
                }
            }
            Speaker => {
                let arg = if bt_status() == "off" { "on" } else { "off" };
                self.bt_command(ui, &["-n", "/opt/rust-hub/bin/hub-bt-speaker", arg]);
            }
            PairPhone => {
                self.bt_command(ui, &["-n", "systemctl", "start", "hub-bt-pair.service"]);
                self.show_toast(
                    ui,
                    format!(
                        "On your phone: Bluetooth → “{}”",
                        crate::cfg().ui.device_name
                    ),
                );
            }
            PairController => {
                self.bt_command(
                    ui,
                    &["-n", "systemctl", "start", "hub-bt-pair-controller.service"],
                );
                self.show_toast(
                    ui,
                    "Searching for a controller in pairing mode (1 min)…".into(),
                );
            }
            WakePc => match pc_mac() {
                Some(m) if wake(&m) => self.show_toast(ui, "Wake-on-LAN sent to the PC".into()),
                Some(_) => self.show_toast(ui, "Couldn't send Wake-on-LAN".into()),
                None => self.show_toast(
                    ui,
                    "Turn the PC on once so the Pi learns its address".into(),
                ),
            },
            Account => match &self.account {
                Some(a) if a.signed_in => {
                    if self.confirmed(ui, Account, "sign out of Stremio") {
                        self.account_call(ui, content::logout);
                        self.show_toast(ui, "Signing out…".into());
                    }
                }
                _ => self.open_login(ui),
            },
            Refresh => {
                self.server_post(
                    ui,
                    "/api/refresh",
                    "Refreshed: your add-ons and rows are reloading",
                );
            }
            ClearContinue => {
                if self.confirmed(ui, ClearContinue, "clear Continue watching") {
                    self.server_post(ui, "/api/history/clear", "Continue watching cleared");
                }
            }
            SpeedTest => {
                self.set.speed = Some("Testing…".into());
                self.speed_test(ui);
            }
            ScreenRes => {
                // Restarts Rust-HUB at the TV's mode; come back to this row.
                self.save_return();
                ui.set_launching("Reading the TV again…".into());
                if let Err(e) =
                    crate::system::systemctl(&["start", "--no-block", "hub-screen-rescan.service"])
                {
                    ui.set_launching("".into());
                    ui.set_toast(e.into());
                }
            }
            RestartHub => self.power(ui, demo::PowerAction::RestartHub, "Restart Rust-HUB"),
            Reboot => {
                if self.confirmed(ui, Reboot, "restart the Pi") {
                    self.power(ui, demo::PowerAction::Reboot, "Restart the Pi");
                }
            }
            Shutdown => {
                if self.confirmed(ui, Shutdown, "shut down") {
                    self.power(ui, demo::PowerAction::Shutdown, "Shut down");
                }
            }
            PhoneRemote => self.show_remote_qr(ui),
            Controller | PcInfo | Network | Storage | Power | About => {}
        }
        self.prefs.save();
    }

    /// POST to hub-server, then reload Home and show `done`.
    pub(crate) fn server_post(&self, ui: &AppWindow, path: &str, done: &str) {
        self.server_post_reload(ui, path.to_string(), done.to_string());
    }

    /// POST to hub-server on a worker thread, then show `done` and reload Home.
    pub fn server_post_reload(&self, ui: &AppWindow, path: String, done: String) {
        let Some(base) = self.base.clone() else {
            return;
        };
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let msg = match content::post_empty(&base, &path) {
                Ok(()) => done,
                Err(e) => format!("Didn't work: {e}"),
            };
            let home = content::fetch_home(&base).ok();
            if let Ok(mut q) = crate::INBOX.lock() {
                q.push(Msg::Toast(msg));
                if let Some(h) = home {
                    q.push(Msg::Home(h));
                }
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
        });
    }

    pub(crate) fn speed_test(&self, ui: &AppWindow) {
        let Some(base) = self.base.clone() else {
            return;
        };
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let r = content::speed_test(&base);
            if let Ok(mut q) = crate::INBOX.lock() {
                q.push(Msg::Speed(r));
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
        });
    }

    pub fn on_speed(&mut self, ui: &AppWindow, r: Result<f64, String>) {
        self.set.speed = Some(match r {
            Ok(mbit) => {
                let verdict = if mbit >= 25.0 {
                    "great"
                } else if mbit >= 12.0 {
                    "good for 1080p"
                } else {
                    "weak: try 720p"
                };
                format!("{mbit:.0} Mbit/s · {verdict}")
            }
            Err(e) => format!("Failed: {e}"),
        });
        self.settings_sync(ui);
    }

    /// Run a sudo command on a worker thread (enable/disable takes ~1 s), then refresh Settings.
    pub(crate) fn bt_command(&self, ui: &AppWindow, args: &[&str]) {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let ok = std::process::Command::new("sudo")
                .args(&args)
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status()
                .is_ok_and(|s| s.success());
            if let Ok(mut q) = crate::INBOX.lock() {
                q.push(Msg::SettingsChanged(ok));
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
            if ok && args.iter().any(|a| a.starts_with("hub-bt-pair")) {
                // Show the code a new phone must type (hub-bt-speaker writes it), and the end of
                // the pairing window (it closes by itself).
                let mut shown = None;
                for _ in 0..122 {
                    std::thread::sleep(Duration::from_secs(1));
                    let code = sysinfo::read_trim(PASSKEY);
                    if code != shown {
                        if let Ok(mut q) = crate::INBOX.lock() {
                            if let Some(c) = code.as_ref().filter(|c| c.len() == 6) {
                                q.push(Msg::Toast(format!(
                                    "Bluetooth code {} {}: type it on the phone",
                                    &c[..3],
                                    &c[3..]
                                )));
                            }
                            q.push(Msg::SettingsChanged(true));
                        }
                        let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
                        shown = code;
                    }
                }
                if let Ok(mut q) = crate::INBOX.lock() {
                    q.push(Msg::SettingsChanged(true));
                }
                let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
            }
        });
    }

    /// Ask hub-server something about the account on a worker thread.
    pub fn account_call(
        &self,
        ui: &AppWindow,
        f: impl FnOnce(&str) -> Result<hub_protocol::Account, String> + Send + 'static,
    ) {
        let Some(base) = self.base.clone() else {
            return;
        };
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let r = f(&base);
            if let Ok(mut q) = crate::INBOX.lock() {
                q.push(Msg::Account(r));
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
        });
    }

    pub fn on_account(&mut self, ui: &AppWindow, r: Result<hub_protocol::Account, String>) {
        let was = self
            .account
            .as_ref()
            .map(|a| (a.signed_in, a.email.clone()));
        match r {
            Ok(a) => {
                if self.login.as_ref().is_some_and(|l| l.busy) {
                    self.close_login(ui);
                    self.show_toast(
                        ui,
                        format!("Signed in as {} · {} add-ons", a.email, a.addons),
                    );
                }
                let changed = was.is_some_and(|w| w != (a.signed_in, a.email.clone()));
                self.account = Some(a);
                if changed {
                    // Different add-ons / library: reload Home now.
                    self.reload_home(ui);
                }
            }
            Err(e) => {
                if let Some(l) = self.login.as_mut().filter(|l| l.busy) {
                    l.busy = false;
                    l.password.clear();
                    let msg = if e.is_empty() {
                        "Sign-in failed".into()
                    } else {
                        e
                    };
                    ui.set_l_status(msg.into());
                    self.login_sync(ui);
                } else if self.account.is_none() {
                    self.account = Some(hub_protocol::Account::default());
                }
            }
        }
        self.settings_sync(ui);
    }

    pub fn reload_home(&self, ui: &AppWindow) {
        let Some(base) = self.base.clone() else {
            return;
        };
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            if let Ok(h) = content::fetch_home(&base)
                && let Ok(mut q) = crate::INBOX.lock()
            {
                q.push(Msg::Home(h));
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
        });
    }

    // ---------- sign-in screen ----------
}
