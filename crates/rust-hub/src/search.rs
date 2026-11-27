//! Search tab: on-screen keyboard (left) + result rows (right).
//!
//! The results are an ordinary media page (Movies row, Series row), so posters, the title page
//! and the poster cache work as everywhere else. The keyboard focus lives here, outside [`Nav`]:
//! while `keys` is true every action goes to [`App::search_action`]; Right from the last key
//! column (or the bottom row) moves into the results, Left from the first poster comes back.

use std::time::Duration;

use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::nav::Action;
use crate::{App, AppWindow, Msg, content, demo};

/// 6x6 letters/digits, then a bottom row of three wide keys (2 columns each).
const KEYS: [&str; 39] = [
    "a", "b", "c", "d", "e", "f", "g", "h", "i", "j", "k", "l", "m", "n", "o", "p", "q", "r", "s",
    "t", "u", "v", "w", "x", "y", "z", "1", "2", "3", "4", "5", "6", "7", "8", "9", "0", "Space",
    "Delete", "Clear",
];
const COLS: usize = 6;
const GRID: usize = 36;
/// Wait this long after the last key before asking the server.
const DEBOUNCE: Duration = Duration::from_millis(400);

#[derive(Default)]
pub struct Search {
    pub query: String,
    /// Focus is on the keyboard (not the tabs, not the results).
    pub keys: bool,
    pub key: usize,
    /// Bumped on every query change; older answers are dropped.
    seq: u64,
    timer: Timer,
}

/// Where a key-grid move ended up: a new key, or the edge it hit.
pub enum Edge {
    Up,
    Right,
    None,
}

/// D-pad on a keyboard of `grid` keys in rows of 6, then a bottom row of wide keys (2 columns
/// each) up to `total`. Shared by Search and the Stremio sign-in.
pub fn key_move(k: usize, a: Action, grid: usize, total: usize) -> Result<usize, Edge> {
    let rows = grid / COLS;
    let (r, c) = if k < grid {
        (k / COLS, k % COLS)
    } else {
        (rows, (k - grid) * 2)
    };
    let at = |r: usize, c: usize| {
        if r < rows {
            r * COLS + c
        } else {
            (grid + c / 2).min(total - 1)
        }
    };
    match a {
        Action::Up if r == 0 => Err(Edge::Up),
        Action::Up => Ok(at(r - 1, c)),
        Action::Down if r < rows => Ok(at(r + 1, c)),
        Action::Left if r < rows && c > 0 => Ok(k - 1),
        Action::Left if r == rows && k > grid => Ok(k - 1),
        Action::Right if r < rows && c + 1 < COLS => Ok(k + 1),
        Action::Right if r == rows && k + 1 < total => Ok(k + 1),
        Action::Right => Err(Edge::Right),
        _ => Err(Edge::None),
    }
}

pub fn keys_model() -> ModelRc<SharedString> {
    ModelRc::new(VecModel::from(
        KEYS.iter()
            .map(|k| SharedString::from(*k))
            .collect::<Vec<_>>(),
    ))
}

impl App {
    pub fn search_tab(&self) -> Option<usize> {
        self.tabs.iter().position(|t| t.name == "Search")
    }

    fn on_search_tab(&self) -> bool {
        self.search_tab() == Some(self.nav.tab)
    }

    fn has_results(&self) -> bool {
        self.search_tab()
            .is_some_and(|t| matches!(&self.tabs[t].page, demo::Page::Media(r) if !r.is_empty()))
    }

    /// Keyboard focus state -> UI (call after `sync`).
    pub fn search_sync(&self, ui: &AppWindow) {
        let keys = self.on_search_tab() && self.search.keys;
        ui.set_s_key(if keys { self.search.key as i32 } else { -1 });
        if keys {
            ui.set_in_tabs(false);
        }
    }

