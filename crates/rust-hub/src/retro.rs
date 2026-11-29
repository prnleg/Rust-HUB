//! Retro games on the Games tab: one row per system with games in `games.roms_dir/<folder>`.
//! A starts RetroArch (retroarch.service, `hub-retro`) with an emulator core picked to run full
//! speed on a Raspberry Pi 3. Box art: libretro-thumbnails (by the file name, No-Intro style)
//! through hub-server's image cache.

use std::path::{Path, PathBuf};

use crate::{App, AppWindow, demo};

/// Read by hub-retro (then deleted): core name, then the game file.
const GAME_FILE: &str = "/tmp/hub-retro-game";

pub struct System {
    /// Folder inside roms_dir.
    pub dir: &'static str,
    pub name: &'static str,
    /// libretro core (file `<core>_libretro.so` in /var/lib/rust-hub/cores).
    pub core: &'static str,
    pub exts: &'static [&'static str],
    /// libretro-thumbnails repository.
    pub thumbs: &'static str,
}

pub const SYSTEMS: [System; 10] = [
    System {
        dir: "snes",
        name: "Super Nintendo",
        core: "snes9x2010",
        exts: &["sfc", "smc", "zip"],
        thumbs: "Nintendo_-_Super_Nintendo_Entertainment_System",
    },
    System {
        dir: "nes",
        name: "NES",
        core: "fceumm",
        exts: &["nes", "fds", "unf", "zip"],
        thumbs: "Nintendo_-_Nintendo_Entertainment_System",
    },
    System {
        dir: "megadrive",
        name: "Mega Drive",
        core: "picodrive",
        exts: &["md", "gen", "smd", "bin", "zip"],
        thumbs: "Sega_-_Mega_Drive_-_Genesis",
    },
    System {
        dir: "gba",
        name: "Game Boy Advance",
        core: "gpsp",
        exts: &["gba", "zip"],
        thumbs: "Nintendo_-_Game_Boy_Advance",
    },
    System {
        dir: "gbc",
        name: "Game Boy Color",
        core: "gambatte",
        exts: &["gbc", "gb", "zip"],
        thumbs: "Nintendo_-_Game_Boy_Color",
    },
    System {
        dir: "gb",
        name: "Game Boy",
        core: "gambatte",
        exts: &["gb", "zip"],
        thumbs: "Nintendo_-_Game_Boy",
    },
    System {
        dir: "psx",
        name: "PlayStation",
        core: "pcsx_rearmed",
        exts: &["cue", "chd", "pbp", "m3u"],
        thumbs: "Sony_-_PlayStation",
    },
    System {
        dir: "mastersystem",
        name: "Master System",
        core: "picodrive",
        exts: &["sms", "zip"],
        thumbs: "Sega_-_Master_System_-_Mark_III",
    },
    System {
        dir: "gamegear",
        name: "Game Gear",
        core: "genesis_plus_gx",
        exts: &["gg", "zip"],
        thumbs: "Sega_-_Game_Gear",
    },
    System {
        dir: "arcade",
        name: "Arcade",
        core: "mame2003_plus",
        exts: &["zip"],
        thumbs: "MAME",
    },
];

/// RetroArch is installed on this device (RUST_HUB_RETRO=1: pretend, for screenshots elsewhere).
pub fn available() -> bool {
    Path::new("/usr/bin/retroarch").exists() || std::env::var_os("RUST_HUB_RETRO").is_some()
}

fn roms_dir() -> PathBuf {
    crate::cfg().games.roms_dir.clone()
}

/// "Super Mario World (USA)" -> "Super Mario World".
fn display_name(stem: &str) -> String {
    let cut = stem.find(['(', '[']).unwrap_or(stem.len());
    stem[..cut].trim().to_string()
}

