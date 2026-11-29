//! TV tab: big groups first (a row of tiles: Open TV, News, Sports, Cooking, ...), A opens a
//! group with its lists inside, B goes back to the tiles. Channels play at once (YouTube path).

use slint::ComponentHandle;

use crate::{App, AppWindow, demo};

impl App {
    fn tv_tab(&self) -> Option<usize> {
        self.tabs.iter().position(|t| t.name == "TV")
    }

    /// Rows of the TV page for the current level.
    fn tv_rows(&self) -> Vec<demo::DemoRow> {
        let Some(g) = &self.tv_guide else {
            return Vec::new();
        };
        let tab = match self.tv_group.and_then(|i| g.groups.get(i)) {
            // Inside a group: its lists; the first says which group this is.
            Some(group) => {
                let mut rows = group.rows.clone();
                if let Some(first) = rows.first_mut()
                    && first.title != group.name
                {
                    first.title = format!("{} · {}", group.name, first.title);
                }
                hub_protocol::Tab {
                    name: "TV".into(),
                    rows,
                }
            }
            None => {
                let tiles = hub_protocol::Row {
                    title: "Categories".into(),
                    wide: true,
                    items: g
                        .groups
                        .iter()
                        .enumerate()
                        .map(|(i, gr)| hub_protocol::Item {
                            id: format!("tvgroup-{i}"),
                            kind: "tvgroup".into(),
                            name: gr.name.clone(),
                            meta: format!("{} channels", gr.channels),
                            poster: gr.image.clone(),
                            ..Default::default()
                        })
                        .collect(),
                };
                let mut rows = vec![tiles];
                if !g.favorites.items.is_empty() {
                    rows.push(g.favorites.clone());
                }
                if !g.recent.items.is_empty() {
                    rows.push(g.recent.clone());
                }
                hub_protocol::Tab {
                    name: "TV".into(),
                    rows,
                }
            }
        };
        demo::rows_from(&tab)
    }

    /// Show the TV page again (new data or another level), focus at (row, col) if on screen.
    fn tv_refresh(&mut self, ui: &AppWindow, focus: Option<(usize, usize)>) {
        let Some(t) = self.tv_tab() else { return };
        self.tabs[t].page = demo::Page::Media(self.tv_rows());
        self.rebuild_page(t);
        if self.nav.tab != t {
            return;
        }
        let lens = crate::row_lens(&self.tabs[t]);
        let (row, cols) = match focus {
            Some((r, c)) => {
                let mut cols = vec![0; lens.len()];
                if let Some(x) = cols.get_mut(r) {
                    *x = c;
                }
                (r, cols)
            }
            None => (self.nav.row, self.nav.cols.clone()),
        };
        let in_tabs = self.nav.in_tabs && focus.is_none();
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
        self.request_visible();
    }

    /// New guide from hub-server (every 5 min): same level, same focus.
    pub fn set_tv(&mut self, ui: &AppWindow, g: hub_protocol::TvGuide) {
        if self.tv_group.is_some_and(|i| i >= g.groups.len()) {
            self.tv_group = None;
        }
        self.tv_guide = Some(g);
        // Only once the TV tab is the current one (Home data may come later and restore it with
        // the rows already in place).
        let focus = if self.tv_tab() == Some(self.nav.tab) {
            self.tv_restore.take()
        } else {
            None
        };
        if focus.is_some() {
            self.nav.in_tabs = false;
        }
        self.tv_refresh(ui, focus);
    }

    /// A on a group tile.
    pub fn tv_open_group(&mut self, ui: &AppWindow, item: &demo::Item) {
        let Some(i) = item
            .id
            .strip_prefix("tvgroup-")
            .and_then(|n| n.parse::<usize>().ok())
        else {
            return;
        };
        self.tv_group = Some(i);
        self.tv_refresh(ui, Some((0, 0)));
    }

    /// B inside a group: back to the tiles, on the group it came from. true = handled.
    pub fn tv_back(&mut self, ui: &AppWindow) -> bool {
        if self.tv_tab() != Some(self.nav.tab) || self.nav.in_tabs {
            return false;
        }
        let Some(i) = self.tv_group.take() else {
            return false;
        };
        self.tv_refresh(ui, Some((0, i)));
        true
    }
}

impl App {
    /// For the player: the TV channels of the focused row and where `item` is in it.
    pub fn tv_zap_list(&self, item: &demo::Item) -> serde_json::Value {
        if item.kind != "tv" {
            return serde_json::Value::Null;
        }
        let demo::Page::Media(rows) = &self.tabs[self.nav.tab].page else {
            return serde_json::Value::Null;
        };
        let Some(row) = rows.get(self.nav.row) else {
            return serde_json::Value::Null;
        };
        let chans: Vec<&demo::Item> = row.items.iter().filter(|i| i.kind == "tv").collect();
        let Some(at) = chans.iter().position(|i| i.id == item.id) else {
            return serde_json::Value::Null;
        };
        serde_json::json!({
            "index": at + 1,
            "channels": chans.iter().map(|i| serde_json::json!({
                "id": i.id, "name": i.title, "meta": i.meta,
            })).collect::<Vec<_>>(),
        })
    }
}

impl App {
    /// Y on a TV channel card: add to / remove from Favorites (hub-server), then refresh.
    pub fn tv_toggle_favorite(&mut self, ui: &AppWindow, item: &demo::Item) {
        let Some(base) = self.base.clone() else {
            return;
        };
        let (id, name) = (item.id.clone(), item.title.clone());
        let weak = ui.as_weak();
        std::thread::spawn(move || {
            let msg =
                match crate::content::post_empty_json(&base, &format!("/api/tv/favorite/{id}")) {
                    Ok(v) if v["favorite"].as_bool() == Some(true) => {
                        format!("★ {name} added to Favorites")
                    }
                    Ok(_) => format!("{name} removed from Favorites"),
                    Err(e) => format!("Favorites: {e}"),
                };
            let tv = crate::content::fetch_tv(&base).ok();
            if let Ok(mut q) = crate::INBOX.lock() {
                q.push(crate::Msg::Toast(msg));
                if let Some(t) = tv {
                    q.push(crate::Msg::Tv(t));
                }
            }
            let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
        });
    }
}