    /// Handles the action if it belongs to the search page; false = let `Nav` handle it.
    pub fn search_action(&mut self, ui: &AppWindow, action: Action) -> bool {
        if !self.on_search_tab() {
            return false;
        }
        if matches!(action, Action::PrevTab | Action::NextTab | Action::Home) {
            self.search.keys = false;
            self.nav.in_tabs = true;
            return false;
        }
        if self.search.keys {
            self.key_action(ui, action);
            return true;
        }
        if self.nav.in_tabs {
            // From the tab bar, Down/A goes to the keyboard (not the results).
            if matches!(action, Action::Down | Action::Select) {
                self.search.keys = true;
                self.sync(ui);
                return true;
            }
            return false;
        }
        // In the results: Left from the first poster or B goes back to the keyboard.
        let col = self.nav.cols.get(self.nav.row).copied().unwrap_or(0);
        if (action == Action::Left && col == 0) || action == Action::Back {
            self.search.keys = true;
            self.sync(ui);
            return true;
        }
        false
    }

    fn key_action(&mut self, ui: &AppWindow, action: Action) {
        let k = self.search.key;
        match action {
            Action::Up | Action::Down | Action::Left | Action::Right => {
                match key_move(k, action, GRID, KEYS.len()) {
                    Ok(n) => self.search.key = n,
                    Err(Edge::Up) => {
                        self.search.keys = false;
                        self.nav.in_tabs = true;
                    }
                    Err(Edge::Right) if self.has_results() => {
                        self.search.keys = false;
                        self.nav.in_tabs = false;
                        self.nav.row = 0;
                        if let Some(c) = self.nav.cols.get_mut(0) {
                            *c = 0;
                        }
                    }
                    Err(_) => return,
                }
            }
            Action::Select => {
                match KEYS[k] {
                    "Space"
                        if !self.search.query.is_empty() && !self.search.query.ends_with(' ') =>
                    {
                        self.search.query.push(' ')
                    }
                    "Space" => {}
                    "Delete" => {
                        self.search.query.pop();
                    }
                    "Clear" => self.search.query.clear(),
                    ch => self.search.query.push_str(ch),
                }
                self.query_changed(ui);
            }
            Action::Back => {
                self.search.keys = false;
                self.nav.in_tabs = true;
            }
            _ => return,
        }
        self.sync(ui);
    }

    fn query_changed(&mut self, ui: &AppWindow) {
        ui.set_s_query(self.search.query.as_str().into());
        self.search.seq += 1;
        self.search.timer.stop();
        let q = self.search.query.trim().to_string();
        if q.chars().count() < 2 {
            ui.set_s_status(if q.is_empty() {
                "Type a movie or series name".into()
            } else {
                SharedString::new()
            });
            self.set_search_rows(ui, Vec::new());
            return;
        }
        ui.set_s_status("Searching…".into());
        let Some(base) = self.base.clone() else {
            ui.set_s_status("Search needs hub-server".into());
            return;
        };
        let seq = self.search.seq;
        let weak = ui.as_weak();
        self.search
            .timer
            .start(TimerMode::SingleShot, DEBOUNCE, move || {
                let (q, weak) = (q.clone(), weak.clone());
                let base = base.clone();
                std::thread::spawn(move || {
                    let r = content::fetch_search(&base, &q);
                    if let Ok(mut inbox) = crate::INBOX.lock() {
                        inbox.push(Msg::Search(seq, r));
                    }
                    let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
                });
            });
    }

    pub fn on_search(&mut self, ui: &AppWindow, seq: u64, r: Result<hub_protocol::Tab, String>) {
        if seq != self.search.seq {
            return; // the query changed since
        }
        match r {
            Ok(tab) => {
                let rows = demo::rows_from(&tab);
                ui.set_s_status(if rows.is_empty() {
                    format!("Nothing found for “{}”", self.search.query.trim()).into()
                } else {
                    SharedString::new()
                });
                self.set_search_rows(ui, rows);
            }
            Err(e) => ui.set_s_status(format!("Search failed: {e}").into()),
        }
    }

