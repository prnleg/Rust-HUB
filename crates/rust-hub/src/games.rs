//! Games tab: the apps Sunshine offers on the gaming PC (from `moonlight list`, cached so the row
//! is there while the PC is off). Choosing one starts Moonlight with that app; if the PC is off,
//! `hub-moonlight` wakes it first (Wake-on-LAN, MAC learned here while the PC is online).

use std::path::PathBuf;

use slint::ComponentHandle;

use crate::{App, AppWindow, Msg, content, demo};

/// The gaming PC (games.pc_host in hub.toml).
pub fn pc_host() -> &'static str {
    &crate::cfg().games.pc_host
}
/// Read by hub-moonlight (then deleted): which Sunshine app to start.
const APP_FILE: &str = "/tmp/hub-moonlight-app";

fn config(name: &str) -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(home).join(".config/rust-hub").join(name)
}

/// Cached app names (default: what hub-moonlight starts by default).
pub fn cached() -> Vec<String> {
    std::fs::read(config("games.json"))
        .ok()
        .and_then(|b| serde_json::from_slice::<Vec<String>>(&b).ok())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec!["Steam Big Picture".into(), "Desktop".into()])
}

/// The PC's MAC from the ARP table (only filled while it's reachable); saved for Wake-on-LAN.
pub fn learn_mac() {
    let Ok(arp) = std::fs::read_to_string("/proc/net/arp") else {
        return;
    };
    let Some(mac) = arp
        .lines()
        .filter_map(|l| {
            let f: Vec<&str> = l.split_whitespace().collect();
            (f.first() == Some(&pc_host()))
                .then(|| f.get(3).copied())
                .flatten()
        })
        .find(|m| m.len() == 17 && *m != "00:00:00:00:00:00")
    else {
        return;
    };
    let path = config("pc-mac");
    if std::fs::read_to_string(&path).is_ok_and(|s| s.trim() == mac) {
        return;
    }
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(path, format!("{mac}\n"));
}

/// `moonlight list` (PC online): app names in Sunshine's order.
fn list_apps() -> Option<Vec<String>> {
    let out = std::process::Command::new("moonlight")
        .args(["list", pc_host()])
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let apps: Vec<String> = text
        .lines()
        .filter_map(|l| {
            let (n, name) = l.trim().split_once(". ")?;
            n.parse::<u32>().ok()?;
            Some(name.trim().to_string())
        })
        .filter(|n| !n.is_empty())
        .collect();
    (!apps.is_empty()).then_some(apps)
}

pub fn items(
    apps: &[String],
    pc_online: bool,
    art: &std::collections::HashMap<String, Option<String>>,
) -> Vec<demo::Item> {
    let synopsis = if pc_online {
        "The PC is on. Quit the stream with Start + Back + LB + RB."
    } else if config("pc-mac").exists() {
        "The PC is off: it will be woken up first (Wake-on-LAN), which can take up to a minute."
    } else {
        "The PC is off. Turn it on by hand this time; once the Pi has seen it on, it can wake it."
    };
    apps.iter()
        .map(|a| demo::Item {
            id: a.clone(),
            kind: "game".into(),
            title: a.clone(),
            meta: "Stream from the Gaming PC".into(),
            synopsis: synopsis.into(),
            progress: 0.0,
            poster: art.get(a).cloned().flatten(),
            hero: None,
        })
        .collect()
}

impl App {
    fn games_tab(&self) -> Option<usize> {
        self.tabs.iter().position(|t| t.name == "Games")
    }

