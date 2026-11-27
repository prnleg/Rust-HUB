//! Status bar checks on a background thread: PC (Sunshine), hub-server, power.
//! Cheap: two TCP connects with a 1 s timeout + one vcgencmd call, every 20 s.

use std::net::{SocketAddr, TcpStream};
use std::time::Duration;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Status {
    pub pc: bool,
    pub server: bool,
    /// Under-voltage right now (vcgencmd get_throttled bit 0).
    pub low_power: bool,
}

const EVERY: Duration = Duration::from_secs(20);

fn reachable(addr: &str) -> bool {
    use std::net::ToSocketAddrs;
    addr.to_socket_addrs()
        .ok()
        .and_then(|mut a| a.next())
        .is_some_and(|a: SocketAddr| TcpStream::connect_timeout(&a, Duration::from_secs(1)).is_ok())
}

/// Sunshine on the gaming PC (games.pc_host), if one is configured.
fn pc_addr() -> Option<String> {
    let h = &crate::cfg().games.pc_host;
    (!h.is_empty()).then(|| format!("{h}:47989"))
}

/// hub-server's host:port (from server.url).
fn server_addr() -> String {
    let u = &crate::cfg().server.url;
    let rest = u.split("://").nth(1).unwrap_or(u);
    rest.split('/').next().unwrap_or(rest).to_string()
}

fn low_power() -> bool {
    std::process::Command::new("vcgencmd")
        .arg("get_throttled")
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| {
            s.trim()
                .strip_prefix("throttled=0x")
                .and_then(|h| u32::from_str_radix(h, 16).ok())
        })
        .is_some_and(|v| v & 1 != 0)
}

pub fn check() -> Status {
    Status {
        pc: pc_addr().is_some_and(|a| reachable(&a)),
        server: reachable(&server_addr()),
        low_power: low_power(),
    }
}

/// Calls `send` with a fresh status now and every 20 s (only when it changed).
pub fn spawn(send: impl Fn(Status) + Send + 'static) {
    std::thread::Builder::new()
        .name("status".into())
        .spawn(move || {
            let mut last: Option<Status> = None;
            loop {
                let s = check();
                if last != Some(s) {
                    send(s);
                    last = Some(s);
                }
                std::thread::sleep(EVERY);
            }
        })
        .expect("spawn status thread");
}
