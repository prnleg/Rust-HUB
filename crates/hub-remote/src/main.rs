//! hub-remote: the phone remote for Rust-HUB. A tiny HTTP server on the TV box (remote.port, 8080,
//! ~1 MB) that serves one page and forwards what the phone sends:
//!
//! - to the player (mpv IPC `/tmp/mpv.sock`) while a video plays,
//! - else to Rust-HUB (`/tmp/rust-hub.sock`, one text line per command),
//! - while Games / AirPlay own the screen: Home / Back return to Rust-HUB.
//!
//!   GET  /            the page
//!   GET  /state       {"screen": "home" | "player" | "other"}
//!   POST /key/<name>  up down left right select back home option prev-tab next-tab playpause subs
//!   POST /text        body = text to search for on the TV
//!   POST /play        body = a YouTube link (or video id) to play on the TV now
//!   GET  /queue       {"items": [{id, title, channel, thumb}], "playing": bool}
//!   POST /queue/add   body = link: at the end (starts it when nothing plays and the queue is empty)
//!   POST /queue/next  body = link: first in the queue
//!   POST /queue/play/<i> · /queue/up/<i> · /queue/remove/<i> · /queue/skip · /queue/clear
//!   GET  /now         what the player shows (title, pos, dur, paused, live) or {}
//!   POST /seek        body = seconds: jump there (through the player script)
//!   POST /upload?system=<folder>&name=<file>   body = a game file (up to 1 GB) into roms_dir
//!
//! Security: pairing key. The TV shows a QR code with `/?k=<key>` (Settings → System → Phone
//! remote); opening it stores the key as a cookie (HttpOnly, SameSite=Strict). Every other request
//! needs that cookie, and POSTs also need the `x-hub` header (a web page elsewhere can't send it
//! without a CORS preflight we never answer). Limits: 16 connections, 8 KB lines, 5 s timeouts.
//! No sudo: "back to the menu" during Games / AirPlay is a file a root path unit watches.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::os::unix::net::UnixStream;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

mod queue;
mod upload;

const PAGE: &str = include_str!("page.html");
const MPV: &str = "/tmp/mpv.sock";
const HUB: &str = "/tmp/rust-hub.sock";
/// Pairing key (StateDirectory of hub-remote.service; Rust-HUB reads it for the QR code).
const KEY_FILE: &str = "/var/lib/hub-remote/key";
/// Watched by hub-remote-home.path (root): starts rust-hub.service.
const HOME_REQUEST: &str = "/run/hub-remote/home";
const MAX_CONNS: usize = 16;
const MAX_LINE: usize = 8 * 1024;
const MAX_HEADERS: usize = 40;

static CONNS: AtomicUsize = AtomicUsize::new(0);

/// The page with this TV's name (ui.device_name), HTML-escaped.
fn page() -> String {
    static NAME: OnceLock<String> = OnceLock::new();
    let name = NAME.get_or_init(|| {
        hub_config::load()
            .ui
            .device_name
            .chars()
            .filter(|c| !"<>&\"'".contains(*c))
            .collect()
    });
    PAGE.replace("{{NAME}}", name)
}

fn key() -> &'static str {
    static KEY: OnceLock<String> = OnceLock::new();
    KEY.get_or_init(|| {
        // HUB_REMOTE_KEY_FILE: development / tests (the service uses its StateDirectory).
        let file = std::env::var("HUB_REMOTE_KEY_FILE").unwrap_or_else(|_| KEY_FILE.into());
        if let Ok(k) = std::fs::read_to_string(&file)
            && k.trim().len() >= 16
        {
            return k.trim().to_string();
        }
        let mut b = [0u8; 16];
        let _ = std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut b));
        let k: String = b.iter().map(|x| format!("{x:02x}")).collect();
        let _ = std::fs::write(&file, format!("{k}\n"));
        k
    })
}

fn same(a: &str, b: &str) -> bool {
    a.len() == b.len()
        && a.bytes()
            .zip(b.bytes())
            .fold(0u8, |acc, (x, y)| acc | (x ^ y))
            == 0
}

