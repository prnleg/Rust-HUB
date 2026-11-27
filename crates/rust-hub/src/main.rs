//! Rust-HUB shell: home screen (hub-server content), launchers, power menu, status bar.
//!
//! Keys (Mac): arrows = move, Enter = A, Esc/Backspace = B, [ ] or q/e = LB/RB, h = Xbox button.
//! `--demo`: built-in demo content instead of hub-server. `HUB_SERVER=http://host:port` to override.

mod content;
mod demo;
mod details;
mod gamepad;
mod nav;
mod snapshot;
mod status;

use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;
use std::sync::Mutex;
use std::time::Duration;

use slint::{Color, ComponentHandle, Model, ModelRc, SharedString, Timer, TimerMode, VecModel};

use nav::{Action, Nav, Outcome};

slint::include_modules!();

/// Posters kept decoded in RAM (192x288 RGB = 166 KB each -> ~13 MB). Oldest are dropped.
const POSTER_CACHE: usize = 80;
/// Hero backdrops kept decoded (1920x450 RGB = 2.6 MB each).
const HERO_CACHE: usize = 3;
/// Wait this long on a title before loading its backdrop (fast scrolling loads nothing).
const HERO_DELAY: Duration = Duration::from_millis(220);

/// Screensaver: idle time before it starts (RUST_HUB_SAVER_SECS overrides), slide length.
const SAVER_AFTER: Duration = Duration::from_secs(5 * 60);
const SAVER_FADE: Duration = Duration::from_millis(3000);
const SAVER_SLIDE: Duration = Duration::from_secs(20);

/// Results from network threads, drained on the UI thread by the `inbox` callback.
pub enum Msg {
    Home(hub_protocol::Home),
    Meta(String, Result<hub_protocol::Meta, String>),
    Streams(String, Result<hub_protocol::Streams, String>),
}
pub static INBOX: Mutex<Vec<Msg>> = Mutex::new(Vec::new());

#[derive(Default)]
struct Images {
    posters: HashMap<String, slint::Image>,
    /// LRU order of `posters`: front = least recently needed.
    order: VecDeque<String>,
    pending: HashSet<String>,
    /// Average colour per poster path (tiny; kept for all).
    avg: HashMap<String, [u8; 3]>,
    heroes: HashMap<String, slint::Image>,
    hero_order: VecDeque<String>,
}

struct App {
    tabs: Vec<demo::Tab>,
    nav: Nav,
    cols: Rc<VecModel<i32>>,
    toast_timer: Timer,
    tab_timer: Timer,
    launch_timer: Timer,
    hero_timer: Timer,
    /// Power menu: (button, time) of the first press; a second press within 4 s confirms.
    pending_power: Option<(usize, std::time::Instant)>,
    imgs: Images,
    /// Card models per tab and row (empty for non-media tabs), to swap posters in place.
    row_models: Vec<Vec<Rc<VecModel<Card>>>>,
    loader: Option<content::Loader>,
    hero_loader: Option<content::Loader>,
    want_hero: Option<String>,
    saver: Saver,
    /// Title page, when open.
    details: Option<details::Details>,
    /// hub-server base URL (None in --demo).
    base: Option<String>,
    /// Home focus to restore once the rows arrive (coming back from the player).
    restore: Option<(usize, usize, usize)>,
}

/// Screensaver state: fade to black, then a slideshow of backdrops with clock + temperature.
struct Saver {
    active: bool,
    last_input: std::time::Instant,
    after: Duration,
    /// (wall image path, title), shuffled
    slides: Vec<(String, String)>,
    idx: usize,
    use_b: bool,
    want: Option<String>,
    timer: Timer,
}

fn rgb(c: [u8; 3]) -> Color {
    Color::from_rgb_u8(c[0], c[1], c[2])
}