    fn set_search_rows(&mut self, ui: &AppWindow, rows: Vec<demo::DemoRow>) {
        let Some(t) = self.search_tab() else { return };
        self.tabs[t].page = demo::Page::Media(rows);
        self.rebuild_page(t);
        if self.nav.tab == t {
            let (in_tabs, keys) = (self.nav.in_tabs, self.search.keys);
            self.nav.set_rows(crate::row_lens(&self.tabs[t]));
            // New results: focus stays where it was (keyboard / tabs), never on a stale poster.
            self.nav.in_tabs = in_tabs;
            if !keys && !in_tabs {
                self.search.keys = true;
            }
            self.cols.set_vec(vec![0; self.nav.cols.len()]);
            self.sync(ui);
        }
    }
}

impl App {
    /// Snapshot mode: type `q` and search synchronously.
    pub fn search_type_sync(&mut self, ui: &AppWindow, base: &str, q: &str) {
        self.search.query = q.to_string();
        self.search.keys = true;
        self.query_changed(ui);
        self.search.timer.stop();
        let r = content::fetch_search(base, q);
        let seq = self.search.seq;
        self.on_search(ui, seq, r);
    }
}

impl App {
    /// Back from the player: same search again (results arrive like a normal search).
    pub fn search_restore(&mut self, ui: &AppWindow, q: &str) {
        self.search.query = q.to_string();
        self.query_changed(ui);
    }

    /// YouTube result: no title page; ask hub-server for the stream, then start the player.
    pub fn play_youtube(&mut self, ui: &AppWindow, item: &demo::Item) {
        let Some(base) = self.base.clone() else {
            return;
        };
        ui.set_launching(format!("Opening {}…", item.title).into());
        self.yt_pending = Some(item.clone());
        let id = item.id.clone();
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let r = content::fetch_youtube(&base, &id);
            if let Ok(mut q) = crate::INBOX.lock() {
                q.push(Msg::YouTube(r));
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
        });
    }

    pub fn on_youtube(&mut self, ui: &AppWindow, r: Result<hub_protocol::YtPlay, String>) {
        let Some(item) = self.yt_pending.take() else {
            return;
        };
        let p = match r {
            Ok(p) => p,
            Err(e) => {
                ui.set_launching(SharedString::new());
                self.show_toast(ui, format!("YouTube: {e}"));
                return;
            }
        };
        // 60 fps videos come back as a hub-server transcode path (1080p30).
        let url = if p.transcode {
            format!("{}{}", self.base.clone().unwrap_or_default(), p.url)
        } else {
            p.url
        };
        let req = serde_json::json!({
            "url": url,
            "audio": p.audio,
            "transcode": p.transcode,
            "start": 0,
            "title": item.title,
            "prefs": self.prefs.player(),
            "theme": crate::skin::player_colors(&self.skin),
            "subs": [],
        });
        let _ = std::fs::remove_file(crate::details::PLAY_ERROR_FILE);
        let _ = std::fs::remove_file(crate::details::NEXT_FILE);
        if let Err(e) = std::fs::write("/tmp/hub-play.json", req.to_string()) {
            ui.set_launching(SharedString::new());
            self.show_toast(ui, format!("Can't start the player: {e}"));
            return;
        }
        // Back to the title page (trailer) or to the same search (YouTube result).
        let ret = match &self.details {
            Some(d) => {
                let it = &d.item;
                let (season, ep, drow) = d.focus();
                serde_json::json!({
                    "tab": self.nav.tab, "row": self.nav.row,
                    "col": self.nav.cols.get(self.nav.row).copied().unwrap_or(0),
                    "season": season, "ep": ep, "drow": drow,
                    "item": {"id": it.id, "kind": it.kind, "title": it.title, "meta": it.meta,
                             "synopsis": it.synopsis, "poster": it.poster, "hero": it.hero},
                })
            }
            None => serde_json::json!({
                "tab": self.nav.tab, "row": self.nav.row,
                "col": self.nav.cols.get(self.nav.row).copied().unwrap_or(0),
                "search": self.search.query,
            }),
        };
        let _ = std::fs::write(crate::details::RETURN_FILE, ret.to_string());
        self.launch(ui, "hub-player.service", &item.title);
    }
}
