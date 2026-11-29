//! App state: tabs and pages, focus, posters and backdrops, input. (Startup wiring: main.rs.)

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Duration;

use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

use crate::nav::{Action, Nav, Outcome};
use crate::*;

/// Posters kept decoded in RAM (192x288 RGB = 166 KB each -> ~13 MB). Oldest are dropped.
pub(crate) const POSTER_CACHE: usize = 80;
/// Hero backdrops kept decoded (1920x450 RGB = 2.6 MB each).
pub(crate) const HERO_CACHE: usize = 3;
/// Wait this long on a title before loading its backdrop (fast scrolling loads nothing).
pub(crate) const HERO_DELAY: Duration = Duration::from_millis(220);

/// Results from network threads, drained on the UI thread by the `inbox` callback.
pub enum Msg {
    Home(hub_protocol::Home),
    Meta(String, Result<hub_protocol::Meta, String>),
    Streams(String, Result<hub_protocol::Streams, String>),
    Search(u64, Result<hub_protocol::Tab, String>),
    Account(Result<hub_protocol::Account, String>),
    /// A Settings command finished (ok?): refresh the values.
    SettingsChanged(bool),
    YouTube(Result<hub_protocol::YtPlay, String>),
    /// Sunshine app list (PC just came online).
    Games(Vec<String>),
    /// Status-bar PC check changed.
    Pc(bool),
    /// Bluetooth speaker: what the phone plays (None = no phone player).
    NowPlaying(Option<nowplaying::Track>),
    NpCover(String, Option<(String, String)>),
    NpTick,
    Toast(String),
    /// Title page "My list" finished: (id, added?, result).
    MyList(String, bool, Result<(), String>),
    /// Games tab: (app name, poster path) found by hub-server.
    GameArt(Vec<(String, String)>),
    /// A line from the phone remote.
    Remote(String),
    /// Settings → speed test result (Mbit/s).
    Speed(Result<f64, String>),
    /// Stream picker: a stream stayed focused long enough, look up its tracks (url).
    TracksDue(String),
    /// Stream picker: tracks of a stream (url, label).
    Tracks(String, Result<String, String>),
    /// Live TV tab (refreshed every few minutes for now / next).
    Tv(hub_protocol::TvGuide),
    /// "More like this" for (title name, result).
    Similar(String, Result<hub_protocol::Row, String>),
    /// Settings values read on a worker thread.
    Facts(Vec<(settings::Id, String)>),
}
pub static INBOX: Mutex<Vec<Msg>> = Mutex::new(Vec::new());

#[derive(Default)]
pub struct Images {
    pub(crate) posters: HashMap<String, slint::Image>,
    /// LRU order of `posters`: front = least recently needed.
    pub(crate) order: VecDeque<String>,
    pub(crate) pending: HashSet<String>,
    /// Average colour per poster path (tiny; kept for all).
    pub(crate) avg: HashMap<String, [u8; 3]>,
    pub(crate) heroes: HashMap<String, slint::Image>,
    pub(crate) hero_order: VecDeque<String>,
}

