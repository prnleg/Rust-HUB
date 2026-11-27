//! Tab/page model of the shell, plus demo content (`--demo`, or when hub-server is unreachable).

use slint::Color;

#[derive(Clone)]
pub struct Item {
    /// Stremio id (tt…) and type ("movie" / "series"); empty in demo data.
    pub id: String,
    pub kind: String,
    pub title: String,
    pub meta: String,
    pub synopsis: String,
    pub progress: f32,
    /// hub-server paths (`/img/poster/...`, `/img/hero/...`); None in demo data.
    pub poster: Option<String>,
    pub hero: Option<String>,
}

pub struct DemoRow {
    pub title: String,
    pub wide: bool,
    pub items: Vec<Item>,
}

/// Rows of one hub-server tab (Home / Movies / Series).
pub fn rows_from(tab: &hub_protocol::Tab) -> Vec<DemoRow> {
    tab.rows
        .iter()
        .filter(|r| !r.items.is_empty())
        .map(|r| DemoRow {
            title: r.title.clone(),
            wide: r.wide,
            items: r
                .items
                .iter()
                .map(|i| Item {
                    id: i.id.clone(),
                    kind: i.kind.clone(),
                    title: i.name.clone(),
                    meta: i.meta.clone(),
                    synopsis: i.description.clone(),
                    progress: i.progress,
                    poster: i.poster.clone(),
                    hero: i.hero.clone(),
                })
                .collect(),
        })
        .collect()
}

