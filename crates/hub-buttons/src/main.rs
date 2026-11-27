//! hub-buttons (installed as `hub-home-button`): while AirPlay (uxplay.service) or the player
//! (hub-player.service) has the screen, the Xbox / Guide button on any gamepad goes home; B too
//! during AirPlay (the player handles B itself: "Stop watching?").
//! Elsewhere it does nothing (Rust-HUB reads its own input; Moonlight passes buttons to the PC).
//!
//! Also: AirPlay idle return. When nobody mirrors (no connection on UxPlay's TCP 7000) for 5 min,
//! or 4 s after a phone stops mirroring, go home.
//!
//! Replaces the Python version (~15 MB) with ~1-2 MB. Runs as root (reads /dev/input).

use std::collections::HashSet;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use evdev::{Device, EventSummary, KeyCode};

const HOME_KEYS: [KeyCode; 2] = [KeyCode::BTN_MODE, KeyCode::BTN_EAST]; // Xbox button, B
const TRIGGER_UNITS: [&str; 2] = ["uxplay.service", "hub-player.service"];
const RESCAN: Duration = Duration::from_secs(3);
const DEBOUNCE: Duration = Duration::from_secs(2);
const AIRPLAY_IDLE: Duration = Duration::from_secs(300);
const AIRPLAY_LEFT: Duration = Duration::from_secs(4);
const GO_HOME: &str = "/opt/rust-hub/bin/hub-go-home";

fn active(unit: &str) -> bool {
    Command::new("systemctl")
        .args(["is-active", "--quiet", unit])
        .status()
        .is_ok_and(|s| s.success())
}

fn go_home(why: &str) {
    println!("{why}, going home");
    let _ = Command::new(GO_HOME).arg("--force").status();
}

fn is_gamepad(d: &Device) -> bool {
    d.supported_keys()
        .is_some_and(|k| k.contains(KeyCode::BTN_SOUTH)) // = BTN_GAMEPAD
}

/// One thread per gamepad; ends when the device goes away (sleep / disconnect).
fn watch(
    mut dev: Device,
    path: String,
    watched: Arc<Mutex<HashSet<String>>>,
    last: Arc<Mutex<Instant>>,
) {
    println!("watching {path}: {}", dev.name().unwrap_or("?"));
    loop {
        let Ok(events) = dev.fetch_events() else {
            break;
        };
        for ev in events {
            // Xbox button: AirPlay and the player. B: AirPlay only (the player asks
            // "Stop watching?" on B itself).
            if let EventSummary::Key(_, code, 1) = ev.destructure()
                && HOME_KEYS.contains(&code)
                && let Some(unit) = TRIGGER_UNITS
                    .iter()
                    .find(|u| (code == KeyCode::BTN_MODE || **u == "uxplay.service") && active(u))
            {
                let mut l = last.lock().unwrap();
                if l.elapsed() >= DEBOUNCE {
                    *l = Instant::now();
                    go_home(&format!("home button: leaving {unit}"));
                }
            }
        }
    }
    println!("lost {path}");
    watched.lock().unwrap().remove(&path);
}

/// Black out the framebuffer: the "AirPlay, waiting" card would otherwise show around the
/// mirrored picture (a phone's video doesn't fill a 16:9 screen).
fn clear_screen() {
    use std::io::Write;
    let Ok(mut fb) = std::fs::OpenOptions::new().write(true).open("/dev/fb0") else {
        return;
    };
    let zeros = [0u8; 64 * 1024];
    // Write until the end of the framebuffer (the write fails there).
    while fb.write(&zeros).is_ok_and(|n| n > 0) {}
}

/// Somebody connected to UxPlay (an established TCP connection on port 7000)?
fn airplay_client() -> bool {
    Command::new("ss")
        .args(["-Htn", "state", "established", "( sport = :7000 )"])
        .output()
        .is_ok_and(|o| !o.stdout.trim_ascii().is_empty())
}

fn main() {
    let watched: Arc<Mutex<HashSet<String>>> = Arc::default();
    let last = Arc::new(Mutex::new(Instant::now() - DEBOUNCE));
    let (mut idle_since, mut had_client): (Option<Instant>, bool) = (None, false);
    loop {
        // AirPlay idle return (checked every second while AirPlay runs)
        let airplay = active("uxplay.service");
        if airplay {
            if airplay_client() {
                if !had_client {
                    clear_screen();
                }
                had_client = true;
                idle_since = Some(Instant::now());
            } else {
                let since = *idle_since.get_or_insert_with(Instant::now);
                let limit = if had_client {
                    AIRPLAY_LEFT
                } else {
                    AIRPLAY_IDLE
                };
                if since.elapsed() > limit {
                    go_home(if had_client {
                        "phone stopped mirroring"
                    } else {
                        "AirPlay idle"
                    });
                    (idle_since, had_client) = (None, false);
                }
            }
        } else {
            (idle_since, had_client) = (None, false);
        }
        // New gamepads
        for (path, dev) in evdev::enumerate() {
            let p = path.display().to_string();
            if watched.lock().unwrap().contains(&p) || !is_gamepad(&dev) {
                continue;
            }
            watched.lock().unwrap().insert(p.clone());
            let (w, l) = (watched.clone(), last.clone());
            thread::spawn(move || watch(dev, p, w, l));
        }
        thread::sleep(if airplay {
            Duration::from_secs(1)
        } else {
            RESCAN
        });
    }
}
