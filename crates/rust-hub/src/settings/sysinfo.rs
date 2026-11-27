//! Facts shown in Settings (network, storage, power, controller, this device), Wake-on-LAN and
//! the phone remote's pairing QR code.

use super::prefs::config_path;
use crate::{App, AppWindow};

/// `hub-bt-speaker status` on the Pi: "off" / "on" / "pairing" ("" elsewhere).
pub(super) fn bt_status() -> String {
    std::process::Command::new("/opt/rust-hub/bin/hub-bt-speaker")
        .arg("status")
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

pub(super) fn read_trim(path: &str) -> Option<String> {
    std::fs::read_to_string(path)
        .ok()
        .map(|s| s.trim().to_string())
}

/// "192.168.1.20 · 52 °C · 410 MB free · up 3 h"
pub(super) fn about() -> String {
    let mut parts = Vec::new();
    if let Ok(o) = std::process::Command::new("hostname").arg("-I").output()
        && let Some(ip) = String::from_utf8_lossy(&o.stdout).split_whitespace().next()
    {
        parts.push(ip.to_string());
    }
    if let Some(t) =
        read_trim("/sys/class/thermal/thermal_zone0/temp").and_then(|t| t.parse::<f32>().ok())
    {
        parts.push(format!("{:.0} °C", t / 1000.0));
    }
    if let Some(m) = read_trim("/proc/meminfo")
        && let Some(kb) = m
            .lines()
            .find(|l| l.starts_with("MemAvailable:"))
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|v| v.parse::<u64>().ok())
    {
        parts.push(format!("{} MB free", kb / 1024));
    }
    if let Some(up) = read_trim("/proc/uptime").and_then(|u| {
        u.split_whitespace()
            .next()
            .and_then(|v| v.parse::<f64>().ok())
    }) {
        let h = (up / 3600.0) as u64;
        parts.push(if h >= 48 {
            format!("up {} days", h / 24)
        } else {
            format!("up {h} h")
        });
    }
    if parts.is_empty() {
        "—".into()
    } else {
        parts.join(" · ")
    }
}

pub(super) fn run(cmd: &str, args: &[&str]) -> String {
    std::process::Command::new(cmd)
        .args(args)
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// "Wi-Fi MyNetwork · signal -53 dBm · 192.168.1.20"
pub(super) fn network() -> String {
    let ssid = run("nmcli", &["-t", "-f", "active,ssid", "dev", "wifi"])
        .lines()
        .find_map(|l| l.strip_prefix("yes:").map(str::to_string))
        .unwrap_or_default();
    let signal = read_trim("/proc/net/wireless").and_then(|w| {
        w.lines()
            .nth(2)
            .and_then(|l| l.split_whitespace().nth(3))
            .map(|v| v.trim_end_matches('.').to_string())
    });
    let ip = run("hostname", &["-I"])
        .split_whitespace()
        .next()
        .unwrap_or("")
        .to_string();
    let mut parts = Vec::new();
    if !ssid.is_empty() {
        parts.push(format!("Wi-Fi {ssid}"));
    }
    if let Some(s) = signal {
        parts.push(format!("signal {s} dBm"));
    }
    if !ip.is_empty() {
        parts.push(ip);
    }
    if parts.is_empty() {
        "—".into()
    } else {
        parts.join(" · ")
    }
}

/// "24 GB free of 29 GB"
pub(super) fn storage() -> String {
    let out = run("df", &["-k", "/"]);
    let f: Vec<&str> = out
        .lines()
        .nth(1)
        .unwrap_or("")
        .split_whitespace()
        .collect();
    let gb = |i: usize| {
        f.get(i)
            .and_then(|v| v.parse::<f64>().ok())
            .map(|k| k / 1048576.0)
    };
    match (gb(1), gb(3)) {
        (Some(total), Some(free)) => format!("{free:.0} GB free of {total:.0} GB"),
        _ => "—".into(),
    }
}

/// vcgencmd get_throttled: bit 0 = low voltage now, bit 16 = low voltage since boot.
pub(super) fn power() -> String {
    let v = run("vcgencmd", &["get_throttled"]);
    let Some(bits) = v
        .strip_prefix("throttled=0x")
        .and_then(|h| u32::from_str_radix(h, 16).ok())
    else {
        return "—".into();
    };
    if bits & 1 != 0 {
        "Low voltage right now".into()
    } else if bits & (1 << 16) != 0 {
        "Low voltage happened since boot (weak power supply)".into()
    } else {
        "OK".into()
    }
}

/// Paired game controllers from BlueZ: "Xbox Wireless Controller · connected · 80%".
pub(super) fn controller() -> String {
    let out = run(
        "busctl",
        &[
            "--system",
            "--json=short",
            "call",
            "org.bluez",
            "/",
            "org.freedesktop.DBus.ObjectManager",
            "GetManagedObjects",
        ],
    );
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&out) else {
        return "—".into();
    };
    let Some(objs) = v.pointer("/data/0").and_then(|o| o.as_object()) else {
        return "—".into();
    };
    let d = |x: &serde_json::Value, k: &str| x.get(k).and_then(|y| y.get("data")).cloned();
    for ifaces in objs.values() {
        let Some(dev) = ifaces.get("org.bluez.Device1") else {
            continue;
        };
        if d(dev, "Icon")
            .and_then(|i| i.as_str().map(str::to_string))
            .as_deref()
            != Some("input-gaming")
        {
            continue;
        }
        let name = d(dev, "Alias")
            .and_then(|n| n.as_str().map(str::to_string))
            .unwrap_or_default();
        let connected = d(dev, "Connected")
            .and_then(|c| c.as_bool())
            .unwrap_or(false);
        let mut s = format!(
            "{name} · {}",
            if connected {
                "connected"
            } else {
                "not connected"
            }
        );
        if let Some(p) = ifaces
            .get("org.bluez.Battery1")
            .and_then(|b| d(b, "Percentage"))
            .and_then(|p| p.as_u64())
        {
            s.push_str(&format!(" · battery {p}%"));
        }
        return s;
    }
    "None paired".into()
}

