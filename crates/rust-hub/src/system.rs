//! Handing the screen to other apps (player, Games, AirPlay) and power actions, via systemd.

use slint::{ComponentHandle, SharedString, TimerMode};

use crate::*;

impl App {
    /// Power actions: fade to black with a message, then ask systemd.
    pub(crate) fn power(&self, ui: &AppWindow, act: demo::PowerAction, label: &str) {
        ui.set_launching(format!("{label}…").into());
        let weak = ui.as_weak();
        self.launch_timer.start(
            TimerMode::SingleShot,
            std::time::Duration::from_millis(650),
            move || {
                let Some(ui) = weak.upgrade() else { return };
                let args: &[&str] = match act {
                    demo::PowerAction::RestartHub => &["restart", "--no-block", "rust-hub.service"],
                    demo::PowerAction::Reboot => &["reboot"],
                    demo::PowerAction::Shutdown => &["poweroff"],
                };
                if let Err(e) = systemctl(args) {
                    ui.set_launching(SharedString::new());
                    ui.set_toast(e.into());
                }
            },
        );
    }

    /// Fade to black with "Opening X…", then hand the screen over.
    pub(crate) fn launch(&self, ui: &AppWindow, service: &str, title: &str) {
        // Come back to the same tab / card afterwards (the player writes its own, richer file).
        if service != "hub-player.service" {
            let ret = serde_json::json!({
                "tab": self.nav.tab, "row": self.nav.row,
                "col": self.nav.cols.get(self.nav.row).copied().unwrap_or(0),
            });
            let _ = std::fs::write(crate::details::RETURN_FILE, ret.to_string());
        }
        let service = service.to_string();
        ui.set_launching(format!("Opening {title}…").into());
        let weak = ui.as_weak();
        self.launch_timer.start(
            TimerMode::SingleShot,
            std::time::Duration::from_millis(650),
            move || {
                let Some(ui) = weak.upgrade() else { return };
                if let Err(e) = start_service(&service) {
                    ui.set_launching(SharedString::new());
                    ui.set_toast(e.into());
                }
            },
        );
    }
}

/// Hand the screen to another app. Its unit `Conflicts=` with rust-hub.service, so systemd stops us.
pub(crate) fn start_service(service: &str) -> Result<(), String> {
    systemctl(&["start", "--no-block", service])
}

/// `sudo -n systemctl ...` (the service user has passwordless sudo). Blanks the text console first: it shows
/// for a moment between us and the next app. tty0 = whichever console is on screen (needs group tty).
#[cfg(feature = "tv")]
pub(crate) fn systemctl(args: &[&str]) -> Result<(), String> {
    use std::io::Write;
    for tty in ["/dev/tty0", "/dev/tty1"] {
        if let Ok(mut f) = std::fs::OpenOptions::new().write(true).open(tty) {
            // clear screen, cursor home, hide cursor
            let _ = f.write_all(b"\x1b[2J\x1b[H\x1b[?25l");
        }
    }
    let ok = std::process::Command::new("sudo")
        .arg("-n")
        .arg("systemctl")
        .args(args)
        .status()
        .is_ok_and(|s| s.success());
    if ok {
        Ok(())
    } else {
        Err(format!("Could not run systemctl {}", args.join(" ")))
    }
}

#[cfg(not(feature = "tv"))]
pub(crate) fn systemctl(args: &[&str]) -> Result<(), String> {
    Err(format!(
        "Would run: systemctl {} (on the Pi)",
        args.join(" ")
    ))
}