pub enum Page {
    Media(Vec<DemoRow>),
    Launcher {
        title: &'static str,
        text: &'static str,
        service: &'static str,
    },
    /// A row of buttons (Power menu).
    Menu {
        title: &'static str,
        items: Vec<(&'static str, PowerAction)>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PowerAction {
    RestartHub,
    Reboot,
    Shutdown,
}

pub struct Tab {
    pub name: &'static str,
    pub page: Page,
}

const SYN: &str = "Demo data: hub-server was not reachable (or --demo). Real titles, artwork and \
descriptions come from your Stremio add-ons through hub-server.";

fn demo_item(title: &str, meta: &str, progress: f32) -> Item {
    Item {
        id: String::new(),
        kind: "movie".into(),
        title: title.into(),
        meta: meta.into(),
        synopsis: SYN.into(),
        progress,
        poster: None,
        hero: None,
    }
}

fn items(names: &[(&'static str, &'static str)]) -> Vec<Item> {
    names
        .iter()
        .map(|&(title, meta)| demo_item(title, meta, 0.0))
        .collect()
}

fn continue_watching() -> Vec<Item> {
    [
        ("Severance · S2 E5", "Series · 2025 · 52 min left", 0.35),
        ("The Bear · S3 E2", "Series · 2024 · 18 min left", 0.6),
        ("Dune: Part Two", "Movie · 2024 · 1 h 10 min left", 0.42),
        ("Shogun · S1 E7", "Series · 2024 · 40 min left", 0.15),
        ("Arcane · S2 E1", "Series · 2024 · 5 min left", 0.9),
    ]
    .into_iter()
    .map(|(title, meta, progress)| demo_item(title, meta, progress))
    .collect()
}

fn movies() -> Vec<Item> {
    items(&[
        ("Dune: Part Two", "Movie · 2024 · 2 h 46 min · 8.5"),
        ("Oppenheimer", "Movie · 2023 · 3 h · 8.3"),
        ("Interstellar", "Movie · 2014 · 2 h 49 min · 8.7"),
        ("Blade Runner 2049", "Movie · 2017 · 2 h 44 min · 8.0"),
        ("Arrival", "Movie · 2016 · 1 h 56 min · 7.9"),
        ("Mad Max: Fury Road", "Movie · 2015 · 2 h · 8.1"),
        ("Parasite", "Movie · 2019 · 2 h 12 min · 8.5"),
        ("The Matrix", "Movie · 1999 · 2 h 16 min · 8.7"),
        ("Inception", "Movie · 2010 · 2 h 28 min · 8.8"),
        ("Spirited Away", "Movie · 2001 · 2 h 5 min · 8.6"),
        ("Whiplash", "Movie · 2014 · 1 h 46 min · 8.5"),
        ("Her", "Movie · 2013 · 2 h 6 min · 8.0"),
    ])
}

fn series() -> Vec<Item> {
    items(&[
        ("Severance", "Series · 2022– · 2 seasons · 8.7"),
        ("The Bear", "Series · 2022– · 3 seasons · 8.5"),
        ("Shogun", "Series · 2024– · 1 season · 8.6"),
        ("Arcane", "Series · 2021–2024 · 2 seasons · 9.0"),
        ("Dark", "Series · 2017–2020 · 3 seasons · 8.7"),
        ("Breaking Bad", "Series · 2008–2013 · 5 seasons · 9.5"),
        ("Chernobyl", "Series · 2019 · 1 season · 9.3"),
        ("Fallout", "Series · 2024– · 1 season · 8.3"),
        ("Andor", "Series · 2022–2025 · 2 seasons · 8.5"),
        ("True Detective", "Series · 2014– · 4 seasons · 8.9"),
    ])
}

pub fn tabs() -> Vec<Tab> {
    vec![
        Tab {
            name: "Home",
            page: Page::Media(vec![
                DemoRow {
                    title: "Continue watching".into(),
                    wide: true,
                    items: continue_watching(),
                },
                DemoRow {
                    title: "Popular movies".into(),
                    wide: false,
                    items: movies(),
                },
                DemoRow {
                    title: "Popular series".into(),
                    wide: false,
                    items: series(),
                },
            ]),
        },
        Tab {
            name: "Movies",
            page: Page::Media(vec![
                DemoRow {
                    title: "Popular".into(),
                    wide: false,
                    items: movies(),
                },
                DemoRow {
                    title: "Top rated".into(),
                    wide: false,
                    items: movies().into_iter().rev().collect(),
                },
            ]),
        },
        Tab {
            name: "Series",
            page: Page::Media(vec![
                DemoRow {
                    title: "Popular".into(),
                    wide: false,
                    items: series(),
                },
                DemoRow {
                    title: "Top rated".into(),
                    wide: false,
                    items: series().into_iter().rev().collect(),
                },
            ]),
        },
        Tab {
            name: "Games",
            page: Page::Launcher {
                title: "Games",
                text: "Stream games from the PC with Moonlight. Unlock the PC first.",
                service: "moonlight.service",
            },
        },
        Tab {
            name: "AirPlay",
            page: Page::Launcher {
                title: "AirPlay",
                text: "Mirror your iPhone or Mac to \"Sala TV\".",
                service: "uxplay.service",
            },
        },
        Tab {
            name: "Settings",
            page: Page::Launcher {
                title: "Settings",
                text: "Languages, server, controller (phase 4).",
                service: "",
            },
        },
        Tab {
            name: "Power",
            page: Page::Menu {
                title: "Power",
                items: vec![
                    ("Restart Rust-HUB", PowerAction::RestartHub),
                    ("Restart the Pi", PowerAction::Reboot),
                    ("Shut down", PowerAction::Shutdown),
                ],
            },
        },
    ]
}

/// Stable pseudo-random gradient per title, standing in for artwork.
pub fn colors(title: &str) -> (Color, Color) {
    let mut h: u32 = 2166136261;
    for b in title.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    let hue = (h % 360) as f32;
    (hsl(hue, 0.55, 0.42), hsl((hue + 40.0) % 360.0, 0.6, 0.22))
}

fn hsl(h: f32, s: f32, l: f32) -> Color {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h / 60.0) % 2.0 - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match h as u32 / 60 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let u = |v: f32| ((v + m) * 255.0).round() as u8;
    Color::from_rgb_u8(u(r), u(g), u(b))
}