pub(super) fn pc_mac() -> Option<String> {
    read_trim(config_path("pc-mac").to_str()?).filter(|m| m.len() == 17)
}

/// Wake-on-LAN magic packet (6 x FF + 16 x MAC) as UDP broadcast.
pub(super) fn wake(mac: &str) -> bool {
    let Ok(bytes) = mac
        .split(':')
        .map(|h| u8::from_str_radix(h, 16))
        .collect::<Result<Vec<u8>, _>>()
    else {
        return false;
    };
    let mut pkt = vec![0xFFu8; 6];
    for _ in 0..16 {
        pkt.extend_from_slice(&bytes);
    }
    let Ok(sock) = std::net::UdpSocket::bind("0.0.0.0:0") else {
        return false;
    };
    let _ = sock.set_broadcast(true);

    sock.send_to(&pkt, "255.255.255.255:9").is_ok()
}

/// QR code as an image (dark modules on white, 4-module quiet zone, `scale` px per module).
pub(super) fn qr_image(text: &str, scale: usize) -> Option<slint::Image> {
    let code = qrcode::QrCode::new(text.as_bytes()).ok()?;
    let n = code.width();
    let colors = code.to_colors();
    let size = (n + 8) * scale;
    let mut buf = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(size as u32, size as u32);
    let px = buf.make_mut_slice();
    for p in px.iter_mut() {
        *p = slint::Rgb8Pixel {
            r: 255,
            g: 255,
            b: 255,
        };
    }
    for y in 0..n {
        for x in 0..n {
            if colors[y * n + x] == qrcode::Color::Dark {
                for dy in 0..scale {
                    for dx in 0..scale {
                        let (yy, xx) = ((y + 4) * scale + dy, (x + 4) * scale + dx);
                        px[yy * size + xx] = slint::Rgb8Pixel { r: 0, g: 0, b: 0 };
                    }
                }
            }
        }
    }
    Some(slint::Image::from_rgb8(buf))
}

impl App {
    /// Settings → System → Phone remote: QR code with the pairing link.
    pub(crate) fn show_remote_qr(&mut self, ui: &AppWindow) {
        let key = read_trim("/var/lib/hub-remote/key").unwrap_or_default();
        let ip = run("hostname", &["-I"])
            .split_whitespace()
            .next()
            .unwrap_or("")
            .to_string();
        if key.is_empty() || ip.is_empty() {
            self.show_toast(ui, "The phone remote isn't running".into());
            return;
        }
        let address = format!("http://{ip}:{}", crate::cfg().remote.port);
        let Some(img) = qr_image(&format!("{address}/?k={key}"), 6) else {
            return;
        };
        ui.set_qr_image(img);
        ui.set_qr_url(address.into());
        ui.set_qr_open(true);
    }
}
