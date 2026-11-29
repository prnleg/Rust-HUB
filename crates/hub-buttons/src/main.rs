//! hub-buttons (installed as `hub-home-button`): while AirPlay (uxplay.service) or the player
//! (hub-player.service) or a retro game (retroarch.service) has the screen, the Xbox / Guide button
//! on any gamepad goes home; B too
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
const TRIGGER_UNITS: [&str; 3] = ["uxplay.service", "hub-player.service", "retroarch.service"];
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

// ---- One Bluetooth device at a time (built-in serial Bluetooth only) ----------------------
//
// The Pi 3's built-in Bluetooth reaches the CPU over a serial line that overruns when a phone
// streams music and a controller is connected too (skips, late presses, drops). With only such
// an adapter, the newest connection wins: the older device is disconnected and the TV says so.
// A USB adapter lifts the rule (it doesn't use that serial line).

/// Only serial (UART) Bluetooth adapters on this device?
fn serial_bluetooth_only() -> bool {
    let Ok(dir) = std::fs::read_dir("/sys/class/bluetooth") else {
        return false;
    };
    let adapters: Vec<String> = dir
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| !n.contains(':'))
        .filter_map(|n| {
            std::fs::canonicalize(format!("/sys/class/bluetooth/{n}/device"))
                .ok()
                .map(|p| p.display().to_string())
        })
        .collect();
    !adapters.is_empty() && adapters.iter().all(|p| !p.contains("/usb"))
}

/// Number of open Bluetooth connections (the kernel lists one `hciN:handle` per connection).
fn bt_connections() -> usize {
    std::fs::read_dir("/sys/class/bluetooth")
        .map(|d| {
            d.flatten()
                .filter(|e| e.file_name().to_string_lossy().contains(':'))
                .count()
        })
        .unwrap_or(0)
}

/// Addresses of connected devices (`hcitool con`: "\t> ACL AA:BB:.. handle 11 ...").
fn bt_connected() -> Vec<String> {
    let Ok(o) = Command::new("hcitool").arg("con").output() else {
        return Vec::new();
    };
    parse_connections(&String::from_utf8_lossy(&o.stdout))
}

fn parse_connections(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| {
            let w: Vec<&str> = l.split_whitespace().collect();
            (w.len() >= 3 && w[1] == "ACL").then(|| w[2].to_string())
        })
        .collect()
}

fn bt_name(addr: &str) -> String {
    Command::new("bluetoothctl")
        .args(["info", addr])
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .find_map(|l| l.trim().strip_prefix("Alias: ").map(str::to_string))
        })
        .unwrap_or_else(|| addr.to_string())
}

/// A short message on the TV (Rust-HUB's remote socket; nothing if it isn't running).
fn tv_message(text: &str) {
    use std::io::Write;
    if let Ok(mut s) = std::os::unix::net::UnixStream::connect("/tmp/rust-hub.sock") {
        let _ = writeln!(s, "toast {text}");
    }
}

/// Keep only the newest connection. `order` = connected addresses, oldest first.
fn one_bluetooth_device(order: &mut Vec<String>) {
    let now = bt_connected();
    order.retain(|a| now.contains(a));
    for a in &now {
        if !order.contains(a) {
            order.push(a.clone());
        }
    }
    if order.len() < 2 {
        return;
    }
    let newest = order.last().cloned().unwrap_or_default();
    for old in order.clone().iter().filter(|a| **a != newest) {
        let (n_old, n_new) = (bt_name(old), bt_name(&newest));
        println!("bluetooth: {n_new} connected, disconnecting {n_old} (one device at a time)");
        let _ = Command::new("bluetoothctl")
            .args(["disconnect", old])
            .output();
        tv_message(&format!(
            "{n_new} connected · {n_old} disconnected (this TV's Bluetooth handles one device at a time)"
        ));
    }
    order.retain(|a| *a == newest);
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
    let one_device = serial_bluetooth_only();
    if one_device {
        println!("bluetooth: built-in serial adapter only: one device at a time");
    }
    let mut bt_order: Vec<String> = Vec::new();
    let mut bt_count = 0;
    loop {
        // Cheap check (a directory listing); hcitool only when the count changes.
        if one_device {
            let n = bt_connections();
            if n != bt_count {
                bt_count = n;
                one_bluetooth_device(&mut bt_order);
            }
        }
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

#[cfg(test)]
mod tests {
    #[test]
    fn hcitool_connections() {
        let out = "Connections:\n\t> ACL 00:11:22:33:44:55 handle 11 state 1 lm CENTRAL AUTH ENCRYPT \n\t< ACL AA:BB:CC:DD:EE:FF handle 13 state 1 lm CENTRAL\n";
        assert_eq!(
            super::parse_connections(out),
            ["00:11:22:33:44:55", "AA:BB:CC:DD:EE:FF"]
        );
    }
}