/// URL-safe base64 without padding (hub-server's image keys).
fn b64(s: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let b = s.as_bytes();
    let mut o = String::with_capacity(b.len() * 4 / 3 + 3);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..=c.len() {
            o.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    o
}

/// Box art through hub-server's image cache (poster size). libretro-thumbnails replaces
/// `&*/:`<>?\|` with `_` in file names.
fn boxart(sys: &System, stem: &str) -> String {
    let name: String = stem
        .chars()
        .map(|c| if "&*/:`<>?\\|".contains(c) { '_' } else { c })
        .collect();
    let enc: String = name
        .bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect();
    let url = format!(
        "https://raw.githubusercontent.com/libretro-thumbnails/{}/master/Named_Boxarts/{enc}.png",
        sys.thumbs
    );
    format!("/img/poster/{}", b64(&url))
}

/// Games found on disk: (system, items), systems in SYSTEMS order, games by name.
pub fn scan() -> Vec<(&'static System, Vec<demo::Item>)> {
    let root = roms_dir();
    SYSTEMS
        .iter()
        .filter_map(|sys| {
            let mut games: Vec<demo::Item> = std::fs::read_dir(root.join(sys.dir))
                .ok()?
                .flatten()
                .map(|e| e.path())
                .filter(|p| {
                    p.extension()
                        .and_then(|x| x.to_str())
                        .is_some_and(|x| sys.exts.contains(&x.to_ascii_lowercase().as_str()))
                })
                .filter_map(|p| {
                    let stem = p.file_stem()?.to_str()?.to_string();
                    (!stem.starts_with('.')).then(|| demo::Item {
                        id: p.display().to_string(),
                        kind: "rom".into(),
                        title: display_name(&stem),
                        meta: sys.name.into(),
                        synopsis: "Quit with the Xbox button: your progress is kept for next time."
                            .into(),
                        progress: 0.0,
                        poster: Some(boxart(sys, &stem)),
                        hero: None,
                    })
                })
                .take(500)
                .collect();
            if games.is_empty() {
                return None;
            }
            games.sort_by_key(|g| g.title.to_lowercase());
            Some((sys, games))
        })
        .collect()
}

/// The "Retro consoles" row: every system (with its game count) + RetroArch's own menu.
pub fn console_items(found: &[(&'static System, Vec<demo::Item>)]) -> Vec<demo::Item> {
    let mut v: Vec<demo::Item> = SYSTEMS
        .iter()
        .map(|sys| {
            let n = found
                .iter()
                .find(|(s, _)| s.dir == sys.dir)
                .map_or(0, |(_, g)| g.len());
            demo::Item {
                id: format!("console-{}", sys.dir),
                kind: "console".into(),
                title: sys.name.into(),
                meta: if n == 0 {
                    "No games yet".into()
                } else {
                    format!("{n} games")
                },
                synopsis: format!(
                    "Games go in {}/{} (copy them over the network).",
                    roms_dir().display(),
                    sys.dir
                ),
                ..Default::default()
            }
        })
        .collect();
    v.push(demo::Item {
        id: "console-menu".into(),
        kind: "console".into(),
        title: "RetroArch".into(),
        meta: "Emulator menu and settings".into(),
        synopsis: "RetroArch's own menu. Quit with the Xbox button.".into(),
        ..Default::default()
    });
    v
}

/// One console's games as A–Z rows ("A (34)", "B (20)", … "#" for digits / symbols): a long
/// library becomes short rows; ↑ ↓ goes letter by letter, LT / RT four at a time.
pub fn letter_rows(sys: &System, games: &[demo::Item]) -> Vec<demo::DemoRow> {
    let mut rows: Vec<demo::DemoRow> = Vec::new();
    for g in games {
        let first = g
            .title
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase())
            .filter(char::is_ascii_alphabetic)
            .map_or("#".to_string(), |c| c.to_string());
        match rows.iter_mut().find(|r| r.title == first) {
            Some(r) => r.items.push(g.clone()),
            None => rows.push(demo::DemoRow {
                title: first,
                wide: false,
                items: vec![g.clone()],
            }),
        }
    }
    rows.sort_by_key(|r| (r.title != "#", r.title.clone()));
    let n = rows.len();
    for (i, r) in rows.iter_mut().enumerate() {
        r.title = if i == 0 {
            format!(
                "{} · {} ({})   ·   B: all consoles",
                sys.name,
                r.title,
                r.items.len()
            )
        } else {
            format!("{} ({})", r.title, r.items.len())
        };
    }
    let _ = n;
    rows
}

fn recent_file() -> PathBuf {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    PathBuf::from(home).join(".config/rust-hub/retro-recent.json")
}

fn recent_ids() -> Vec<String> {
    std::fs::read(recent_file())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

fn remember(id: &str) {
    let mut v = recent_ids();
    v.retain(|x| x != id);
    v.insert(0, id.to_string());
    v.truncate(12);
    let p = recent_file();
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let _ = std::fs::write(p, serde_json::to_vec(&v).unwrap_or_default());
}

/// "Recently played": games still on disk, newest first.
pub fn recent_items(found: &[(&'static System, Vec<demo::Item>)]) -> Vec<demo::Item> {
    recent_ids()
        .iter()
        .filter_map(|id| {
            found
                .iter()
                .flat_map(|(_, g)| g)
                .find(|g| g.id == *id)
                .cloned()
        })
        .collect()
}

fn fold(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            c if c.is_alphanumeric() => c,
            _ => ' ',
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Search tab: games whose name has every typed word (any console), at most 40.
pub fn search(query: &str) -> Option<demo::DemoRow> {
    if !available() {
        return None;
    }
    let words: Vec<String> = fold(query).split(' ').map(str::to_string).collect();
    if words.iter().all(|w| w.is_empty()) {
        return None;
    }
    let items: Vec<demo::Item> = scan()
        .into_iter()
        .flat_map(|(_, g)| g)
        .filter(|g| {
            let t = fold(&g.title);
            words.iter().all(|w| t.contains(w.as_str()))
        })
        .take(40)
        .collect();
    (!items.is_empty()).then(|| demo::DemoRow {
        title: "Games".into(),
        wide: false,
        items,
    })
}

impl App {
    /// A on a console tile: its games' row, or how to add games; "RetroArch" opens the menu.
    pub fn open_console(&mut self, ui: &AppWindow, item: &demo::Item) {
        let dir = item.id.trim_start_matches("console-");
        if dir == "menu" {
            if let Err(e) = std::fs::write(GAME_FILE, "menu\n\n") {
                self.show_toast(ui, format!("Can't start: {e}"));
                return;
            }
            self.launch(ui, "retroarch.service", "RetroArch");
            return;
        }
        let Some(sys) = SYSTEMS.iter().find(|s| s.dir == dir) else {
            return;
        };
        if !scan().iter().any(|(s, _)| s.dir == sys.dir) {
            self.show_toast(
                ui,
                format!(
                    "No {} games yet: add them from the phone remote (Add games)",
                    sys.name
                ),
            );
            return;
        }
        // The console's own page: its games A–Z.
        self.games_console = Some(sys.dir.to_string());
        let apps = self.games.clone();
        self.set_games(ui, apps);
        self.games_focus(ui, 0, 0);
    }

    /// B on a console page: back to the console tiles, on that console.
    pub fn games_back(&mut self, ui: &AppWindow) -> bool {
        if self.tabs[self.nav.tab].name != "Games" || self.nav.in_tabs {
            return false;
        }
        let Some(dir) = self.games_console.take() else {
            return false;
        };
        let apps = self.games.clone();
        self.set_games(ui, apps);
        let tiles_row = usize::from(!crate::games::pc_host().is_empty());
        let col = SYSTEMS.iter().position(|s| s.dir == dir).unwrap_or(0);
        self.games_focus(ui, tiles_row, col);
        true
    }

    /// Put the focus on (row, col) of the Games tab.
    fn games_focus(&mut self, ui: &AppWindow, row: usize, col: usize) {
        let lens = crate::row_lens(&self.tabs[self.nav.tab]);
        if lens.is_empty() {
            return;
        }
        self.nav.set_rows(lens.clone());
        self.nav.in_tabs = false;
        self.nav.row = row.min(lens.len() - 1);
        self.nav.cols[self.nav.row] = col.min(lens[self.nav.row].saturating_sub(1));
        self.cols
            .set_vec(self.nav.cols.iter().map(|c| *c as i32).collect::<Vec<_>>());
        self.sync(ui);
    }

    /// A on a retro game: hand the screen to RetroArch.
    pub fn play_rom(&mut self, ui: &AppWindow, item: &demo::Item) {
        let Some(sys) = SYSTEMS.iter().find(|s| s.name == item.meta) else {
            return;
        };
        if let Err(e) = std::fs::write(GAME_FILE, format!("{}\n{}\n", sys.core, item.id)) {
            self.show_toast(ui, format!("Can't start: {e}"));
            return;
        }
        remember(&item.id);
        self.launch(ui, "retroarch.service", &item.title);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letters_and_search_words() {
        let g = |t: &str| demo::Item {
            title: t.into(),
            ..Default::default()
        };
        let rows = letter_rows(
            &SYSTEMS[0],
            &[g("Zelda"), g("Aladdin"), g("2020 Baseball"), g("Axelay")],
        );
        assert_eq!(rows.len(), 3);
        assert!(rows[0].title.contains("# (1)"));
        assert_eq!(rows[1].title, "A (2)");
        assert_eq!(fold("Pokémon: Red!"), "pokemon red");
    }

    #[test]
    fn names() {
        assert_eq!(display_name("Super Mario World (USA)"), "Super Mario World");
        assert_eq!(display_name("Sonic [!]"), "Sonic");
    }

    #[test]
    fn base64_like_the_server() {
        assert_eq!(b64("ab"), "YWI");
        assert_eq!(b64("abc"), "YWJj");
        assert_eq!(b64("https://x/?"), "aHR0cHM6Ly94Lz8");
    }
}
