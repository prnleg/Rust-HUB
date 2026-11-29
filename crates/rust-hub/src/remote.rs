//! Commands from the phone remote (`hub-remote`, port 8080) on a local socket, one line each:
//! `key <action>`, `text <search>`, `youtube <video id> [title]`, `toast <message>`.

use std::io::{BufRead, BufReader};
use std::os::unix::net::UnixListener;

use crate::nav::Action;
use crate::{App, AppWindow, Msg, demo};

const SOCKET: &str = "/tmp/rust-hub.sock";

pub fn spawn(weak: slint::Weak<AppWindow>) {
    let _ = std::fs::remove_file(SOCKET);
    let Ok(listener) = UnixListener::bind(SOCKET) else {
        eprintln!("remote: can't listen on {SOCKET}");
        return;
    };
    std::thread::Builder::new()
        .name("remote".into())
        .spawn(move || {
            for conn in listener.incoming().flatten() {
                for line in BufReader::new(conn).lines().map_while(Result::ok) {
                    if let Ok(mut q) = crate::INBOX.lock() {
                        q.push(Msg::Remote(line));
                    }
                    let _ = weak.upgrade_in_event_loop(|ui| ui.invoke_inbox());
                }
            }
        })
        .expect("spawn remote thread");
}

impl App {
    pub fn on_remote(&mut self, ui: &AppWindow, line: String) {
        let (cmd, arg) = line.split_once(' ').unwrap_or((line.as_str(), ""));
        match cmd {
            "key" => {
                if let Some(a) = Action::parse(arg.trim()) {
                    self.on_action(ui, a);
                }
            }
            "text" => self.remote_search(ui, arg.trim()),
            // From hub-home-button (e.g. "phone connected, controller disconnected").
            "toast" => {
                let t: String = arg.trim().chars().take(160).collect();
                if !t.is_empty() {
                    self.show_toast(ui, t);
                }
            }
            "youtube" => {
                if self.saver.active {
                    self.wake(ui);
                }
                // "youtube <id> [title]"
                let (id, title) = arg.trim().split_once(' ').unwrap_or((arg.trim(), ""));
                let item = demo::Item {
                    id: id.to_string(),
                    kind: "youtube".into(),
                    title: if title.trim().is_empty() {
                        "YouTube video".into()
                    } else {
                        title.trim().to_string()
                    },
                    ..Default::default()
                };
                self.play_youtube(ui, &item);
            }
            _ => {}
        }
    }

    /// Typed on the phone: open the Search tab with that text.
    fn remote_search(&mut self, ui: &AppWindow, text: &str) {
        if text.is_empty() {
            return;
        }
        if self.saver.active {
            self.wake(ui);
        }
        if self.np.open {
            self.np_close(ui);
        }
        if self.details.is_some() {
            self.close_details(ui);
        }
        let Some(t) = self.search_tab() else { return };
        if self.nav.tab != t {
            self.nav.tab = t;
            self.load_tab(ui);
        }
        self.nav.in_tabs = false;
        self.search_restore(ui, &text.to_lowercase());
        self.sync(ui);
    }
}

/// Take the first video of the phone's YouTube queue (hub-remote): (id, title).
pub fn queue_pop() -> Option<(String, String)> {
    use std::io::{BufRead, BufReader, Write};
    let mut s = std::os::unix::net::UnixStream::connect("/run/hub-remote/queue.sock").ok()?;
    s.set_read_timeout(Some(std::time::Duration::from_secs(2)))
        .ok()?;
    s.write_all(b"pop\n").ok()?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).ok()?;
    let (id, title) = line.trim_end().split_once('\t')?;
    (!id.is_empty()).then(|| (id.to_string(), title.to_string()))
}
