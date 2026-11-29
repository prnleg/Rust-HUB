//! Title page (details + seasons/episodes) and stream picker. Opens on A over a poster.
//!
//! Focus rows: 0 = buttons (Play / Choose stream), 1 = seasons, 2 = episodes (series only).
//! Network calls run on short-lived threads; results come back through `crate::INBOX`.

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use crate::nav::Action;
use crate::{App, AppWindow, EpisodeCard, Msg, StreamLine, content, demo};

/// Written before the player starts; read (and deleted) when Rust-HUB starts again.
pub const RETURN_FILE: &str = "/tmp/hub-return.json";
/// Written by hub.lua when no source could start; shown as a toast on the title page.
pub const PLAY_ERROR_FILE: &str = "/tmp/hub-play-error";
/// Written by hub.lua when Up next should play (countdown ran out or A pressed).
pub const NEXT_FILE: &str = "/tmp/hub-next";

/// Read and delete the player's error message, if any.
pub fn take_play_error() -> Option<String> {
    let text = std::fs::read_to_string(PLAY_ERROR_FILE).ok()?;
    let _ = std::fs::remove_file(PLAY_ERROR_FILE);
    let text = text.trim().to_string();
    (!text.is_empty()).then_some(text)
}

/// Saved place to return to: home focus (tab, row, col), the item and the title-page focus.
pub struct Return {
    pub tab: usize,
    pub row: usize,
    pub col: usize,
    /// Title page to reopen (None for YouTube, which has none).
    pub item: Option<demo::Item>,
    pub focus: (usize, usize, usize),
    /// Search text to run again (played from the Search tab).
    pub search: Option<String>,
    /// Up next: (season index, episode index) of the following episode, when the player asked
    /// for it (NEXT_FILE present).
    pub next: Option<(usize, usize)>,
    /// TV tab: the group that was open.
    pub tv_group: Option<usize>,
    /// Games tab: the console page that was open.
    pub games_console: Option<String>,
}