fn main() {
    let port = std::env::var("HUB_REMOTE_PORT")
        .unwrap_or_else(|_| hub_config::load().remote.port.to_string());
    let listener = TcpListener::bind(format!("0.0.0.0:{port}")).expect("bind");
    let _ = key();
    queue::spawn_socket();
    eprintln!("hub-remote on :{port}");
    for conn in listener.incoming().flatten() {
        if CONNS.fetch_add(1, Ordering::SeqCst) >= MAX_CONNS {
            CONNS.fetch_sub(1, Ordering::SeqCst);
            continue; // dropped: too many at once
        }
        std::thread::spawn(move || {
            let _ = handle(conn);
            CONNS.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

/// One line, at most MAX_LINE bytes (else an error: no unbounded memory per request).
fn read_line_limited(r: &mut impl BufRead) -> std::io::Result<String> {
    let mut buf = Vec::new();
    let n = r.take(MAX_LINE as u64 + 1).read_until(b'\n', &mut buf)?;
    if n > MAX_LINE {
        return Err(std::io::Error::other("line too long"));
    }
    Ok(String::from_utf8_lossy(&buf).to_string())
}

fn handle(mut conn: TcpStream) -> std::io::Result<()> {
    conn.set_read_timeout(Some(Duration::from_secs(5)))?;
    conn.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(conn.try_clone()?);
    let line = read_line_limited(&mut reader)?;
    let mut parts = line.split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut len = 0usize;
    let mut full_len = 0u64;
    let (mut cookie_ok, mut xhub) = (false, false);
    for _ in 0..=MAX_HEADERS {
        let h = read_line_limited(&mut reader)?;
        if h.trim().is_empty() {
            break;
        }
        let Some((k, v)) = h.split_once(':') else {
            continue;
        };
        let v = v.trim();
        if k.eq_ignore_ascii_case("content-length") {
            full_len = v.parse().unwrap_or(0);
            len = full_len.min(4096) as usize;
        } else if k.eq_ignore_ascii_case("cookie") {
            cookie_ok |= v
                .split(';')
                .filter_map(|c| c.trim().strip_prefix("hubk="))
                .any(|c| same(c, key()));
        } else if k.eq_ignore_ascii_case("x-hub") {
            xhub = true;
        }
    }
    // Uploads stream to disk (big bodies); everything else is small and read here.
    if method == "POST" && path == "/upload" {
        let ok = cookie_ok && xhub;
        let (status, msg) = if ok {
            match upload::save(query, &mut reader, full_len) {
                Ok(name) => ("200 OK", format!("Added {name}")),
                Err(e) => ("400 Bad Request", e),
            }
        } else {
            ("401 Unauthorized", "not paired".to_string())
        };
        return write!(
            conn,
            "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{msg}",
            msg.len()
        );
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    let body = String::from_utf8_lossy(&body).to_string();

    // Pairing: /?k=<key> (from the TV's QR code) sets the cookie, then a clean URL.
    let given = query
        .split('&')
        .find_map(|p| p.strip_prefix("k="))
        .unwrap_or("");
    if method == "GET" && path == "/" && !given.is_empty() {
        if same(given, key()) {
            return write!(
                conn,
                "HTTP/1.1 303 See Other\r\nLocation: /\r\nSet-Cookie: hubk={}; Max-Age=31536000; Path=/; HttpOnly; SameSite=Strict\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                key()
            );
        }
        std::thread::sleep(Duration::from_secs(1)); // slow down guessing
    }
    let authorized = cookie_ok && (method == "GET" || xhub);
    if !authorized {
        let (status, out) = if method == "GET" && path == "/" {
            ("401 Unauthorized", NOT_PAIRED.to_string())
        } else {
            ("401 Unauthorized", "not paired".to_string())
        };
        return write!(
            conn,
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{out}",
            out.len()
        );
    }

    let (status, ctype, out) = match (method, path) {
        ("GET", "/") => ("200 OK", "text/html; charset=utf-8", page()),
        ("GET", "/state") => (
            "200 OK",
            "application/json",
            format!("{{\"screen\":\"{}\"}}", screen()),
        ),
        ("POST", p) if p.starts_with("/key/") => {
            press(&p[5..]);
            ("204 No Content", "text/plain", String::new())
        }
        ("POST", "/text") => {
            let t: String = body.chars().filter(|c| !c.is_control()).take(100).collect();
            hub(&format!("text {}", t.trim()));
            ("204 No Content", "text/plain", String::new())
        }
        ("POST", "/play") => match youtube_id(body.trim()) {
            Some(id) => {
                play_now(&id, "");
                ("204 No Content", "text/plain", String::new())
            }
            None => ("400 Bad Request", "text/plain", "Not a YouTube link".into()),
        },
        ("GET", "/now") => (
            "200 OK",
            "application/json",
            if screen() == "player" {
                std::fs::read_to_string("/tmp/hub-now.json").unwrap_or_else(|_| "{}".into())
            } else {
                "{}".into()
            },
        ),
        ("POST", "/seek") => {
            if let Ok(t) = body.trim().parse::<f64>()
                && t.is_finite()
                && t >= 0.0
            {
                mpv(&format!(
                    r#"{{"command":["script-message","hub-seek-to","{t:.1}"]}}"#
                ));
            }
            ("204 No Content", "text/plain", String::new())
        }
        ("GET", "/queue") => (
            "200 OK",
            "application/json",
            queue::json(screen() == "player"),
        ),
        ("POST", "/queue/add" | "/queue/next") => match youtube_id(body.trim()) {
            Some(id) if screen() != "player" && queue::is_empty() => {
                play_now(&id, "");
                ("200 OK", "text/plain", "playing".into())
            }
            Some(id) => {
                queue::add(&id, path == "/queue/next", queued_on_tv);
                ("200 OK", "text/plain", "queued".into())
            }
            None => ("400 Bad Request", "text/plain", "Not a YouTube link".into()),
        },
        ("POST", "/queue/skip") => {
            if let Some(i) = queue::take(0) {
                play_now(&i.id, &i.title);
            }
            ("204 No Content", "text/plain", String::new())
        }
        ("POST", "/queue/clear") => {
            queue::clear();
            ("204 No Content", "text/plain", String::new())
        }
        ("POST", p) if p.starts_with("/queue/") => {
            let mut it = p[7..].split('/');
            let (op, i) = (
                it.next().unwrap_or(""),
                it.next().and_then(|n| n.parse().ok()),
            );
            match (op, i) {
                ("play", Some(i)) => {
                    if let Some(item) = queue::take(i) {
                        play_now(&item.id, &item.title);
                    }
                }
                ("up", Some(i)) => queue::up(i),
                ("remove", Some(i)) => {
                    queue::take(i);
                }
                _ => {
                    return write!(
                        conn,
                        "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                }
            }
            ("204 No Content", "text/plain", String::new())
        }
        _ => ("404 Not Found", "text/plain", "not found".into()),
    };
    write!(
        conn,
        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Frame-Options: DENY\r\nContent-Security-Policy: default-src 'self'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src 'self' https://i.ytimg.com; frame-ancestors 'none'\r\nConnection: close\r\n\r\n{out}",
        out.len()
    )
}

const NOT_PAIRED: &str = "<!doctype html><meta name=viewport content='width=device-width'>\
<body style='background:#0E0F12;color:#F2F3F5;font:18px -apple-system,sans-serif;padding:32px'>\
<h2>Rust-HUB</h2><p>This phone isn't paired yet.</p><p style='color:#A3A7B0'>On the TV: \
Settings → System → Phone remote, then scan the code with the phone camera.</p>";

/// Who has the screen: the player (mpv socket answers), Rust-HUB (its socket answers), or other.
fn screen() -> &'static str {
    if UnixStream::connect(MPV).is_ok() {
        "player"
    } else if UnixStream::connect(HUB).is_ok() {
        "home"
    } else {
        "other"
    }
}

fn send(path: &str, line: &str) -> bool {
    UnixStream::connect(path)
        .and_then(|mut s| {
            s.set_write_timeout(Some(Duration::from_secs(1)))?;
            s.write_all(line.as_bytes())?;
            s.write_all(b"\n")
        })
        .is_ok()
}

fn mpv(json: &str) -> bool {
    send(MPV, json)
}

/// JSON string body (for an mpv command argument).
fn jstr(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push(' '),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Play a YouTube video now (stops what's playing; Rust-HUB starts it).
fn play_now(id: &str, title: &str) {
    if screen() == "player" {
        mpv(r#"{"command":["quit"]}"#);
        std::thread::sleep(Duration::from_secs(3)); // Rust-HUB comes back
    }
    hub(&format!("youtube {id} {title}").trim_end().to_string());
}

/// While a video plays: "Added to the queue" message on the TV (hub.lua).
fn queued_on_tv(title: &str, len: usize) {
    if screen() == "player" {
        mpv(&format!(
            r#"{{"command":["script-message","hub-queued",{},"{len}"]}}"#,
            jstr(title)
        ));
    }
}

fn hub(line: &str) -> bool {
    send(HUB, line)
}

/// Same buttons as the controller, by who has the screen.
fn press(name: &str) {
    match screen() {
        "player" => {
            let k = match name {
                "up" => "GAMEPAD_DPAD_UP",
                "down" => "GAMEPAD_DPAD_DOWN",
                "left" => "GAMEPAD_DPAD_LEFT",
                "right" => "GAMEPAD_DPAD_RIGHT",
                "select" | "playpause" => "GAMEPAD_ACTION_DOWN",
                "back" => "GAMEPAD_ACTION_RIGHT",
                "subs" => "GAMEPAD_ACTION_LEFT",
                "option" => "GAMEPAD_ACTION_UP",
                "prev-tab" => "GAMEPAD_LEFT_SHOULDER",
                "next-tab" => "GAMEPAD_RIGHT_SHOULDER",
                "home" => {
                    mpv(r#"{"command":["quit"]}"#);
                    return;
                }
                _ => return,
            };
            mpv(&format!(r#"{{"command":["keypress","{k}"]}}"#));
        }
        "home" => {
            let n = if name == "playpause" { "select" } else { name };
            hub(&format!("key {n}"));
        }
        _ => {
            // Games / AirPlay: Home or Back = back to Rust-HUB. No sudo here: a root path unit
            // (hub-remote-home.path) watches this file and starts rust-hub.service.
            if matches!(name, "home" | "back") {
                let _ = std::fs::write(HOME_REQUEST, "1");
            }
        }
    }
}

/// youtube.com/watch?v=ID, youtu.be/ID, youtube.com/shorts/ID, or a bare 11-character id.
fn youtube_id(s: &str) -> Option<String> {
    let ok = |id: &str| {
        id.len() == 11
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    };
    if ok(s) {
        return Some(s.to_string());
    }
    let candidates = [
        s.split("v=").nth(1),
        s.split("youtu.be/").nth(1),
        s.split("/shorts/").nth(1),
        s.split("/live/").nth(1),
    ];
    candidates
        .into_iter()
        .flatten()
        .map(|rest| rest.chars().take(11).collect::<String>())
        .find(|id| ok(id))
}

#[cfg(test)]
mod tests {
    use super::youtube_id;

    #[test]
    fn links() {
        let id = Some("dQw4w9WgXcQ".to_string());
        assert_eq!(
            youtube_id("https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=10"),
            id
        );
        assert_eq!(youtube_id("https://youtu.be/dQw4w9WgXcQ?si=abc"), id);
        assert_eq!(youtube_id("https://youtube.com/shorts/dQw4w9WgXcQ"), id);
        assert_eq!(youtube_id("dQw4w9WgXcQ"), id);
        assert_eq!(youtube_id("https://example.com"), None);
    }
}