pub struct App {
    /// Active skin (look); its colours also go to the player overlay.
    pub(crate) skin: crate::skin::Skin,
    pub(crate) tabs: Vec<demo::Tab>,
    pub(crate) nav: Nav,
    pub(crate) cols: Rc<VecModel<i32>>,
    pub(crate) toast_timer: Timer,
    pub(crate) tab_timer: Timer,
    pub(crate) launch_timer: Timer,
    /// Stream picker: waits ~1 s on a focused stream before probing its tracks.
    pub(crate) tracks_timer: Timer,
    /// Look-ahead: after ~0.8 s on a YouTube / TV card the server resolves its link (cached).
    pub(crate) prefetch_timer: Timer,
    pub(crate) prefetched: Rc<std::cell::RefCell<HashMap<String, std::time::Instant>>>,
    /// "LT / RT" hint shown on the TV tab (once per start).
    pub(crate) tv_hint_shown: bool,
    /// TV tab: groups and lists from hub-server; the open group (None = the tiles).
    pub(crate) tv_guide: Option<hub_protocol::TvGuide>,
    pub(crate) tv_group: Option<usize>,
    /// Back from a channel: (row, col) to focus once the TV rows are in.
    pub(crate) tv_restore: Option<(usize, usize)>,
    /// Games tab: the console page open (folder name), None = consoles / recently played.
    pub(crate) games_console: Option<String>,
    /// Stream picker: url -> tracks label ("" = being looked up).
    pub(crate) tracks: HashMap<String, String>,
    pub(crate) hero_timer: Timer,
    /// Power menu: (button, time) of the first press; a second press within 4 s confirms.
    pub(crate) pending_power: Option<(usize, std::time::Instant)>,
    pub(crate) imgs: Images,
    /// Card models per tab and row (empty for non-media tabs), to swap posters in place.
    pub(crate) row_models: Vec<Vec<Rc<VecModel<Card>>>>,
    /// The pages model shown by the UI (one entry per tab), so one page can be replaced alone.
    pub(crate) pages: Rc<VecModel<Page>>,
    pub(crate) search: search::Search,
    /// Stremio account (None until hub-server answered).
    pub(crate) account: Option<hub_protocol::Account>,
    pub(crate) prefs: settings::Prefs,
    /// Stremio sign-in screen, when open.
    pub(crate) login: Option<settings::Login>,
    /// YouTube video waiting for its stream URL.
    pub(crate) yt_pending: Option<demo::Item>,
    /// Sunshine apps shown on the Games tab, and whether the PC answers.
    pub(crate) games: Vec<String>,
    pub(crate) pc_online: bool,
    /// Bluetooth speaker: Now Playing page.
    pub(crate) np: nowplaying::NowPlaying,
    pub(crate) np_timer: Timer,
    /// Settings tab focus (category / row).
    pub(crate) set: settings::SettingsFocus,
    /// Y on Continue watching: (id, first press) waiting for the second press.
    pub(crate) remove_pending: Option<(String, std::time::Instant)>,
    /// Games tab box art per app name (None = asked, nothing found).
    pub(crate) game_art: HashMap<String, Option<String>>,
    pub(crate) loader: Option<content::Loader>,
    pub(crate) hero_loader: Option<content::Loader>,
    pub(crate) want_hero: Option<String>,
    pub(crate) saver: Saver,
    /// Title page, when open.
    pub(crate) details: Option<details::Details>,
    /// hub-server base URL (None in --demo).
    pub(crate) base: Option<String>,
    /// Home focus to restore once the rows arrive (coming back from the player).
    pub(crate) restore: Option<(usize, usize, usize)>,
}

pub(crate) fn rgb(c: [u8; 3]) -> Color {
    Color::from_rgb_u8(c[0], c[1], c[2])
}

pub fn card(item: &demo::Item, imgs: &Images) -> Card {
    let (mut c1, mut c2) = demo::colors(&item.title);
    if let Some(a) = item.poster.as_ref().and_then(|p| imgs.avg.get(p)) {
        c1 = rgb(*a);
        c2 = rgb(a.map(|v| v / 3));
    }
    let poster = item
        .poster
        .as_ref()
        .and_then(|p| imgs.posters.get(p))
        .cloned();
    Card {
        title: item.title.as_str().into(),
        meta: item.meta.as_str().into(),
        synopsis: item.synopsis.as_str().into(),
        c1,
        c2,
        progress: item.progress,
        has_poster: poster.is_some(),
        poster: poster.unwrap_or_default(),
    }
}

pub fn row_lens(tab: &demo::Tab) -> Vec<usize> {
    match &tab.page {
        demo::Page::Media(rows) => rows.iter().map(|r| r.items.len()).collect(),
        demo::Page::Launcher { .. } => vec![1],
        demo::Page::Menu { items, .. } => vec![items.len()],
        demo::Page::Settings => vec![1], // focus handled by settings_action
    }
}