/// Read and delete the return file (ignored if older than 12 h).
pub fn take_return() -> Option<Return> {
    let meta = std::fs::metadata(RETURN_FILE).ok()?;
    let fresh = meta.modified().ok()?.elapsed().ok()? < std::time::Duration::from_secs(12 * 3600);
    let text = std::fs::read_to_string(RETURN_FILE).ok()?;
    let _ = std::fs::remove_file(RETURN_FILE);
    if !fresh {
        return None;
    }
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    let n = |k: &str| v.get(k).and_then(|x| x.as_u64()).unwrap_or(0) as usize;
    let search = v.get("search").and_then(|x| x.as_str()).map(str::to_string);
    let wants_next = std::fs::remove_file(NEXT_FILE).is_ok();
    let next = v.get("next").filter(|_| wants_next).and_then(|x| {
        Some((
            x.get("season")?.as_u64()? as usize,
            x.get("ep")?.as_u64()? as usize,
        ))
    });
    let item = v.get("item").filter(|i| i.is_object()).map(|it| {
        let st = |k: &str| it.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let opt = |k: &str| it.get(k).and_then(|x| x.as_str()).map(str::to_string);
        demo::Item {
            id: st("id"),
            kind: st("kind"),
            title: st("title"),
            meta: st("meta"),
            synopsis: st("synopsis"),
            progress: 0.0,
            poster: opt("poster"),
            hero: opt("hero"),
        }
    });
    Some(Return {
        tab: n("tab"),
        row: n("row"),
        col: n("col"),
        item,
        focus: (n("season"), n("ep"), n("drow")),
        search,
        next,
        tv_group: v
            .get("tv_group")
            .and_then(|x| x.as_u64())
            .map(|x| x as usize),
        games_console: v
            .get("games_console")
            .and_then(|x| x.as_str())
            .map(str::to_string),
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Btn {
    Play,
    Choose,
    MyList,
    Trailer,
    Similar,
}

pub struct Details {
    /// The home card that opened this page (saved for the return from the player).
    pub item: demo::Item,
    /// Focus to restore once meta arrives: (season index, episode index, row).
    pending_focus: Option<(usize, usize, usize)>,
    /// Up next: play the focused episode as soon as meta (and then streams) arrive.
    pub autoplay: bool,
    pub kind: String,
    pub id: String,
    pub name: String,
    pub meta: Option<hub_protocol::Meta>,
    row: usize,
    cols: [usize; 3],
    season: usize,
    /// What Play / Choose stream acts on: (stream id, label like "S1 E3", episode title)
    target: (String, String, String),
    /// Streams for `target.0`, once loaded.
    streams: Option<(String, hub_protocol::Streams)>,
    loading_streams: Option<String>,
    picker: bool,
    /// Focused row in the picker (index into the current audio group).
    pick: usize,
    /// Audio groups of `streams`: ("Portuguese (3)", option indices); [0] = all.
    groups: Vec<(String, Vec<usize>)>,
    /// Shown group (LB / RB).
    filter: usize,
    play_when_ready: bool,
    /// From the watch history (Resume button).
    resume: Option<hub_protocol::Resume>,
}

fn mmss(s: f64) -> String {
    let s = s.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s % 3600 / 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

impl Details {
    /// Seconds to start at, if the current target was started before.
    fn start_at(&self) -> f64 {
        self.resume
            .as_ref()
            .filter(|r| r.video_id == self.target.0)
            .map_or(0.0, |r| r.position)
    }
    fn is_series(&self) -> bool {
        self.meta.as_ref().is_some_and(|m| !m.seasons.is_empty())
    }
    fn episodes(&self) -> &[hub_protocol::Episode] {
        self.meta
            .as_ref()
            .and_then(|m| m.seasons.get(self.season))
            .map(|s| s.episodes.as_slice())
            .unwrap_or(&[])
    }
    /// Title-page focus for the return file: (season, episode, row).
    pub fn focus(&self) -> (usize, usize, usize) {
        (self.season, self.cols[2], self.row)
    }

    /// Buttons on the first row: Play, Choose stream, My list (signed in), Trailer (if any).
    pub fn buttons(&self) -> Vec<Btn> {
        let mut b = vec![Btn::Play, Btn::Choose];
        if self.meta.as_ref().is_some_and(|m| m.in_library.is_some()) {
            b.push(Btn::MyList);
        }
        if self.trailer().is_some() {
            b.push(Btn::Trailer);
        }
        if self.meta.as_ref().is_some_and(|m| !m.genres.is_empty()) {
            b.push(Btn::Similar);
        }
        b
    }

    fn trailer(&self) -> Option<&str> {
        self.meta.as_ref().and_then(|m| m.trailer.as_deref())
    }

    fn row_len(&self, row: usize) -> usize {
        match row {
            0 => self.buttons().len(),
            1 => self.meta.as_ref().map_or(0, |m| m.seasons.len()),
            _ => self.episodes().len(),
        }
    }
}

fn spawn_fetch(
    base: String,
    f: impl FnOnce(&str) -> Msg + Send + 'static,
    weak: slint::Weak<AppWindow>,
) {
    std::thread::spawn(move || {
        let msg = f(&base);
        if let Ok(mut q) = crate::INBOX.lock() {
            q.push(msg);
        }
        let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
    });
}

impl App {
    pub fn open_details(&mut self, ui: &AppWindow, item: &demo::Item) {
        self.open_details_at(ui, item, None);
    }

    pub fn open_details_at(
        &mut self,
        ui: &AppWindow,
        item: &demo::Item,
        focus: Option<(usize, usize, usize)>,
    ) {
        if item.id.is_empty() {
            self.show_toast(ui, "Demo item: no details".into());
            return;
        }
        ui.set_hero(crate::card(item, &self.imgs));
        self.show_hero(ui, item.hero.clone());
        let d = Details {
            item: item.clone(),
            pending_focus: focus,
            autoplay: false,
            kind: item.kind.clone(),
            id: item.id.clone(),
            name: item.title.clone(),
            meta: None,
            row: 0,
            cols: [0; 3],
            season: 0,
            target: (item.id.clone(), String::new(), String::new()),
            streams: None,
            loading_streams: None,
            picker: false,
            pick: 0,
            groups: Vec::new(),
            filter: 0,
            play_when_ready: false,
            resume: None,
        };
        ui.set_d_title(item.title.as_str().into());
        ui.set_d_meta(item.meta.as_str().into());
        ui.set_d_text(item.synopsis.as_str().into());
        ui.set_d_series(false);
        ui.set_d_seasons(ModelRc::default());
        ui.set_d_episodes(ModelRc::default());
        ui.set_p_open(false);
        ui.set_d_open(true);
        let (kind, id) = (d.kind.clone(), d.id.clone());
        self.details = Some(d);
        self.details_sync(ui);
        if let Some(base) = self.base.clone() {
            spawn_fetch(
                base,
                move |b| Msg::Meta(id.clone(), content::fetch_meta(b, &kind, &id)),
                ui.as_weak(),
            );
        }
    }

    pub fn close_details(&mut self, ui: &AppWindow) {
        self.details = None;
        ui.set_p_open(false);
        ui.set_d_open(false);
        // Back on the home page: restore its hero.
        self.sync(ui);
    }

    /// Push the details focus state to the UI.
    pub fn details_sync(&mut self, ui: &AppWindow) {
        let Some(d) = &self.details else { return };
        let at = d.start_at();
        let play = match (d.target.1.is_empty(), at > 0.0) {
            (true, false) => "Play".to_string(),
            (true, true) => format!("Resume · {}", mmss(at)),
            (false, false) => format!("Play {}", d.target.1),
            (false, true) => format!("Resume {} · {}", d.target.1, mmss(at)),
        };
        let in_list = d.meta.as_ref().and_then(|m| m.in_library) == Some(true);
        let buttons: Vec<SharedString> = d
            .buttons()
            .iter()
            .map(|b| match b {
                Btn::Play => play.clone().into(),
                Btn::Choose => "Choose stream".into(),
                Btn::MyList if in_list => "✓ My list".into(),
                Btn::MyList => "+ My list".into(),
                Btn::Trailer => "Trailer".into(),
                Btn::Similar => "More like this".into(),
            })
            .collect();
        ui.set_d_buttons(ModelRc::new(VecModel::from(buttons)));
        ui.set_d_row(d.row as i32);
        ui.set_d_col0(d.cols[0] as i32);
        ui.set_d_col1(d.cols[1] as i32);
        ui.set_d_col2(d.cols[2] as i32);
        ui.set_p_index(d.pick as i32);
        if d.picker {
            self.tracks_focus(ui);
        }
        // Text: the focused episode's overview on the episodes row, else the synopsis.
        if d.row == 2
            && let Some(e) = d.episodes().get(d.cols[2])
        {
            let t = if e.overview.is_empty() {
                e.title.clone()
            } else {
                e.overview.clone()
            };
            ui.set_d_text(t.into());
        } else if let Some(m) = &d.meta {
            ui.set_d_text(m.item.description.as_str().into());
        }
    }

    fn set_episodes_model(&self, ui: &AppWindow) {
        let Some(d) = &self.details else { return };
        let cards: Vec<EpisodeCard> = d
            .episodes()
            .iter()
            .map(|e| EpisodeCard {
                title: format!("E{} · {}", e.episode, e.title).into(),
                sub: e.released.as_str().into(),
            })
            .collect();
        ui.set_d_episodes(ModelRc::new(VecModel::from(cards)));
    }

    pub fn on_meta(&mut self, ui: &AppWindow, id: String, res: Result<hub_protocol::Meta, String>) {
        let Some(d) = self.details.as_mut().filter(|d| d.id == id) else {
            return;
        };
        let m = match res {
            Ok(m) => m,
            Err(e) => {
                eprintln!("meta: {e}");
                return;
            }
        };
        ui.set_d_meta(
            if m.genres.is_empty() {
                m.item.meta.clone()
            } else {
                format!("{} · {}", m.item.meta, m.genres.join(", "))
            }
            .into(),
        );
        if !m.seasons.is_empty() {
            let seasons: Vec<SharedString> = m
                .seasons
                .iter()
                .map(|s| format!("Season {}", s.number).into())
                .collect();
            ui.set_d_seasons(ModelRc::new(VecModel::from(seasons)));
            ui.set_d_series(true);
            if let Some(e) = m.seasons[0].episodes.first() {
                d.target = (
                    e.id.clone(),
                    format!("S{} E{}", e.season, e.episode),
                    e.title.clone(),
                );
            }
        }
        let resume = m.resume.clone();
        d.meta = Some(m);
        d.resume = resume.clone();
        // Started before: Play continues there (episode + season focus follow).
        if let Some(r) = resume.filter(|_| d.pending_focus.is_none()) {
            d.target = (r.video_id.clone(), r.label.clone(), r.episode_title.clone());
            if let Some(m) = &d.meta {
                for (si, sn) in m.seasons.iter().enumerate() {
                    if let Some(ei) = sn.episodes.iter().position(|e| e.id == r.video_id) {
                        d.season = si;
                        d.cols[1] = si;
                        d.cols[2] = ei;
                    }
                }
            }
        }
        // Coming back from the player: same season / episode / row as before.
        if let Some((season, ep, row)) = d.pending_focus.take()
            && d.is_series()
        {
            let ns = d.meta.as_ref().map_or(0, |m| m.seasons.len());
            d.season = season.min(ns.saturating_sub(1));
            d.cols[1] = d.season;
            d.cols[2] = ep.min(d.episodes().len().saturating_sub(1));
            d.row = row.min(2);
            if let Some(e) = d.episodes().get(d.cols[2]).cloned() {
                d.target = (
                    e.id.clone(),
                    format!("S{} E{}", e.season, e.episode),
                    e.title.clone(),
                );
            }
        }
        let autoplay = std::mem::take(&mut d.autoplay);
        if autoplay {
            d.play_when_ready = true;
        }
        self.set_episodes_model(ui);
        self.details_sync(ui);
        if autoplay {
            self.show_toast(ui, "Starting the next episode…".into());
            self.request_streams(ui);
        }
    }

    /// The episode after the one being played: ((season idx, episode idx), "S1 E4", title).
    fn next_episode(&self) -> Option<((usize, usize), String, String)> {
        let d = self.details.as_ref()?;
        let m = d.meta.as_ref()?;
        let flat: Vec<(usize, usize, &hub_protocol::Episode)> = m
            .seasons
            .iter()
            .enumerate()
            .flat_map(|(si, s)| {
                s.episodes
                    .iter()
                    .enumerate()
                    .map(move |(ei, e)| (si, ei, e))
            })
            .collect();
        let i = flat.iter().position(|(_, _, e)| e.id == d.target.0)?;
        let (si, ei, e) = flat.get(i + 1)?;
        Some((
            (*si, *ei),
            format!("S{} E{}", e.season, e.episode),
            e.title.clone(),
        ))
    }

    fn request_streams(&mut self, ui: &AppWindow) {
        let Some(d) = self.details.as_mut() else {
            return;
        };
        if d.streams.as_ref().is_some_and(|(id, _)| *id == d.target.0) {
            return;
        }
        if d.loading_streams.as_deref() == Some(d.target.0.as_str()) {
            return;
        }
        d.loading_streams = Some(d.target.0.clone());
        ui.set_p_status("Finding streams…".into());
        ui.set_p_items(ModelRc::default());
        let (kind, id) = (d.kind.clone(), d.target.0.clone());
        if let Some(base) = self.base.clone() {
            spawn_fetch(
                base,
                move |b| Msg::Streams(id.clone(), content::fetch_streams(b, &kind, &id)),
                ui.as_weak(),
            );
        }
    }

    pub fn on_streams(
        &mut self,
        ui: &AppWindow,
        id: String,
        res: Result<hub_protocol::Streams, String>,
    ) {
        let Some(d) = self.details.as_mut().filter(|d| d.target.0 == id) else {
            return;
        };
        d.loading_streams = None;
        let st = match res {
            Ok(s) => s,
            Err(e) => {
                ui.set_p_status(format!("Couldn't load streams ({e})").into());
                d.play_when_ready = false;
                return;
            }
        };
        ui.set_p_status(if st.options.is_empty() {
            "No streams found".into()
        } else {
            SharedString::new()
        });
        // Settings → Best stream quality 720p: first direct 720p (or lower) source with seeders.
        let mut st = st;
        if self.prefs.max_quality == 720
            && let Some(i) = st.options.iter().position(|o| {
                o.direct
                    && !o.transcode
                    && o.seeders >= 5
                    && !matches!(o.quality.as_str(), "1080p" | "4K" | "2160p")
            })
        {
            st.best = Some(i);
        }
        // Settings → Audio: Portuguese: Play picks the best Portuguese-audio stream when there's
        // one that can start (direct, a few seeders, within the quality setting).
        if self.prefs.audio_lang == "por"
            && let Some(i) = best_portuguese(&st.options, self.prefs.max_quality)
        {
            st.best = Some(i);
        }
        let d = self.details.as_mut().expect("checked above");
        d.groups = audio_groups(&st.options);
        d.filter = 0;
        d.pick = st.best.unwrap_or(0);
        let best = st.best;
        d.streams = Some((id, st));
        self.picker_model(ui);
        let Some(d) = self.details.as_mut() else {
            return;
        };
        if std::mem::take(&mut d.play_when_ready) {
            match best {
                Some(i) => self.play_option(ui, i),
                None => {
                    // Nothing playable automatically: show the list.
                    if let Some(d) = self.details.as_mut() {
                        d.picker = true;
                    }
                    ui.set_p_open(true);
                }
            }
        }
        self.details_sync(ui);
    }

    /// Write the play request and hand the screen to hub-player.
    fn play_option(&mut self, ui: &AppWindow, i: usize) {
        let Some(d) = &self.details else { return };
        let Some((_, st)) = &d.streams else { return };
        let Some(o) = st.options.get(i) else { return };
        let title = if d.target.1.is_empty() {
            d.name.clone()
        } else {
            format!("{} · {} · {}", d.name, d.target.1, d.target.2)
        };
        // Backups: the next best direct sources. Seeder counts from add-ons are often stale, so
        // hub.lua switches to these when this one doesn't start in time (same start time).
        let backups: Vec<_> = if o.transcode {
            Vec::new()
        } else {
            st.options
                .iter()
                .enumerate()
                // Same audio as the chosen one: a Portuguese pick never falls back to English.
                .filter(|(j, b)| *j != i && b.direct && !b.transcode && b.url != o.url)
                .filter(|(_, b)| same_audio(o, b))
                .take(2)
                .map(|(_, b)| serde_json::json!({"url": b.url, "label": format!("{} · {}", b.source, b.size)}))
                .collect()
        };
        // Up next (Settings → Play next episode): the player shows a countdown at the end.
        let next = if self.prefs.auto_next {
            self.next_episode()
        } else {
            None
        };
        let Some(d) = &self.details else { return };
        let Some((_, st)) = &d.streams else { return };
        let Some(o) = st.options.get(i) else { return };
        let it = &d.item;
        let req = serde_json::json!({
            "url": o.url,
            "backups": backups,
            "next": next.as_ref().map(|(_, label, title)| serde_json::json!({"label": label, "title": title})),
            "transcode": o.transcode,
            "start": d.start_at(),
            // For progress reports (Continue watching / Resume)
            "server": self.base.clone().unwrap_or_default(),
            "progress": {
                "kind": d.kind, "id": d.id, "video_id": d.target.0, "name": d.name,
                "label": d.target.1, "episode_title": d.target.2,
                "poster": it.poster, "hero": it.hero,
            },
            "title": title,
            "prefs": self.prefs.player(),
            "theme": crate::skin::player_colors(&self.skin),
            "subs": st.subtitles.iter().map(|s| serde_json::json!({"lang": s.lang, "url": s.url})).collect::<Vec<_>>(),
        });
        let _ = std::fs::remove_file(PLAY_ERROR_FILE);
        let _ = std::fs::remove_file(NEXT_FILE);
        if let Err(e) = std::fs::write("/tmp/hub-play.json", req.to_string()) {
            self.show_toast(ui, format!("Can't start the player: {e}"));
            return;
        }
        // Where to come back to after the player (read once by the next Rust-HUB start).
        let it = &d.item;
        let ret = serde_json::json!({
            "tab": self.nav.tab, "row": self.nav.row,
            "col": self.nav.cols.get(self.nav.row).copied().unwrap_or(0),
            "season": d.season, "ep": d.cols[2], "drow": d.row,
            "next": next.as_ref().map(|((si, ei), _, _)| serde_json::json!({"season": si, "ep": ei})),
            "item": {"id": it.id, "kind": it.kind, "title": it.title, "meta": it.meta,
                     "synopsis": it.synopsis, "poster": it.poster, "hero": it.hero},
        });
        let _ = std::fs::write(RETURN_FILE, ret.to_string());
        let label = d.name.clone();
        self.launch(ui, "hub-player.service", &label);
    }

    /// Snapshot mode: do the pending network calls synchronously.
    pub fn details_load_sync(&mut self, ui: &AppWindow, base: &str) {
        let Some(d) = &self.details else { return };
        if d.meta.is_none() {
            let (k, id) = (d.kind.clone(), d.id.clone());
            let r = content::fetch_meta(base, &k, &id);
            self.on_meta(ui, id, r);
        }
        let Some(d) = &self.details else { return };
        if let Some(id) = d.loading_streams.clone() {
            let k = d.kind.clone();
            let r = content::fetch_streams(base, &k, &id);
            self.on_streams(ui, id, r);
        }
    }

    /// Controller/keyboard input while the title page is open.
    pub fn details_action(&mut self, ui: &AppWindow, action: Action) {
        let Some(d) = self.details.as_mut() else {
            return;
        };
        if d.picker {
            let shown = d
                .groups
                .get(d.filter)
                .map(|g| g.1.clone())
                .unwrap_or_default();
            let n = shown.len();
            match action {
                Action::Up if d.pick > 0 => d.pick -= 1,
                Action::Down if d.pick + 1 < n => d.pick += 1,
                Action::Select if n > 0 => {
                    let i = shown[d.pick.min(n - 1)];
                    self.play_option(ui, i);
                    return;
                }
                Action::PrevTab | Action::NextTab if d.groups.len() > 1 => {
                    let g = d.groups.len();
                    d.filter = if action == Action::NextTab {
                        (d.filter + 1) % g
                    } else {
                        (d.filter + g - 1) % g
                    };
                    d.pick = 0;
                    self.picker_model(ui);
                }
                Action::Back | Action::Left => {
                    d.picker = false;
                    ui.set_p_open(false);
                }
                Action::Home => {
                    self.close_details(ui);
                    return;
                }
                _ => {}
            }
            self.details_sync(ui);
            return;
        }
        let rows: &[usize] = if d.is_series() { &[0, 1, 2] } else { &[0] };
        match action {
            Action::Up => {
                if let Some(i) = rows.iter().position(|r| *r == d.row).filter(|i| *i > 0) {
                    d.row = rows[i - 1];
                }
            }
            Action::Down => {
                if let Some(i) = rows
                    .iter()
                    .position(|r| *r == d.row)
                    .filter(|i| i + 1 < rows.len())
                {
                    d.row = rows[i + 1];
                }
            }
            Action::Left | Action::Right => {
                let len = d.row_len(d.row);
                let c = &mut d.cols[d.row];
                if action == Action::Left && *c > 0 {
                    *c -= 1;
                } else if action == Action::Right && *c + 1 < len {
                    *c += 1;
                } else {
                    return;
                }
                if d.row == 1 {
                    d.season = d.cols[1];
                    d.cols[2] = 0;
                    self.set_episodes_model(ui);
                }
                let Some(d) = self.details.as_mut() else {
                    return;
                };
                if d.row >= 1
                    && let Some(e) = d.episodes().get(d.cols[2]).cloned()
                {
                    d.target = (
                        e.id.clone(),
                        format!("S{} E{}", e.season, e.episode),
                        e.title.clone(),
                    );
                }
            }
            Action::Select => match (d.row, d.buttons().get(d.cols[0]).copied()) {
                (0, Some(Btn::Play)) | (2, _) => {
                    // Play the best stream (load the list first if needed).
                    d.play_when_ready = true;
                    let ready = d.streams.as_ref().is_some_and(|(id, _)| *id == d.target.0);
                    if ready {
                        d.play_when_ready = false;
                        let best = d.streams.as_ref().and_then(|(_, s)| s.best).unwrap_or(0);
                        self.play_option(ui, best);
                        return;
                    }
                    self.show_toast(ui, "Finding the best stream…".into());
                    self.request_streams(ui);
                }
                (0, Some(Btn::Trailer)) => {
                    // Trailer: played like a YouTube video; back to this title page after.
                    if let Some(id) = d.trailer().map(str::to_string) {
                        let item = crate::demo::Item {
                            id,
                            kind: "youtube".into(),
                            title: format!("{} · Trailer", d.name),
                            ..Default::default()
                        };
                        self.play_youtube(ui, &item);
                    }
                    return;
                }
                (0, Some(Btn::Similar)) => {
                    let genres = d
                        .meta
                        .as_ref()
                        .map(|m| m.genres.join(","))
                        .unwrap_or_default();
                    let (kind, id, name) = (d.kind.clone(), d.id.clone(), d.name.clone());
                    let Some(base) = self.base.clone() else {
                        return;
                    };
                    self.show_toast(ui, "Finding similar titles…".into());
                    let weak = ui.as_weak();
                    std::thread::spawn(move || {
                        let r = content::fetch_similar(&base, &kind, &id, &genres);
                        if let Ok(mut q) = crate::INBOX.lock() {
                            q.push(Msg::Similar(name, r));
                        }
                        let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
                    });
                    return;
                }
                (0, Some(Btn::MyList)) => {
                    let add = d.meta.as_ref().and_then(|m| m.in_library) != Some(true);
                    self.toggle_my_list(ui, add);
                    return;
                }
                (0, _) => {
                    d.picker = true;
                    ui.set_p_open(true);
                    self.request_streams(ui);
                }
                (1, _) => d.row = 2,
                _ => {}
            },
            Action::Back | Action::Home => {
                self.close_details(ui);
                return;
            }
            _ => {}
        }
        self.details_sync(ui);
    }
}

impl App {
    /// "+ My list" / "✓ My list": add to / remove from the Stremio library (via hub-server).
    fn toggle_my_list(&mut self, ui: &AppWindow, add: bool) {
        let (Some(base), Some(d)) = (self.base.clone(), self.details.as_ref()) else {
            return;
        };
        let body = serde_json::json!({
            "kind": d.kind, "id": d.id, "name": d.name,
            "poster": d.item.poster.clone().unwrap_or_default(), "add": add,
        })
        .to_string();
        let id = d.id.clone();
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let r = content::post_json(&base, "/api/library", &body);
            if let Ok(mut q) = crate::INBOX.lock() {
                q.push(Msg::MyList(id, add, r));
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
        });
    }

    pub fn on_my_list(&mut self, ui: &AppWindow, id: String, add: bool, r: Result<(), String>) {
        match r {
            Ok(()) => {
                if let Some(m) = self
                    .details
                    .as_mut()
                    .filter(|d| d.id == id)
                    .and_then(|d| d.meta.as_mut())
                {
                    m.in_library = Some(add);
                }
                self.show_toast(
                    ui,
                    if add {
                        "Added to My list"
                    } else {
                        "Removed from My list"
                    }
                    .into(),
                );
                self.details_sync(ui);
                self.reload_home(ui);
            }
            Err(e) => self.show_toast(ui, format!("My list: {e}")),
        }
    }
}

/// Stream picker: audio / subtitle tracks of the focused stream (hub-server `/api/tracks`).
impl App {
    fn focused_stream_url(&self) -> Option<String> {
        let d = self.details.as_ref().filter(|d| d.picker)?;
        let (_, st) = d.streams.as_ref()?;
        let i = *d.groups.get(d.filter)?.1.get(d.pick)?;
        st.options.get(i).map(|o| o.url.clone())
    }

    /// Focus moved in the picker: show what's known, probe after ~1 s on the same stream.
    pub(crate) fn tracks_focus(&self, ui: &AppWindow) {
        let Some(url) = self.focused_stream_url() else {
            ui.set_p_tracks(SharedString::new());
            return;
        };
        if let Some(t) = self.tracks.get(&url) {
            ui.set_p_tracks(
                if t.is_empty() {
                    "Checking audio tracks…"
                } else {
                    t
                }
                .into(),
            );
            return;
        }
        ui.set_p_tracks(SharedString::new());
        let weak = ui.as_weak();
        self.tracks_timer.start(
            slint::TimerMode::SingleShot,
            std::time::Duration::from_millis(900),
            move || {
                if let Ok(mut q) = crate::INBOX.lock() {
                    q.push(Msg::TracksDue(url.clone()));
                }
                if let Some(ui) = weak.upgrade() {
                    ui.invoke_inbox();
                }
            },
        );
    }

    pub fn on_tracks_due(&mut self, ui: &AppWindow, url: String) {
        if self.focused_stream_url().as_deref() != Some(&url) || self.tracks.contains_key(&url) {
            return;
        }
        let Some(base) = self.base.clone() else {
            return;
        };
        self.tracks.insert(url.clone(), String::new());
        ui.set_p_tracks("Checking audio tracks…".into());
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let r = content::fetch_tracks(&base, &url);
            if let Ok(mut q) = crate::INBOX.lock() {
                q.push(Msg::Tracks(url, r));
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
        });
    }

    pub fn on_tracks(&mut self, ui: &AppWindow, url: String, r: Result<String, String>) {
        let label = r.unwrap_or_else(|e| {
            eprintln!("tracks: {e}");
            "Audio tracks: couldn't check this one".into()
        });
        self.tracks.insert(url, label);
        self.tracks_focus(ui);
    }
}

/// Audio languages of a stream from its tags ("Dual audio · EN · PT-BR" -> ["EN", "PT"]).
fn audio_codes(o: &hub_protocol::StreamOption) -> Vec<String> {
    let mut v: Vec<String> = o
        .languages
        .split(" · ")
        .map(str::trim)
        .filter(|l| !l.is_empty() && *l != "Dual audio")
        .map(|l| {
            if l.starts_with("PT") {
                "PT".into()
            } else {
                l.to_string()
            }
        })
        .collect();
    v.dedup();
    v
}

/// Backups must have the same non-English audio (or, for an untagged / English pick, none).
fn same_audio(a: &hub_protocol::StreamOption, b: &hub_protocol::StreamOption) -> bool {
    let key = |o| {
        let mut v: Vec<String> = audio_codes(o).into_iter().filter(|c| c != "EN").collect();
        v.sort();
        v
    };
    let (ka, kb) = (key(a), key(b));
    if ka.is_empty() {
        kb.is_empty()
    } else {
        ka.iter().all(|c| kb.contains(c))
    }
}

/// Index of the Portuguese-audio stream Play should use: direct, ≥ 3 seeders (or a web link),
/// not above the quality setting; most seeders wins, higher quality breaks ties.
fn best_portuguese(options: &[hub_protocol::StreamOption], max_quality: u32) -> Option<usize> {
    let rank = |q: &str| match q {
        "4K" | "2160p" => 4,
        "1080p" => 3,
        "720p" => 2,
        _ => 1,
    };
    let cap = if max_quality == 720 { 2 } else { 3 };
    options
        .iter()
        .enumerate()
        .filter(|(_, o)| audio_codes(o).iter().any(|c| c == "PT"))
        .filter(|(_, o)| o.direct && !o.transcode && rank(&o.quality) <= cap)
        // Web links (no torrent) report 0 seeders but start fine.
        .filter(|(_, o)| {
            o.seeders >= 3 || !o.url.contains(":11470/") && !o.url.contains("/engine/")
        })
        .max_by_key(|(_, o)| (o.seeders.min(50), rank(&o.quality)))
        .map(|(i, _)| i)
}

fn language_name(code: &str) -> &str {
    match code {
        "PT" => "Portuguese",
        "EN" => "English",
        "ES" | "MX" => "Spanish",
        "FR" => "French",
        "IT" => "Italian",
        "DE" => "German",
        "RU" => "Russian",
        "JP" => "Japanese",
        "KR" => "Korean",
        "IN" => "Hindi",
        "PL" => "Polish",
        other => other,
    }
}

/// Picker groups: All, Portuguese first (the house language), then by count. Untagged
/// releases are counted as English (the original audio of most catalog titles).
fn audio_groups(options: &[hub_protocol::StreamOption]) -> Vec<(String, Vec<usize>)> {
    let mut by: Vec<(String, Vec<usize>)> = Vec::new();
    for (i, o) in options.iter().enumerate() {
        let mut codes = audio_codes(o);
        if codes.is_empty() {
            codes.push("EN".into());
        }
        for c in codes {
            match by.iter_mut().find(|(k, _)| *k == c) {
                Some((_, v)) => v.push(i),
                None => by.push((c, vec![i])),
            }
        }
    }
    by.sort_by_key(|(c, v)| (c != "PT", std::cmp::Reverse(v.len())));
    let mut out = vec![(
        format!("All ({})", options.len()),
        (0..options.len()).collect(),
    )];
    if by.len() > 1 || by.first().is_some_and(|(c, _)| c != "EN") {
        out.extend(
            by.into_iter()
                .map(|(c, v)| (format!("{} ({})", language_name(&c), v.len()), v)),
        );
    }
    out
}

fn stream_line(o: &hub_protocol::StreamOption) -> StreamLine {
    let mut info = vec![o.size.clone()];
    if o.seeders > 0 {
        info.push(format!("{} seeders", o.seeders));
    }
    if !o.languages.is_empty() {
        info.push(o.languages.clone());
    }
    info.push(o.source.clone());
    StreamLine {
        quality: o.quality.as_str().into(),
        codec: if o.direct {
            "Direct".into()
        } else {
            format!("{} · converts", o.codec).into()
        },
        direct: o.direct,
        info: info
            .into_iter()
            .filter(|x| !x.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
            .into(),
        title: o.title.as_str().into(),
    }
}

impl Details {
    pub fn picker_open(&self) -> bool {
        self.picker
    }
}

impl App {
    /// Picker rows for the shown audio group + the group chips.
    fn picker_model(&self, ui: &AppWindow) {
        let Some(d) = &self.details else { return };
        let Some((_, st)) = &d.streams else { return };
        let shown = d
            .groups
            .get(d.filter)
            .map(|g| g.1.as_slice())
            .unwrap_or(&[]);
        let lines: Vec<StreamLine> = shown
            .iter()
            .filter_map(|i| st.options.get(*i))
            .map(stream_line)
            .collect();
        ui.set_p_items(ModelRc::new(VecModel::from(lines)));
        let chips: Vec<SharedString> = if d.groups.len() > 1 {
            d.groups.iter().map(|g| g.0.as_str().into()).collect()
        } else {
            Vec::new()
        };
        ui.set_p_filters(ModelRc::new(VecModel::from(chips)));
        ui.set_p_filter(d.filter as i32);
    }
}

#[cfg(test)]
mod audio_tests {
    use super::*;

    fn opt(langs: &str) -> hub_protocol::StreamOption {
        hub_protocol::StreamOption {
            languages: langs.into(),
            ..Default::default()
        }
    }

    #[test]
    fn groups_put_portuguese_first() {
        let o = [
            opt("EN · RU"),
            opt(""),
            opt("Dual audio · EN · PT"),
            opt("PT-BR"),
        ];
        let g = audio_groups(&o);
        assert_eq!(g[0].0, "All (4)");
        assert_eq!(g[1], ("Portuguese (2)".to_string(), vec![2, 3]));
        assert_eq!(g[2], ("English (3)".to_string(), vec![0, 1, 2]));
        assert_eq!(g[3].0, "Russian (1)");
    }

    #[test]
    fn backups_keep_the_language() {
        assert!(same_audio(&opt("Dual audio · EN · PT"), &opt("PT-BR")));
        assert!(!same_audio(&opt("Dual audio · EN · PT"), &opt("EN · RU")));
        assert!(same_audio(&opt(""), &opt("EN")));
        assert!(!same_audio(&opt(""), &opt("PT")));
    }

    #[test]
    fn play_prefers_portuguese() {
        let mut a = opt("EN");
        a.seeders = 90;
        a.direct = true;
        a.quality = "1080p".into();
        a.url = "http://s:11470/a/0".into();
        let mut b = opt("Dual audio · EN · PT");
        b.seeders = 12;
        b.direct = true;
        b.quality = "1080p".into();
        b.url = "http://s:11470/b/0".into();
        let mut c = opt("PT-BR");
        c.seeders = 1;
        c.direct = true;
        c.quality = "1080p".into();
        c.url = "http://s:11470/c/0".into();
        assert_eq!(best_portuguese(&[a.clone(), b, c.clone()], 1080), Some(1));
        assert_eq!(best_portuguese(&[a, c], 1080), None); // 1 seeder: keep the normal pick
    }

    #[test]
    fn untagged_only_has_no_groups() {
        assert_eq!(audio_groups(&[opt(""), opt("EN")]).len(), 1);
    }
}
