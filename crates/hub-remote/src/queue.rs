//! YouTube queue ("Up next" on the phone). Lives in hub-remote's memory (it runs all the time,
//! the shell doesn't while a video plays) and is mirrored for the others:
//!
//! - `/run/hub-remote/queue.json` — read by the player (hub.lua) at the end of a video, to offer
//!   the next one with the Up next countdown;
//! - `/run/hub-remote/queue.sock` — Rust-HUB sends `pop` when it comes back for that next video
//!   and gets `<id>\t<title>` (or an empty line).
//!
//! Titles come from hub-server (`/api/youtube/info/<id>`, YouTube oEmbed), looked up after adding.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::unix::net::UnixListener;
use std::sync::Mutex;
use std::time::Duration;

const MIRROR: &str = "/run/hub-remote/queue.json";
const SOCKET: &str = "/run/hub-remote/queue.sock";
const MAX_ITEMS: usize = 50;

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub id: String,
    pub title: String,
    pub channel: String,
    pub thumb: String,
}

static QUEUE: Mutex<Vec<Item>> = Mutex::new(Vec::new());

fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o
}

fn to_json(items: &[Item]) -> String {
    let rows: Vec<String> = items
        .iter()
        .map(|i| {
            format!(
                r#"{{"id":"{}","title":"{}","channel":"{}","thumb":"{}"}}"#,
                esc(&i.id),
                esc(&i.title),
                esc(&i.channel),
                esc(&i.thumb)
            )
        })
        .collect();
    format!("[{}]", rows.join(","))
}

/// Write the mirror file (atomically: the player may read it at any time).
fn save(items: &[Item]) {
    let tmp = format!("{MIRROR}.tmp");
    if std::fs::write(&tmp, to_json(items)).is_ok() {
        let _ = std::fs::rename(&tmp, MIRROR);
    }
}

fn edit<T>(f: impl FnOnce(&mut Vec<Item>) -> T) -> T {
    let mut q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    let r = f(&mut q);
    save(&q);
    r
}

/// `{"items": [...], "playing": bool}` for the phone page.
pub fn json(playing: bool) -> String {
    let q = QUEUE.lock().unwrap_or_else(|e| e.into_inner());
    format!(r#"{{"items":{},"playing":{playing}}}"#, to_json(&q))
}

pub fn is_empty() -> bool {
    QUEUE.lock().map(|q| q.is_empty()).unwrap_or(true)
}

/// Add at the end, or first (`next`). Returns the queue length. The title is looked up on a
/// worker thread; `notify(title, len)` runs once it's known (message on the TV).
pub fn add(id: &str, next: bool, notify: fn(&str, usize)) -> usize {
    let item = Item {
        id: id.to_string(),
        title: "YouTube video".into(),
        channel: String::new(),
        thumb: format!("https://i.ytimg.com/vi/{id}/mqdefault.jpg"),
    };
    let len = edit(|q| {
        if q.len() >= MAX_ITEMS {
            q.pop();
        }
        if next {
            q.insert(0, item);
        } else {
            q.push(item);
        }
        q.len()
    });
    let id = id.to_string();
    std::thread::spawn(move || {
        let info = info(&id);
        let title = edit(|q| {
            for i in q.iter_mut().filter(|i| i.id == id) {
                if let Some((t, c)) = &info {
                    i.title = t.clone();
                    i.channel = c.clone();
                }
            }
            q.iter()
                .find(|i| i.id == id)
                .map(|i| i.title.clone())
                .unwrap_or_default()
        });
        notify(&title, len);
    });
    len
}

/// Remove and return item `i`.
pub fn take(i: usize) -> Option<Item> {
    edit(|q| (i < q.len()).then(|| q.remove(i)))
}

pub fn up(i: usize) {
    edit(|q| {
        if i > 0 && i < q.len() {
            q.swap(i - 1, i);
        }
    });
}

pub fn clear() {
    edit(|q| q.clear());
}

/// Title + channel from hub-server (plain HTTP on the home network; https servers: no titles).
fn info(id: &str) -> Option<(String, String)> {
    let conf = hub_config::load();
    let rest = conf.server.url.strip_prefix("http://")?;
    let host = rest.split('/').next()?;
    let addr = host.to_socket_addrs().ok()?.next()?;
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(10))).ok()?;
    write!(
        s,
        "GET /api/youtube/info/{id} HTTP/1.0\r\nHost: {host}\r\nx-hub-key: {}\r\nConnection: close\r\n\r\n",
        conf.server_key()
    )
    .ok()?;
    let mut buf = Vec::new();
    s.take(16 * 1024).read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let (head, body) = text.split_once("\r\n\r\n")?;
    if !head.starts_with("HTTP/1.1 200") && !head.starts_with("HTTP/1.0 200") {
        return None;
    }
    let mut lines = body.lines();
    let title = lines.next()?.trim().to_string();
    let channel = lines.next().unwrap_or("").trim().to_string();
    (!title.is_empty()).then_some((title, channel))
}

/// Local socket for Rust-HUB: `pop` -> `<id>\t<title>` of the first item (removed), or "".
pub fn spawn_socket() {
    let _ = std::fs::remove_file(SOCKET);
    let Ok(listener) = UnixListener::bind(SOCKET) else {
        eprintln!("hub-remote: can't open {SOCKET}");
        return;
    };
    save(&[]);
    std::thread::spawn(move || {
        for mut conn in listener.incoming().flatten() {
            let _ = conn.set_read_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            let Ok(c) = conn.try_clone() else { continue };
            if BufReader::new(c.take(64)).read_line(&mut line).is_err() {
                continue;
            }
            let answer = match line.trim() {
                "pop" => take(0)
                    .map(|i| format!("{}\t{}", i.id, i.title.replace('\t', " ")))
                    .unwrap_or_default(),
                _ => String::new(),
            };
            let _ = writeln!(conn, "{answer}");
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_is_escaped() {
        let i = Item {
            id: "abc".into(),
            title: "A \"quote\" \\ and\nline".into(),
            channel: String::new(),
            thumb: String::new(),
        };
        assert_eq!(
            to_json(&[i]),
            r#"[{"id":"abc","title":"A \"quote\" \\ and\u000aline","channel":"","thumb":""}]"#
        );
    }
}