impl App {
    /// Build every tab's page; tab switches only change which one is visible.
    pub(crate) fn build_pages(&mut self, ui: &AppWindow) {
        self.row_models.clear();
        let mut pages = Vec::new();
        for t in 0..self.tabs.len() {
            let (page, models) = self.build_page(t);
            pages.push(page);
            self.row_models.push(models);
        }
        self.pages.set_vec(pages);
        ui.set_pages(ModelRc::from(self.pages.clone()));
    }

    /// Replace one tab's page (search results) without touching the others.
    pub(crate) fn rebuild_page(&mut self, t: usize) {
        let (page, models) = self.build_page(t);
        if t < self.pages.row_count() {
            self.pages.set_row_data(t, page);
            self.row_models[t] = models;
        }
    }

    pub(crate) fn build_page(&self, t: usize) -> (Page, Vec<Rc<VecModel<Card>>>) {
        let tab = &self.tabs[t];
        let mut models = Vec::new();
        let page = match &tab.page {
            demo::Page::Media(rows) => {
                let rows: Vec<Row> = rows
                    .iter()
                    .map(|r| {
                        let m = Rc::new(VecModel::from(
                            r.items
                                .iter()
                                .map(|i| card(i, &self.imgs))
                                .collect::<Vec<_>>(),
                        ));
                        models.push(m.clone());
                        Row {
                            title: r.title.as_str().into(),
                            wide: r.wide,
                            cards: ModelRc::from(m),
                        }
                    })
                    .collect();
                Page {
                    // 3 = search page (keyboard + result rows)
                    kind: if tab.name == "Search" { 3 } else { 0 },
                    rows: ModelRc::new(VecModel::from(rows)),
                    title: SharedString::new(),
                    text: SharedString::new(),
                    buttons: ModelRc::default(),
                    values: ModelRc::default(),
                }
            }
            demo::Page::Launcher { title, text, .. } => Page {
                kind: 1,
                rows: ModelRc::default(),
                title: (*title).into(),
                text: (*text).into(),
                buttons: ModelRc::default(),
                values: ModelRc::default(),
            },
            demo::Page::Settings => Page {
                kind: 4,
                rows: ModelRc::default(),
                title: "Settings".into(),
                text: SharedString::new(),
                buttons: ModelRc::default(),
                values: ModelRc::default(),
            },
            demo::Page::Menu { title, items } => Page {
                kind: 2,
                rows: ModelRc::default(),
                title: (*title).into(),
                text: SharedString::new(),
                buttons: ModelRc::new(VecModel::from(
                    items
                        .iter()
                        .map(|(label, _)| SharedString::from(*label))
                        .collect::<Vec<_>>(),
                )),
                values: ModelRc::default(),
            },
        };
        (page, models)
    }

    /// New content from hub-server: replace the Home / Movies / Series pages.
    pub(crate) fn set_home(&mut self, ui: &AppWindow, home: &hub_protocol::Home) {
        for st in &home.tabs {
            let rows = demo::rows_from(st);
            if rows.is_empty() {
                continue;
            }
            if let Some(t) = self.tabs.iter_mut().find(|t| t.name == st.name) {
                t.page = demo::Page::Media(rows);
            }
        }
        self.build_pages(ui);
        let in_tabs = self.nav.in_tabs;
        let refilled = home
            .tabs
            .iter()
            .any(|t| t.name == self.tabs[self.nav.tab].name);
        if let Some((tab, row, col)) = self.restore.take() {
            self.apply_restore(ui, tab, row, col);
        } else if !refilled {
            // Another tab is shown (e.g. Games, restored at start): leave its focus alone.
            self.sync(ui);
        } else {
            self.nav.set_rows(row_lens(&self.tabs[self.nav.tab]));
            self.nav.in_tabs = in_tabs && !self.nav.cols.is_empty() || self.nav.cols.is_empty();
            self.cols
                .set_vec(self.nav.cols.iter().map(|c| *c as i32).collect::<Vec<_>>());
            self.sync(ui);
        }
        self.refresh_suggestions(ui);
        // sync() touches the hero for the home focus; keep the title page's while it's open.
        if let Some(d) = &self.details {
            let item = d.item.clone();
            ui.set_hero(card(&item, &self.imgs));
            self.show_hero(ui, item.hero.clone());
        }
    }

