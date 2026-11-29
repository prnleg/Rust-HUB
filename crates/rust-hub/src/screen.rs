//! Screen size: the UI is designed at 1280x720 logical px and scaled to the TV's mode (1.5 at
//! 1080p, 1.0 at 720p, 0.8 at 1024x768). The mode comes from the connected HDMI/DSI connector
//! (first mode = the TV's preferred one, or the fallback list when the TV didn't answer at boot).

const DESIGN: (f32, f32) = (1280.0, 720.0);

/// "1920x1080" of the connected output, read from sysfs.
pub fn connected_mode() -> Option<(u32, u32)> {
    let mut dirs: Vec<_> = std::fs::read_dir("/sys/class/drm")
        .ok()?
        .flatten()
        .collect();
    dirs.sort_by_key(|d| d.file_name());
    dirs.iter().find_map(|d| {
        let p = d.path();
        let status = std::fs::read_to_string(p.join("status")).ok()?;
        if status.trim() != "connected" {
            return None;
        }
        parse_mode(
            std::fs::read_to_string(p.join("modes"))
                .ok()?
                .lines()
                .next()?,
        )
    })
}

fn parse_mode(line: &str) -> Option<(u32, u32)> {
    let (w, h) = line.trim().split_once('x')?;
    let h: String = h.chars().take_while(char::is_ascii_digit).collect();
    Some((w.parse().ok()?, h.parse().ok()?))
}

/// Scale that fits the 1280x720 design into `w`x`h` (two decimals, 0.5..3).
pub fn scale_for(w: u32, h: u32) -> f32 {
    let s = (w as f32 / DESIGN.0).min(h as f32 / DESIGN.1);
    ((s * 100.0).round() / 100.0).clamp(0.5, 3.0)
}

/// On the TV (linuxkms), unless SLINT_SCALE_FACTOR is set by hand: scale to the screen's mode.
/// Called first thing in main, before any thread exists.
pub fn auto_scale() {
    if std::env::var("SLINT_BACKEND").as_deref() != Ok("linuxkms")
        || std::env::var_os("SLINT_SCALE_FACTOR").is_some()
    {
        return;
    }
    let Some((w, h)) = connected_mode() else {
        return;
    };
    let s = scale_for(w, h);
    eprintln!("screen: {w}x{h}, scale {s}");
    // SAFETY: single-threaded here (start of main, before Slint or any worker thread).
    unsafe { std::env::set_var("SLINT_SCALE_FACTOR", s.to_string()) };
}

/// Settings value: "1920x1080 · A to read the TV again".
pub fn describe() -> String {
    match connected_mode() {
        Some((w, h)) => format!("{w}x{h} · A to read the TV again"),
        None => "Unknown · A to read the TV again".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales() {
        assert_eq!(scale_for(1920, 1080), 1.5);
        assert_eq!(scale_for(1280, 720), 1.0);
        assert_eq!(scale_for(1024, 768), 0.8);
        assert_eq!(scale_for(3840, 2160), 3.0);
        assert_eq!(parse_mode("1920x1080i"), Some((1920, 1080)));
        assert_eq!(parse_mode("1024x768"), Some((1024, 768)));
        assert_eq!(parse_mode("bad"), None);
    }
}