pub(crate) fn card(item: &demo::Item, imgs: &Images) -> Card {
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

fn row_lens(tab: &demo::Tab) -> Vec<usize> {
    match &tab.page {
        demo::Page::Media(rows) => rows.iter().map(|r| r.items.len()).collect(),
        demo::Page::Launcher { .. } => vec![1],
        demo::Page::Menu { items, .. } => vec![items.len()],
    }
}

impl App {
    /// Build every tab's page; tab switches only change which one is visible.
    fn build_pages(&mut self, ui: &AppWindow) {
        self.row_models.clear();
        let mut pages = Vec::new();
        for t in &self.tabs {
            let mut models = Vec::new();
            pages.push(match &t.page {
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
                        kind: 0,
                        rows: ModelRc::new(VecModel::from(rows)),
                        title: SharedString::new(),
                        text: SharedString::new(),
                        buttons: ModelRc::default(),
                    }
                }
                demo::Page::Launcher { title, text, .. } => Page {
                    kind: 1,
                    rows: ModelRc::default(),
                    title: (*title).into(),
                    text: (*text).into(),
                    buttons: ModelRc::default(),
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
                },
            });
            self.row_models.push(models);
        }
        ui.set_pages(ModelRc::new(VecModel::from(pages)));
    }

    /// New content from hub-server: replace the Home / Movies / Series pages.
    fn set_home(&mut self, ui: &AppWindow, home: &hub_protocol::Home) {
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
        if let Some((tab, row, col)) = self.restore.take() {
            // Back from the player: same tab / row / poster as before.
            self.nav.tab = tab.min(self.tabs.len() - 1);
            self.nav.set_rows(row_lens(&self.tabs[self.nav.tab]));
            if !self.nav.cols.is_empty() {
                self.nav.row = row.min(self.nav.cols.len() - 1);
                let len = row_lens(&self.tabs[self.nav.tab])[self.nav.row];
                self.nav.cols[self.nav.row] = col.min(len.saturating_sub(1));
                self.nav.in_tabs = false;
            }
            ui.set_page_index(self.nav.tab as i32);
        } else {
            self.nav.set_rows(row_lens(&self.tabs[self.nav.tab]));
            self.nav.in_tabs = in_tabs && !self.nav.cols.is_empty() || self.nav.cols.is_empty();
        }
        self.cols.set_vec(vec![0; self.nav.cols.len()]);
        self.sync(ui);
        // sync() touches the hero for the home focus; keep the title page's while it's open.
        if let Some(d) = &self.details {
            let item = d.item.clone();
            ui.set_hero(card(&item, &self.imgs));
            self.show_hero(ui, item.hero.clone());
        }
    }

    /// Switch focus state to the current tab.
    fn load_tab(&mut self, ui: &AppWindow) {
        let in_tabs = self.nav.in_tabs;
        self.nav.set_rows(row_lens(&self.tabs[self.nav.tab]));
        self.nav.in_tabs = in_tabs;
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

    fn focused_item(&self) -> Option<&demo::Item> {
        match &self.tabs[self.nav.tab].page {
            demo::Page::Media(rows) => rows
                .get(self.nav.row)?
                .items
                .get(*self.nav.cols.get(self.nav.row)?),
            _ => None,
        }
    }

    /// Push focus state to the UI, then load what became visible.
    fn sync(&mut self, ui: &AppWindow) {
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
    }

    /// Backdrop for the focused title: from cache now, or load after a short pause.
    fn show_hero(&mut self, ui: &AppWindow, path: Option<String>) {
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
    fn request_visible(&mut self) {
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
    fn refresh_cards(&self, path: &str) {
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

    fn poster_ready(&mut self, ui: &AppWindow, path: String, img: slint::Image, avg: [u8; 3]) {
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

    fn hero_ready(&mut self, ui: &AppWindow, path: String, img: slint::Image) {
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
    fn load_visible_sync(&mut self, ui: &AppWindow, base: &str) {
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

    fn show_toast(&self, ui: &AppWindow, text: String) {
        ui.set_toast(text.into());
        let weak = ui.as_weak();
        self.toast_timer.start(
            TimerMode::SingleShot,
            std::time::Duration::from_millis(2500),
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_toast(SharedString::new());
                }
            },
        );
    }

    fn saver_due(&self) -> bool {
        !self.saver.active && self.saver.last_input.elapsed() >= self.saver.after
    }

    fn start_saver(&mut self, ui: &AppWindow) {
        self.saver.active = true;
        ui.set_saver(true);
        // Backdrops of everything on the Home/Movies/Series pages, shuffled.
        let mut slides: Vec<(String, String)> = Vec::new();
        for t in &self.tabs {
            if let demo::Page::Media(rows) = &t.page {
                for it in rows.iter().flat_map(|r| &r.items) {
                    if let Some(h) = &it.hero {
                        let wall = h.replacen("/img/hero/", "/img/wall/", 1);
                        if !slides.iter().any(|(p, _)| *p == wall) {
                            slides.push((wall, it.title.clone()));
                        }
                    }
                }
            }
        }
        let mut seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)
            | 1;
        for i in (1..slides.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            slides.swap(i, (seed % (i as u64 + 1)) as usize);
        }
        self.saver.slides = slides;
        self.saver.idx = 0;
        // First slide once the screen is black.
        let l = self.hero_loader.clone();
        let first = self.saver.slides.first().map(|(p, _)| p.clone());
        self.saver.want = first.clone();
        if let (Some(l), Some(p)) = (l, first) {
            self.saver
                .timer
                .start(TimerMode::SingleShot, SAVER_FADE, move || l.request(&p));
        }
    }

    fn wake(&mut self, ui: &AppWindow) {
        self.saver.active = false;
        self.saver.want = None;
        self.saver.timer.stop();
        self.saver.last_input = std::time::Instant::now();
        ui.set_saver(false);
        ui.set_saver_show(false);
    }

    /// A screensaver backdrop arrived: crossfade to it, queue the next one.
    fn wall_ready(&mut self, ui: &AppWindow, path: String, img: slint::Image) {
        if !self.saver.active || self.saver.want.as_deref() != Some(path.as_str()) {
            return;
        }
        let title = self
            .saver
            .slides
            .get(self.saver.idx)
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        self.saver.use_b = !self.saver.use_b;
        if self.saver.use_b {
            ui.set_saver_b(img);
        } else {
            ui.set_saver_a(img);
        }
        ui.set_saver_use_b(self.saver.use_b);
        ui.set_saver_title(title.into());
        ui.set_saver_show(true);
        if self.saver.slides.is_empty() {
            return;
        }
        self.saver.idx = (self.saver.idx + 1) % self.saver.slides.len();
        let next = self.saver.slides[self.saver.idx].0.clone();
        self.saver.want = Some(next.clone());
        if let Some(l) = self.hero_loader.clone() {
            self.saver
                .timer
                .start(TimerMode::SingleShot, SAVER_SLIDE, move || l.request(&next));
        }
    }

    fn on_action(&mut self, ui: &AppWindow, action: Action) {
        // Any button wakes the screensaver and is otherwise ignored.
        if self.saver.active {
            self.wake(ui);
            return;
        }
        self.saver.last_input = std::time::Instant::now();
        if self.details.is_some() {
            self.details_action(ui, action);
            return;
        }
        match self.nav.apply(action) {
            Outcome::None => {}
            Outcome::Moved => self.sync(ui),
            Outcome::TabChanged => self.load_tab(ui),
            Outcome::Activate { tab, row, col } => match &self.tabs[tab].page {
                demo::Page::Media(rows) => {
                    let item = rows[row].items[col].clone();
                    self.open_details(ui, &item);
                }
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

    /// Power actions: fade to black with a message, then ask systemd.
    fn power(&self, ui: &AppWindow, act: demo::PowerAction, label: &str) {
        ui.set_launching(format!("{label}…").into());
        let weak = ui.as_weak();
        self.launch_timer.start(
            TimerMode::SingleShot,
            std::time::Duration::from_millis(650),
            move || {
                let Some(ui) = weak.upgrade() else { return };
                let args: &[&str] = match act {
                    demo::PowerAction::RestartHub => &["restart", "--no-block", "rust-hub.service"],
                    demo::PowerAction::Reboot => &["reboot"],
                    demo::PowerAction::Shutdown => &["poweroff"],
                };
                if let Err(e) = systemctl(args) {
                    ui.set_launching(SharedString::new());
                    ui.set_toast(e.into());
                }
            },
        );
    }

    /// Fade to black with "Opening X…", then hand the screen over.
    fn launch(&self, ui: &AppWindow, service: &str, title: &str) {
        let service = service.to_string();
        ui.set_launching(format!("Opening {title}…").into());
        let weak = ui.as_weak();
        self.launch_timer.start(
            TimerMode::SingleShot,
            std::time::Duration::from_millis(650),
            move || {
                let Some(ui) = weak.upgrade() else { return };
                if let Err(e) = start_service(&service) {
                    ui.set_launching(SharedString::new());
                    ui.set_toast(e.into());
                }
            },
        );
    }
}

/// Hand the screen to another app. Its unit `Conflicts=` with rust-hub.service, so systemd stops us.
fn start_service(service: &str) -> Result<(), String> {
    systemctl(&["start", "--no-block", service])
}

/// `sudo -n systemctl ...` (raspi has passwordless sudo). Blanks the text console first: it shows
/// for a moment between us and the next app. tty0 = whichever console is on screen (needs group tty).
#[cfg(feature = "pi")]
fn systemctl(args: &[&str]) -> Result<(), String> {
    use std::io::Write;
    for tty in ["/dev/tty0", "/dev/tty1"] {
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(tty) {
            // clear screen, cursor home, hide cursor
            let _ = f.write_all(b"\x1b[2J\x1b[H\x1b[?25l");
        }
    }
    let ok = std::process::Command::new("sudo")
        .arg("-n")
        .arg("systemctl")
        .args(args)
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        Ok(())
    } else {
        Err(format!("Could not run systemctl {}", args.join(" ")))
    }
}

#[cfg(not(feature = "pi"))]
fn systemctl(args: &[&str]) -> Result<(), String> {
    Err(format!(
        "Would run: systemctl {} (on the Pi)",
        args.join(" ")
    ))
}

fn main() -> Result<(), slint::PlatformError> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let demo_only = args.iter().any(|a| a == "--demo");
    args.retain(|a| a != "--demo");
    let snapshot =
        (args.first().map(String::as_str) == Some("--snapshot")).then(snapshot::Snapshot::install);
    let base = content::server_url();

    let ui = AppWindow::new()?;
    let mut tabs = demo::tabs();
    if !demo_only {
        // Real content comes from hub-server; until then the media tabs are empty ("Loading…").
        for t in &mut tabs {
            if let demo::Page::Media(rows) = &mut t.page {
                rows.clear();
            }
        }
    }
    let tab_names: Vec<SharedString> = tabs.iter().map(|t| t.name.into()).collect();
    ui.set_tabs(ModelRc::new(VecModel::from(tab_names)));

    let cols = Rc::new(VecModel::<i32>::default());
    ui.set_cols(ModelRc::from(cols.clone()));
    let nav = Nav::new(tabs.len(), row_lens(&tabs[0]));
    let app = Rc::new(RefCell::new(App {
        tabs,
        nav,
        cols,
        toast_timer: Timer::default(),
        tab_timer: Timer::default(),
        launch_timer: Timer::default(),
        hero_timer: Timer::default(),
        pending_power: None,
        imgs: Images::default(),
        row_models: Vec::new(),
        loader: None,
        hero_loader: None,
        want_hero: None,
        saver: Saver {
            active: false,
            last_input: std::time::Instant::now(),
            after: std::env::var("RUST_HUB_SAVER_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .map(Duration::from_secs)
                .unwrap_or(SAVER_AFTER),
            slides: Vec::new(),
            idx: 0,
            use_b: false,
            want: None,
            timer: Timer::default(),
        },
        details: None,
        base: (!demo_only).then(|| base.clone()),
        restore: None,
    }));
    app.borrow_mut().build_pages(&ui);
    app.borrow_mut().load_tab(&ui);

    {
        let app = app.clone();
        let weak = ui.as_weak();
        ui.on_action(move |name| {
            if let (Some(ui), Some(action)) = (weak.upgrade(), Action::parse(&name)) {
                app.borrow_mut().on_action(&ui, action);
            }
        });
    }

    if let Some(snap) = snapshot {
        // rust-hub --snapshot out.png [--demo] [action ...]   (loads content synchronously)
        let out = args
            .get(1)
            .cloned()
            .unwrap_or_else(|| "snapshot.png".into());
        ui.show()?;
        ui.set_intro(false);
        let st = status::check();
        ui.set_pc_online(st.pc);
        ui.set_server_online(st.server);
        ui.set_low_power(st.low_power);
        ui.set_status_known(true);
        if !demo_only {
            match content::fetch_home(&base) {
                Ok(h) => app.borrow_mut().set_home(&ui, &h),
                Err(e) => eprintln!("hub-server: {e} (showing demo)"),
            }
        }
        app.borrow_mut().load_visible_sync(&ui, &base);
        snap.settle();
        for a in &args[2.min(args.len())..] {
            if a == "saver" {
                // Start the screensaver and load its first backdrop synchronously.
                app.borrow_mut().start_saver(&ui);
                let first = app.borrow().saver.want.clone();
                if let Some(p) = first
                    && let Ok(d) = content::load(&base, &p)
                {
                    app.borrow_mut()
                        .wall_ready(&ui, p, slint::Image::from_rgb8(d.buf));
                }
                ui.set_clock("21:47".into());
                if let Ok(w) = content::fetch_weather(&base) {
                    ui.set_weather_long(format!("{:.0}° · {}", w.temp_c, w.label()).into());
                }
                snap.settle();
                snap.settle();
                snap.settle();
                continue;
            }
            ui.invoke_action(a.as_str().into());
            app.borrow_mut().load_visible_sync(&ui, &base);
            app.borrow_mut().details_load_sync(&ui, &base);
            snap.settle();
        }
        snap.save(&out)
            .map_err(|e| slint::PlatformError::Other(e.to_string()))?;
        eprintln!("saved {out}");
        return Ok(());
    }

    // ---- content from hub-server (network + JPEG decode off the UI thread) ----
    {
        let app2 = app.clone();
        let weak = ui.as_weak();
        ui.on_poster_loaded(move |path, img, r, g, b| {
            if let Some(ui) = weak.upgrade() {
                app2.borrow_mut()
                    .poster_ready(&ui, path.into(), img, [r as u8, g as u8, b as u8]);
            }
        });
        let app2 = app.clone();
        let weak = ui.as_weak();
        ui.on_hero_loaded(move |path, img| {
            if let Some(ui) = weak.upgrade() {
                if path.starts_with("/img/wall/") {
                    app2.borrow_mut().wall_ready(&ui, path.into(), img);
                } else {
                    app2.borrow_mut().hero_ready(&ui, path.into(), img);
                }
            }
        });
        let app2 = app.clone();
        let weak = ui.as_weak();
        ui.on_inbox(move || {
            let msgs: Vec<Msg> = INBOX
                .lock()
                .map(|mut q| std::mem::take(&mut *q))
                .unwrap_or_default();
            let Some(ui) = weak.upgrade() else { return };
            for m in msgs {
                let mut a = app2.borrow_mut();
                match m {
                    Msg::Home(h) => a.set_home(&ui, &h),
                    Msg::Meta(id, r) => a.on_meta(&ui, id, r),
                    Msg::Streams(id, r) => a.on_streams(&ui, id, r),
                }
            }
        });
    }
    if !demo_only {
        let weak = ui.as_weak();
        let poster_loader =
            content::Loader::spawn("poster", base.clone(), 2, move |res| match res {
                Ok(d) => {
                    let _ = weak.upgrade_in_event_loop(move |ui| {
                        let img = slint::Image::from_rgb8(d.buf);
                        let [r, g, b] = d.avg;
                        ui.invoke_poster_loaded(d.path.into(), img, r as i32, g as i32, b as i32);
                    });
                }
                Err(e) => eprintln!("poster: {e}"),
            });
        let weak = ui.as_weak();
        let hero_loader = content::Loader::spawn("hero", base.clone(), 1, move |res| match res {
            Ok(d) => {
                let _ = weak.upgrade_in_event_loop(move |ui| {
                    ui.invoke_hero_loaded(d.path.into(), slint::Image::from_rgb8(d.buf));
                });
            }
            Err(e) => eprintln!("hero: {e}"),
        });
        {
            let mut a = app.borrow_mut();
            a.loader = Some(poster_loader);
            a.hero_loader = Some(hero_loader);
        }
        // Coming back from the player: reopen the title page right away; home focus follows the rows.
        if let Some(r) = details::take_return() {
            let mut a = app.borrow_mut();
            a.restore = Some((r.tab, r.row, r.col));
            a.open_details_at(&ui, &r.item, Some(r.focus));
        }
        // Home rows: retry every 30 s until the server answers, then refresh every 30 min.
        let weak = ui.as_weak();
        let base = base.clone();
        std::thread::Builder::new()
            .name("home".into())
            .spawn(move || {
                // At boot the network may not be up yet: retry every 3 s for the first minute.
                let mut attempts = 0u32;
                loop {
                    attempts += 1;
                    let wait = match content::fetch_home(&base) {
                        Ok(h) => {
                            if let Ok(mut q) = INBOX.lock() {
                                q.push(Msg::Home(h));
                            }
                            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
                            Duration::from_secs(30 * 60)
                        }
                        Err(e) => {
                            eprintln!("hub-server: {e}");
                            let msg = if attempts < 3 {
                                "Loading your catalogs…".to_string()
                            } else {
                                "Can't reach hub-server (192.168.15.3). Retrying…".to_string()
                            };
                            let _ = weak
                                .upgrade_in_event_loop(move |ui| ui.set_media_status(msg.into()));
                            Duration::from_secs(if attempts < 20 { 3 } else { 30 })
                        }
                    };
                    std::thread::sleep(wait);
                }
            })
            .expect("spawn home thread");
    }

    // Controller: actions come from another thread, hop to the UI thread.
    {
        let weak = ui.as_weak();
        gamepad::spawn(move |action| {
            let _ = weak.upgrade_in_event_loop(move |ui| ui.invoke_action(action.name().into()));
        });
    }

    // RUST_HUB_FPS=1: log frames drawn per second (only seconds with drawing) to the journal.
    let fps_timer = Timer::default();
    if std::env::var_os("RUST_HUB_FPS").is_some() {
        let frames = Rc::new(std::cell::Cell::new(0u32));
        let f = frames.clone();
        ui.window()
            .set_rendering_notifier(move |state, _| {
                if matches!(state, slint::RenderingState::AfterRendering) {
                    f.set(f.get() + 1);
                }
            })
            .map_err(|e| slint::PlatformError::Other(format!("{e:?}")))?;
        fps_timer.start(
            TimerMode::Repeated,
            std::time::Duration::from_secs(1),
            move || {
                let n = frames.replace(0);
                if n > 0 {
                    eprintln!("fps: {n}");
                }
            },
        );
    }

    // Status bar (PC, server, power)
    {
        let weak = ui.as_weak();
        status::spawn(move |st| {
            let _ = weak.upgrade_in_event_loop(move |ui| {
                ui.set_pc_online(st.pc);
                ui.set_server_online(st.server);
                ui.set_low_power(st.low_power);
                ui.set_status_known(true);
            });
        });
    }

    // Fade in from black (see `intro` in app.slint)
    let intro_timer = Timer::default();
    {
        let weak = ui.as_weak();
        intro_timer.start(
            TimerMode::SingleShot,
            Duration::from_millis(150),
            move || {
                if let Some(ui) = weak.upgrade() {
                    ui.set_intro(false);
                }
            },
        );
    }

    // Screensaver idle check
    let saver_check = Timer::default();
    {
        let app = app.clone();
        let weak = ui.as_weak();
        saver_check.start(TimerMode::Repeated, Duration::from_secs(5), move || {
            if let Some(ui) = weak.upgrade() {
                let due = app.borrow().saver_due() && ui.get_launching().is_empty();
                if due {
                    app.borrow_mut().start_saver(&ui);
                }
            }
        });
    }

    // Temperature (hub-server asks Open-Meteo; refreshed every 30 min)
    if !demo_only {
        let weak = ui.as_weak();
        let base = base.clone();
        std::thread::Builder::new()
            .name("weather".into())
            .spawn(move || {
                loop {
                    let wait = match content::fetch_weather(&base) {
                        Ok(w) => {
                            let short = format!("{:.0}°", w.temp_c);
                            let long = format!("{:.0}° · {}", w.temp_c, w.label());
                            let _ = weak.upgrade_in_event_loop(move |ui| {
                                ui.set_weather(short.into());
                                ui.set_weather_long(long.into());
                            });
                            Duration::from_secs(30 * 60)
                        }
                        Err(e) => {
                            eprintln!("weather: {e}");
                            Duration::from_secs(5 * 60)
                        }
                    };
                    std::thread::sleep(wait);
                }
            })
            .expect("spawn weather thread");
    }

    // Clock
    let clock_timer = Timer::default();
    {
        let weak = ui.as_weak();
        let tick = move || {
            if let Some(ui) = weak.upgrade() {
                ui.set_clock(chrono::Local::now().format("%H:%M").to_string().into());
            }
        };
        tick();
        clock_timer.start(TimerMode::Repeated, std::time::Duration::from_secs(1), tick);
    }

    ui.run()
}
