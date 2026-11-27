//! Status bar checks on a background thread: PC (Sunshine), home server (Stremio), Pi power.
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

const PC: &str = "192.168.15.8:47989"; // Sunshine HTTP
const SERVER: &str = "192.168.15.3:11470"; // stremio-server (hub-server later)
const EVERY: Duration = Duration::from_secs(20);

fn reachable(addr: &str) -> bool {
    addr.parse::<SocketAddr>()
        .is_ok_and(|a| TcpStream::connect_timeout(&a, Duration::from_secs(1)).is_ok())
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
        pc: reachable(PC),
        server: reachable(SERVER),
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
