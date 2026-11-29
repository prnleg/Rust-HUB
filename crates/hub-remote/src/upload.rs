//! Game files from the phone ("Add games"): streamed to `<games.roms_dir>/<system>/<name>`.
//! Only known system folders, plain file names with a game extension, up to 1 GB, and only when
//! the disk keeps at least 1 GB free. Written to `.part` first, renamed when complete.

use std::io::{Read, Write};
use std::path::PathBuf;

const MAX: u64 = 1 << 30;
const SYSTEMS: [&str; 11] = [
    "snes",
    "nes",
    "megadrive",
    "gba",
    "gbc",
    "gb",
    "psx",
    "mastersystem",
    "gamegear",
    "arcade",
    "bios",
];
const EXTS: [&str; 22] = [
    "sfc", "smc", "nes", "fds", "unf", "md", "gen", "smd", "bin", "gba", "gbc", "gb", "cue", "chd",
    "pbp", "m3u", "img", "iso", "sms", "gg", "zip", "rom",
];

fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|p| {
        let (k, v) = p.split_once('=')?;
        (k == key).then(|| percent_decode(v))
    })
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                let h = std::str::from_utf8(&b[i + 1..i + 3]).ok();
                match h.and_then(|h| u8::from_str_radix(h, 16).ok()) {
                    Some(v) => {
                        out.push(v);
                        i += 3;
                    }
                    None => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).to_string()
}

/// A safe file name or None: no paths, no hidden files, a known extension.
fn clean_name(name: &str) -> Option<String> {
    let n = name.trim();
    if n.is_empty()
        || n.len() > 180
        || n.starts_with('.')
        || n.contains(['/', '\\', '\0'])
        || n.chars().any(char::is_control)
    {
        return None;
    }
    let ext = n.rsplit_once('.')?.1.to_ascii_lowercase();
    EXTS.contains(&ext.as_str()).then(|| n.to_string())
}

fn free_bytes(dir: &std::path::Path) -> u64 {
    // statvfs via `df` (std has no statvfs): available KiB on the line after the header.
    std::process::Command::new("df")
        .args(["-Pk", "--"])
        .arg(dir)
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .nth(1)?
                .split_whitespace()
                .nth(3)?
                .parse::<u64>()
                .ok()
        })
        .map_or(0, |kb| kb * 1024)
}

pub fn save(query: &str, body: &mut impl Read, len: u64) -> Result<String, String> {
    let system = query_value(query, "system").unwrap_or_default();
    if !SYSTEMS.contains(&system.as_str()) {
        return Err("Unknown console".into());
    }
    let name = query_value(query, "name")
        .and_then(|n| clean_name(&n))
        .ok_or("Not a game file name")?;
    if len == 0 || len > MAX {
        return Err("The file must be up to 1 GB".into());
    }
    let dir: PathBuf = hub_config::load().games.roms_dir.join(&system);
    if !dir.is_dir() {
        return Err("Games folder missing (run the installer)".into());
    }
    if free_bytes(&dir) < len + MAX {
        return Err("Not enough free space on the TV box".into());
    }
    let part = dir.join(format!(".{name}.part"));
    let mut f = std::fs::File::create(&part).map_err(|e| e.to_string())?;
    let mut left = len;
    let mut buf = vec![0u8; 64 * 1024];
    while left > 0 {
        let want = buf.len().min(left as usize);
        let n = match body.read(&mut buf[..want]) {
            Ok(0) | Err(_) => {
                let _ = std::fs::remove_file(&part);
                return Err("Upload interrupted".into());
            }
            Ok(n) => n,
        };
        if f.write_all(&buf[..n]).is_err() {
            let _ = std::fs::remove_file(&part);
            return Err("Couldn't write the file".into());
        }
        left -= n as u64;
    }
    drop(f);
    std::fs::rename(&part, dir.join(&name)).map_err(|e| e.to_string())?;
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names() {
        assert_eq!(
            clean_name("Super Mario World (USA).sfc").as_deref(),
            Some("Super Mario World (USA).sfc")
        );
        assert_eq!(clean_name("../../etc/passwd"), None);
        assert_eq!(clean_name(".hidden.sfc"), None);
        assert_eq!(clean_name("game.exe"), None);
        assert_eq!(
            percent_decode("Super%20Mario+W%C3%B6rld"),
            "Super Mario Wörld"
        );
    }
}