    /// Back from the player / a game / AirPlay: same tab, row and card as before.
    pub(crate) fn apply_restore(&mut self, ui: &AppWindow, tab: usize, row: usize, col: usize) {
        self.nav.tab = tab.min(self.tabs.len() - 1);
        self.nav.set_rows(row_lens(&self.tabs[self.nav.tab]));
        if !self.nav.cols.is_empty() {
            self.nav.row = row.min(self.nav.cols.len() - 1);
            let len = row_lens(&self.tabs[self.nav.tab])[self.nav.row];
            self.nav.cols[self.nav.row] = col.min(len.saturating_sub(1));
            self.nav.in_tabs = false;
        }
        ui.set_page_index(self.nav.tab as i32);
        self.cols
            .set_vec(self.nav.cols.iter().map(|c| *c as i32).collect::<Vec<_>>());
        self.sync(ui);
    }

    /// Tabs whose content is on this device (not from hub-server): restore at once on start,
    /// instead of waiting ~2 s for the Home data (the screen showed Home meanwhile).
    pub(crate) fn restore_local_now(&mut self, ui: &AppWindow) {
        let Some((tab, row, col)) = self.restore else {
            return;
        };
        let local = self
            .tabs
            .get(tab)
            .is_some_and(|t| matches!(t.name, "Games" | "AirPlay" | "Settings" | "Search"));
        if local {
            self.restore = None;
            self.apply_restore(ui, tab, row, col);
        }
    }

