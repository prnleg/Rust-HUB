//! Rust-HUB shell: home screen (hub-server content), launchers, power menu, status bar.
//!
//! Keys (Mac): arrows = move, Enter = A, Esc/Backspace = B, [ ] or q/e = LB/RB, h = Xbox button.
//! `--demo`: built-in demo content instead of hub-server. `HUB_SERVER=http://host:port` to override.

mod app;
mod content;
mod demo;
mod details;
mod gamepad;
mod games;
mod nav;
mod nowplaying;
mod remote;
mod saver;
mod search;
mod settings;
mod skin;
mod snapshot;
mod status;
mod system;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use slint::{ComponentHandle, ModelRc, SharedString, Timer, TimerMode, VecModel};

use nav::{Action, Nav};

slint::include_modules!();

pub use app::{App, INBOX, Images, Msg, card, row_lens};
pub use saver::Saver;

/// The configuration (/etc/rust-hub/hub.toml), loaded once.
pub fn cfg() -> &'static hub_config::Config {
    static CFG: std::sync::OnceLock<hub_config::Config> = std::sync::OnceLock::new();
    CFG.get_or_init(hub_config::load)
}

fn main() -> Result<(), slint::PlatformError> {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    // `rust-hub --config games.pc_host`: one config value for shell scripts.
    if args.first().map(String::as_str) == Some("--config") {
        match args.get(1).and_then(|k| cfg().get(k)) {
            Some(v) => println!("{v}"),
            None => std::process::exit(2),
        }
        return Ok(());
    }
    let demo_only = args.iter().any(|a| a == "--demo");
    args.retain(|a| a != "--demo");
    if args.first().map(String::as_str) == Some("--splash") {
        let arg = |i: usize| args.get(i).cloned().unwrap_or_default();
        if let Err(e) = snapshot::splash(&arg(1), &arg(2), &arg(3)) {
            eprintln!("splash: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    let snapshot =
        (args.first().map(String::as_str) == Some("--snapshot")).then(snapshot::Snapshot::install);
    let base = content::server_url();

    let ui = AppWindow::new()?;
    let prefs = settings::Prefs::load();
    let skin = skin::use_skin(&ui, &skin::current_id(&prefs.skin));
    let mut tabs = demo::tabs();
    // No gaming PC configured: no Games tab.
    if cfg().games.pc_host.is_empty() {
        tabs.retain(|t| t.name != "Games");
    }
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
    ui.set_s_keys(search::keys_model());
    ui.set_s_status("Type a movie or series name".into());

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
        tracks_timer: Timer::default(),
        tracks: HashMap::new(),
        hero_timer: Timer::default(),
        pending_power: None,
        imgs: Images::default(),
        row_models: Vec::new(),
        pages: Rc::new(VecModel::default()),
        search: search::Search::default(),
        account: None,
        prefs: prefs.clone(),
        skin,
        login: None,
        yt_pending: None,
        games: Vec::new(),
        pc_online: false,
        np: Default::default(),
        np_timer: Timer::default(),
        set: Default::default(),
        remove_pending: None,
        game_art: HashMap::new(),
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
                .unwrap_or(prefs.saver_after()),
            slides: Vec::new(),
            idx: 0,
            use_b: false,
            want: None,
            timer: Timer::default(),
            dark_after: std::env::var("RUST_HUB_DARK_SECS")
                .ok()
                .and_then(|v| v.parse().ok())
                .map(Duration::from_secs)
                .unwrap_or(prefs.dark_after()),
            dark: false,
        },
        details: None,
        base: (!demo_only).then(|| base.clone()),
        restore: None,
    }));
    app.borrow_mut().build_pages(&ui);
    app.borrow_mut().set_games(&ui, games::cached());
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
            if a == "np-demo" {
                app.borrow_mut().np_demo(&ui, &base);
                snap.settle();
                continue;
            }
            if let Some(q) = a.strip_prefix("type:") {
                app.borrow_mut()
                    .search_type_sync(&ui, &base, &q.replace('_', " "));
                app.borrow_mut().load_visible_sync(&ui, &base);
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
                if path.starts_with("/img/cover/") || path.starts_with("/img/blur/") {
                    app2.borrow_mut().np_image(&ui, path.into(), img);
                } else if path.starts_with("/img/wall/") {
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
                    Msg::Search(seq, r) => a.on_search(&ui, seq, r),
                    Msg::Account(r) => a.on_account(&ui, r),
                    Msg::YouTube(r) => a.on_youtube(&ui, r),
                    Msg::Games(apps) => a.set_games(&ui, apps),
                    Msg::Pc(online) => a.pc_changed(&ui, online),
                    Msg::NowPlaying(t) => a.on_nowplaying(&ui, t),
                    Msg::NpCover(key, r) => a.on_np_cover(key, r),
                    Msg::NpTick => a.np_tick(&ui),
                    Msg::Toast(t) => a.show_toast(&ui, t),
                    Msg::MyList(id, add, r) => a.on_my_list(&ui, id, add, r),
                    Msg::GameArt(found) => a.on_game_art(&ui, found),
                    Msg::Remote(line) => a.on_remote(&ui, line),
                    Msg::Speed(r) => a.on_speed(&ui, r),
                    Msg::SettingsChanged(ok) => {
                        if !ok {
                            a.show_toast(&ui, "That didn't work (see the Pi log)".into());
                        }
                        a.refresh_facts(&ui);
                        a.settings_sync(&ui);
                    }
                    Msg::Facts(f) => a.on_facts(&ui, f),
                    Msg::TracksDue(url) => a.on_tracks_due(&ui, url),
                    Msg::Tracks(url, r) => a.on_tracks(&ui, url, r),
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
        // Stremio account state (Settings; signed-in add-ons are used by hub-server).
        app.borrow().account_call(&ui, content::fetch_account);
        // Coming back from the player: reopen the title page right away; home focus follows the rows.
        // Up next from the phone's YouTube queue (hub.lua wrote "queue" into the next flag).
        let queue_next =
            std::fs::read_to_string(details::NEXT_FILE).is_ok_and(|s| s.trim() == "queue");
        if queue_next {
            let _ = std::fs::remove_file(details::NEXT_FILE);
        }
        let back = details::take_return();
        // Up next flag is only valid together with the return file it belongs to.
        let _ = std::fs::remove_file(details::NEXT_FILE);
        if let Some(r) = back {
            let mut a = app.borrow_mut();
            a.restore = Some((r.tab, r.row, r.col));
            if let Some(q) = &r.search {
                a.search_restore(&ui, q);
            }
            if let Some(item) = &r.item {
                // Up next: open on the following episode and start it.
                let focus = r.next.map_or(r.focus, |(s, e)| (s, e, 2));
                a.open_details_at(&ui, item, Some(focus));
                if r.next.is_some()
                    && let Some(d) = a.details.as_mut()
                {
                    d.autoplay = true;
                }
            }
            if let Some(msg) = details::take_play_error() {
                a.show_toast(&ui, msg);
            }
        }
        if queue_next && let Some((id, title)) = remote::queue_pop() {
            if let Ok(mut q) = INBOX.lock() {
                q.push(Msg::Remote(format!("youtube {id} {title}")));
            }
            ui.invoke_inbox();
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
                                format!("Can't reach hub-server ({}). Retrying…", cfg().server.url)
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

    // Phone remote (hub-remote → /tmp/rust-hub.sock)
    remote::spawn(ui.as_weak());

    // Bluetooth speaker: Now Playing (polls BlueZ; nothing happens while no phone is connected)
    {
        let (weak, weak2) = (ui.as_weak(), ui.as_weak());
        nowplaying::spawn(
            move |t| {
                if let Ok(mut q) = INBOX.lock() {
                    q.push(Msg::NowPlaying(t));
                }
                let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
            },
            move |dev| {
                let name: SharedString = dev.unwrap_or_default().into();
                let _ = weak2.upgrade_in_event_loop(move |ui| ui.set_bt_device(name));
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
                if let Ok(mut q) = INBOX.lock() {
                    q.push(Msg::Pc(st.pc));
                }
                ui.invoke_inbox();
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
                    let mut a = app.borrow_mut();
                    // Music from a phone: Now Playing instead of the screensaver.
                    if a.np_wants_screen() {
                        if !a.np.open {
                            a.np_open(&ui);
                        }
                    } else {
                        if a.np.open {
                            a.np_close(&ui);
                        }
                        a.start_saver(&ui);
                    }
                }
                let dark = app.borrow().dark_due();
                if dark {
                    app.borrow_mut().go_dark(&ui);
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