    /// Show `apps` (and the PC state) on the Games tab.
    pub fn set_games(&mut self, ui: &AppWindow, apps: Vec<String>) {
        let Some(t) = self.games_tab() else { return };
        let row = demo::DemoRow {
            title: "On your Gaming PC".into(),
            wide: false,
            items: items(&apps, self.pc_online, &self.game_art),
        };
        // Box art (Steam, by exact name) for apps not asked yet.
        if let Some(base) = self.base.clone() {
            let missing: Vec<String> = apps
                .iter()
                .filter(|a| !self.game_art.contains_key(*a))
                .cloned()
                .collect();
            for a in &missing {
                self.game_art.insert(a.clone(), None); // asked (None until found)
            }
            if !missing.is_empty() {
                let weak = ui.as_weak();
                std::thread::spawn(move || {
                    let found: Vec<(String, String)> = missing
                        .into_iter()
                        .filter_map(|a| content::fetch_game_art(&base, &a).map(|p| (a, p)))
                        .collect();
                    if found.is_empty() {
                        return;
                    }
                    if let Ok(mut q) = crate::INBOX.lock() {
                        q.push(Msg::GameArt(found));
                    }
                    let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
                });
            }
        }
        self.games = apps;
        // Gaming PC (if there is one) first, then a row per retro system with games on disk.
        let mut rows = Vec::new();
        if !pc_host().is_empty() {
            rows.push(row);
        }
        let found = crate::retro::scan();
        // A console page (A on its tile): only that console's games, A–Z.
        let console = self
            .games_console
            .as_deref()
            .and_then(|dir| found.iter().find(|(s, _)| s.dir == dir));
        if let Some((sys, games)) = console {
            rows = crate::retro::letter_rows(sys, games);
        } else {
            self.games_console = None;
            if crate::retro::available() {
                rows.push(demo::DemoRow {
                    title: "Retro consoles".into(),
                    wide: false,
                    items: crate::retro::console_items(&found),
                });
                let recent = crate::retro::recent_items(&found);
                if !recent.is_empty() {
                    rows.push(demo::DemoRow {
                        title: "Recently played".into(),
                        wide: false,
                        items: recent,
                    });
                }
            }
        }
        self.tabs[t].page = demo::Page::Media(rows);
        self.rebuild_page(t);
        if self.nav.tab == t {
            // Same row / card where possible (the PC row refreshes while the tab is open).
            let (in_tabs, row, cols) = (self.nav.in_tabs, self.nav.row, self.nav.cols.clone());
            let lens = crate::row_lens(&self.tabs[t]);
            self.nav.set_rows(lens.clone());
            self.nav.in_tabs = in_tabs || lens.is_empty();
            if !lens.is_empty() {
                self.nav.row = row.min(lens.len() - 1);
                for (i, c) in self.nav.cols.iter_mut().enumerate() {
                    *c = cols
                        .get(i)
                        .copied()
                        .unwrap_or(0)
                        .min(lens[i].saturating_sub(1));
                }
            }
            self.cols
                .set_vec(self.nav.cols.iter().map(|c| *c as i32).collect::<Vec<_>>());
            self.sync(ui);
        }
    }

    /// PC came online: learn its MAC and refresh the app list (worker thread).
    pub fn pc_changed(&mut self, ui: &AppWindow, online: bool) {
        let was = self.pc_online;
        self.pc_online = online;
        if online && !was {
            let weak = ui.as_weak();
            std::thread::spawn(move || {
                learn_mac();
                if let Some(apps) = list_apps() {
                    if let Ok(b) = serde_json::to_vec(&apps) {
                        let p = config("games.json");
                        if let Some(d) = p.parent() {
                            let _ = std::fs::create_dir_all(d);
                        }
                        let _ = std::fs::write(p, b);
                    }
                    if let Ok(mut q) = crate::INBOX.lock() {
                        q.push(Msg::Games(apps));
                    }
                    let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
                }
            });
        }
        if online != was {
            let apps = self.games.clone();
            self.set_games(ui, apps); // synopsis says on / off
        }
    }

    pub fn play_game(&mut self, ui: &AppWindow, item: &demo::Item) {
        if let Err(e) = std::fs::write(APP_FILE, &item.title) {
            self.show_toast(ui, format!("Can't start: {e}"));
            return;
        }
        self.launch(ui, "moonlight.service", &item.title);
    }
}

impl App {
    pub fn on_game_art(&mut self, ui: &AppWindow, found: Vec<(String, String)>) {
        for (app, poster) in found {
            self.game_art.insert(app, Some(poster));
        }
        let apps = self.games.clone();
        self.set_games(ui, apps);
        self.request_visible();
    }
}