    /// Switch focus state to the current tab.
    pub(crate) fn load_tab(&mut self, ui: &AppWindow) {
        if self.settings_tab() == Some(self.nav.tab) {
            self.refresh_facts(ui); // fresh numbers (network, power, …)
            self.settings_sync(ui);
        }
        // Search with nothing typed: fresh recent searches / popular titles.
        if self.on_search_tab() && self.search.query.is_empty() {
            let keys = self.search.keys;
            self.refresh_suggestions(ui);
            self.search.keys = keys;
        }
        // Games tab: pick up games copied in since the last look.
        if self.tabs[self.nav.tab].name == "Games" {
            let apps = self.games.clone();
            self.set_games(ui, apps);
        }
        // Long pages: say once per start how to skip through them.
        if self.tabs[self.nav.tab].name == "TV" && !std::mem::replace(&mut self.tv_hint_shown, true)
        {
            self.show_toast(ui, "LT / RT: jump between categories".into());
        }
        let in_tabs = self.nav.in_tabs;
        self.nav.set_rows(row_lens(&self.tabs[self.nav.tab]));
        // An empty tab (still loading, no channels) has nothing to focus but the tab bar.
        self.nav.in_tabs = in_tabs || self.nav.cols.is_empty();
        self.cols.set_vec(vec![0; self.nav.cols.len()]);
        self.sync(ui);
        // Dim, swap the visible page at the darkest point, brighten (see `dim` in app.slint).
        ui.set_dim(true);
        let weak = ui.as_weak();
        self.tab_timer.start(
            TimerMode::SingleShot,
            Duration::from_millis(110),
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_page_index(ui.get_tab_index());
                    ui.set_dim(false);
                }
            },
        );
    }

    pub(crate) fn focused_item(&self) -> Option<&demo::Item> {
        match &self.tabs[self.nav.tab].page {
            demo::Page::Media(rows) => rows
                .get(self.nav.row)?
                .items
                .get(*self.nav.cols.get(self.nav.row)?),
            _ => None,
        }
    }

    /// Push focus state to the UI, then load what became visible.
    pub(crate) fn sync(&mut self, ui: &AppWindow) {
        ui.set_tab_index(self.nav.tab as i32);
        ui.set_in_tabs(self.nav.in_tabs);
        ui.set_row_index(self.nav.row as i32);
        for (i, c) in self.nav.cols.iter().enumerate() {
            if self.cols.row_data(i) != Some(*c as i32) {
                self.cols.set_row_data(i, *c as i32);
            }
        }
        if let Some(item) = self.focused_item() {
            ui.set_hero(card(item, &self.imgs));
            let hero = item.hero.clone();
            self.show_hero(ui, hero);
        }
        self.request_visible();
        self.search_sync(ui);
        self.prefetch_focused();
        let on_continue = matches!(&self.tabs[self.nav.tab].page,
            demo::Page::Media(rows) if rows.get(self.nav.row).is_some_and(|r| r.title == "Continue watching"));
        let on_tv = !self.nav.in_tabs && self.focused_item().is_some_and(|i| i.kind == "tv");
        let on_favs = matches!(&self.tabs[self.nav.tab].page,
            demo::Page::Media(rows) if rows.get(self.nav.row).is_some_and(|r| r.title == "Favorites"));
        ui.set_card_hint(if on_continue {
            "Y  Remove from Continue watching".into()
        } else if on_tv && on_favs {
            "A  Watch      Y  Remove from Favorites".into()
        } else if on_tv {
            "A  Watch      Y  Add to Favorites".into()
        } else {
            SharedString::new()
        });
    }

    /// Backdrop for the focused title: from cache now, or load after a short pause.
    pub(crate) fn show_hero(&mut self, ui: &AppWindow, path: Option<String>) {
        self.want_hero = path.clone();
        self.hero_timer.stop();
        let Some(path) = path else {
            ui.set_has_hero_image(false);
            return;
        };
        if let Some(img) = self.imgs.heroes.get(&path) {
            ui.set_hero_image(img.clone());
            ui.set_has_hero_image(true);
            return;
        }
        ui.set_has_hero_image(false);
        if let Some(l) = self.hero_loader.clone() {
            self.hero_timer
                .start(TimerMode::SingleShot, HERO_DELAY, move || l.request(&path));
        }
    }

    /// Ask for posters around the focus: rows row-1..row+1, columns col-2..col+8.
    pub(crate) fn request_visible(&mut self) {
        let demo::Page::Media(rows) = &self.tabs[self.nav.tab].page else {
            return;
        };
        let mut needed = Vec::new();
        let first = self.nav.row.saturating_sub(1);
        for r in first..rows.len().min(self.nav.row + 2) {
            let c = self.nav.cols.get(r).copied().unwrap_or(0);
            let items = &rows[r].items;
            for it in &items[c.saturating_sub(2)..items.len().min(c + 9)] {
                if let Some(p) = &it.poster {
                    needed.push(p.clone());
                }
            }
        }
        for p in needed {
            if self.imgs.posters.contains_key(&p) {
                // Recently needed: move to the back of the LRU.
                if let Some(i) = self.imgs.order.iter().position(|x| *x == p) {
                    self.imgs.order.remove(i);
                }
                self.imgs.order.push_back(p);
            } else if !self.imgs.pending.contains(&p) {
                self.imgs.pending.insert(p.clone());
                if let Some(l) = &self.loader {
                    l.request(&p);
                }
            }
        }
    }

    /// Re-render every card showing `path`.
    pub(crate) fn refresh_cards(&self, path: &str) {
        for (t, models) in self.row_models.iter().enumerate() {
            let demo::Page::Media(rows) = &self.tabs[t].page else {
                continue;
            };
            for (r, m) in models.iter().enumerate() {
                for (i, it) in rows[r].items.iter().enumerate() {
                    if it.poster.as_deref() == Some(path) {
                        m.set_row_data(i, card(it, &self.imgs));
                    }
                }
            }
        }
    }

    pub(crate) fn poster_ready(
        &mut self,
        ui: &AppWindow,
        path: String,
        img: slint::Image,
        avg: [u8; 3],
    ) {
        self.imgs.pending.remove(&path);
        self.imgs.avg.insert(path.clone(), avg);
        self.imgs.posters.insert(path.clone(), img);
        self.imgs.order.push_back(path.clone());
        self.refresh_cards(&path);
        while self.imgs.order.len() > POSTER_CACHE {
            if let Some(old) = self.imgs.order.pop_front() {
                self.imgs.posters.remove(&old);
                self.refresh_cards(&old);
            }
        }
        // The focused card may have just got its colour.
        if self.focused_item().and_then(|i| i.poster.as_deref()) == Some(path.as_str())
            && let Some(item) = self.focused_item()
        {
            ui.set_hero(card(item, &self.imgs));
        }
    }

    pub(crate) fn hero_ready(&mut self, ui: &AppWindow, path: String, img: slint::Image) {
        self.imgs.heroes.insert(path.clone(), img.clone());
        self.imgs.hero_order.push_back(path.clone());
        while self.imgs.hero_order.len() > HERO_CACHE {
            if let Some(old) = self.imgs.hero_order.pop_front() {
                self.imgs.heroes.remove(&old);
            }
        }
        if self.want_hero.as_deref() == Some(path.as_str()) {
            ui.set_hero_image(img);
            ui.set_has_hero_image(true);
        }
    }

    /// Snapshot mode: load what's visible synchronously (no worker threads).
    pub(crate) fn load_visible_sync(&mut self, ui: &AppWindow, base: &str) {
        self.request_visible();
        let pending: Vec<String> = self.imgs.pending.drain().collect();
        for p in pending {
            if let Ok(d) = content::load(base, &p) {
                let img = slint::Image::from_rgb8(d.buf);
                self.poster_ready(ui, p, img, d.avg);
            }
        }
        if let Some(h) = self.want_hero.clone()
            && let Ok(d) = content::load(base, &h)
        {
            self.hero_ready(ui, h, slint::Image::from_rgb8(d.buf));
        }
    }

    pub(crate) fn show_toast(&self, ui: &AppWindow, text: String) {
        // Long enough to read: 2.5 s, longer messages up to 8 s.
        let ms = (text.chars().count() as u64 * 70).clamp(2500, 8000);
        ui.set_toast(text.into());
        let weak = ui.as_weak();
        self.toast_timer.start(
            TimerMode::SingleShot,
            std::time::Duration::from_millis(ms),
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast(SharedString::new());
                }
            },
        );
    }

    pub(crate) fn on_action(&mut self, ui: &AppWindow, action: Action) {
        // Any button wakes the screensaver and is otherwise ignored.
        if self.saver.active {
            self.wake(ui);
            return;
        }
        self.saver.last_input = std::time::Instant::now();
        if ui.get_qr_open() {
            ui.set_qr_open(false); // any button closes the pairing code
            return;
        }
        if ui.get_help_open() {
            ui.set_help_open(false); // any button closes the help
            return;
        }
        if action == Action::Help {
            self.show_help(ui);
            return;
        }
        // Home (Xbox button): close whatever is open and go to the Home tab, from anywhere.
        if action == Action::Home {
            if self.np.open {
                self.np_close(ui);
            }
            if self.login.is_some() {
                self.close_login(ui);
            }
            if self.details.is_some() {
                self.close_details(ui);
            }
            self.search.keys = false;
            self.set.row = None;
            self.nav.in_tabs = true;
            match self.nav.apply(Action::Home) {
                Outcome::TabChanged => self.load_tab(ui),
                _ => self.sync(ui),
            }
            return;
        }
        if self.np.open {
            self.np_action(ui, action);
            return;
        }
        if self.login.is_some() {
            self.login_action(ui, action);
            return;
        }
        if self.details.is_some() {
            self.details_action(ui, action);
            return;
        }
        // Y on the tab bar: back to Now Playing while a phone plays music.
        if action == Action::Option && self.nav.in_tabs && self.np.track.is_some() {
            self.np_open(ui);
            return;
        }
        if self.search_action(ui, action) || self.settings_action(ui, action) {
            return;
        }
        if action == Action::Option {
            // Y: TV channel -> Favorites; Continue watching -> remove (press twice).
            if let Some(item) = self.focused_item().filter(|i| i.kind == "tv").cloned() {
                self.tv_toggle_favorite(ui, &item);
            } else {
                self.remove_from_continue(ui);
            }
            return;
        }
        if action == Action::Back && (self.tv_back(ui) || self.games_back(ui)) {
            return;
        }
        match self.nav.apply(action) {
            Outcome::None => {}
            Outcome::Moved => self.sync(ui),
            Outcome::TabChanged => self.load_tab(ui),
            Outcome::Activate { tab, row, col } => match &self.tabs[tab].page {
                demo::Page::Media(rows) => {
                    let item = rows[row].items[col].clone();
                    if self.on_search_tab() && item.kind != "query" {
                        self.remember_search();
                    }
                    // YouTube and live TV play at once (no title page).
                    if item.kind == "query" {
                        self.search_again(ui, &item);
                    } else if item.kind == "tvgroup" {
                        self.tv_open_group(ui, &item);
                    } else if item.kind == "youtube" || item.kind == "tv" {
                        self.play_youtube(ui, &item);
                    } else if item.kind == "game" {
                        self.play_game(ui, &item);
                    } else if item.kind == "rom" {
                        self.play_rom(ui, &item);
                    } else if item.kind == "console" {
                        self.open_console(ui, &item);
                    } else {
                        self.open_details(ui, &item);
                    }
                }
                demo::Page::Settings => {} // handled by settings_action
                demo::Page::Launcher {
                    service: "", title, ..
                } => self.show_toast(ui, format!("{title}: coming soon")),
                demo::Page::Launcher { service, title, .. } => self.launch(ui, service, title),
                demo::Page::Menu { items, .. } => {
                    let (label, act) = items[col];
                    let now = std::time::Instant::now();
                    let confirmed = act == demo::PowerAction::RestartHub
                        || self.pending_power.is_some_and(|(c, t)| {
                            c == col && now - t < std::time::Duration::from_secs(4)
                        });
                    if confirmed {
                        self.pending_power = None;
                        self.power(ui, act, label);
                    } else {
                        self.pending_power = Some((col, now));
                        self.show_toast(ui, format!("Press A again to confirm: {label}"));
                    }
                }
            },
        }
    }

    /// Y on a Continue watching card: press twice to remove it (hub-server history).
    pub(crate) fn remove_from_continue(&mut self, ui: &AppWindow) {
        if self.nav.in_tabs {
            return;
        }
        let demo::Page::Media(rows) = &self.tabs[self.nav.tab].page else {
            return;
        };
        let Some(row) = rows
            .get(self.nav.row)
            .filter(|r| r.title == "Continue watching")
        else {
            return;
        };
        let Some(item) = self
            .nav
            .cols
            .get(self.nav.row)
            .and_then(|c| row.items.get(*c))
        else {
            return;
        };
        let (id, title) = (item.id.clone(), item.title.clone());
        let now = std::time::Instant::now();
        if self
            .remove_pending
            .as_ref()
            .is_some_and(|(p, t)| *p == id && now - *t < Duration::from_secs(4))
        {
            self.remove_pending = None;
            self.server_post_reload(
                ui,
                format!("/api/history/remove/{id}"),
                format!("Removed “{title}” from Continue watching"),
            );
        } else {
            self.remove_pending = Some((id, now));
            self.show_toast(
                ui,
                format!("Press Y again to remove “{title}” from Continue watching"),
            );
        }
    }
}
