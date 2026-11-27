//! Screensaver: fade to black, slideshow of backdrops with clock + temperature, then fully black.

use std::time::Duration;

use slint::{ComponentHandle, Timer, TimerMode};

use crate::*;

/// Screensaver fade and slide length (idle times: Settings, see settings.rs).
pub(crate) const SAVER_FADE: Duration = Duration::from_millis(3000);
pub(crate) const SAVER_SLIDE: Duration = Duration::from_secs(20);

/// Screensaver state: fade to black, then a slideshow of backdrops with clock + temperature.
pub struct Saver {
    pub(crate) active: bool,
    pub(crate) last_input: std::time::Instant,
    pub(crate) after: Duration,
    /// (wall image path, title), shuffled
    pub(crate) slides: Vec<(String, String)>,
    pub(crate) idx: usize,
    pub(crate) use_b: bool,
    pub(crate) want: Option<String>,
    pub(crate) timer: Timer,
    /// Idle time before going fully black (slideshow and clock off, images freed).
    pub(crate) dark_after: Duration,
    pub(crate) dark: bool,
}

impl App {
    pub(crate) fn saver_due(&self) -> bool {
        !self.saver.active && self.saver.last_input.elapsed() >= self.saver.after
    }

    pub(crate) fn dark_due(&self) -> bool {
        self.saver.active
            && !self.saver.dark
            && self.saver.last_input.elapsed() >= self.saver.dark_after
    }

    /// Long idle: plain black screen, nothing animating, slide images released.
    pub(crate) fn go_dark(&mut self, ui: &AppWindow) {
        self.saver.dark = true;
        self.saver.want = None;
        self.saver.timer.stop();
        ui.set_saver_dark(true);
        let weak = ui.as_weak();
        // Free the two backdrops once the fade-out is over.
        Timer::single_shot(Duration::from_secs(4), move || {
            if let Some(ui) = weak.upgrade()
                && ui.get_saver_dark()
            {
                ui.set_saver_a(slint::Image::default());
                ui.set_saver_b(slint::Image::default());
            }
        });
    }

    pub(crate) fn start_saver(&mut self, ui: &AppWindow) {
        self.saver.active = true;
        ui.set_saver(true);
        // Backdrops of everything on the Home/Movies/Series pages, shuffled.
        let mut slides: Vec<(String, String)> = Vec::new();
        for t in &self.tabs {
            if let demo::Page::Media(rows) = &t.page {
                for it in rows.iter().flat_map(|r| &r.items) {
                    if let Some(h) = &it.hero {
                        let wall = h.replacen("/img/hero/", "/img/wall/", 1);
                        if !slides.iter().any(|(p, _)| *p == wall) {
                            slides.push((wall, it.title.clone()));
                        }
                    }
                }
            }
        }
        let mut seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos() as u64)
            .unwrap_or(1)
            | 1;
        for i in (1..slides.len()).rev() {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            slides.swap(i, (seed % (i as u64 + 1)) as usize);
        }
        self.saver.slides = slides;
        self.saver.idx = 0;
        // First slide once the screen is black.
        let l = self.hero_loader.clone();
        let first = self.saver.slides.first().map(|(p, _)| p.clone());
        self.saver.want = first.clone();
        if let (Some(l), Some(p)) = (l, first) {
            self.saver
                .timer
                .start(TimerMode::SingleShot, SAVER_FADE, move || l.request(&p));
        }
    }

    pub(crate) fn wake(&mut self, ui: &AppWindow) {
        self.saver.active = false;
        self.saver.want = None;
        self.saver.timer.stop();
        self.saver.last_input = std::time::Instant::now();
        self.saver.dark = false;
        ui.set_saver_dark(false);
        ui.set_saver(false);
        ui.set_saver_show(false);
    }

    /// A screensaver backdrop arrived: crossfade to it, queue the next one.
    pub(crate) fn wall_ready(&mut self, ui: &AppWindow, path: String, img: slint::Image) {
        if !self.saver.active || self.saver.want.as_deref() != Some(path.as_str()) {
            return;
        }
        let title = self
            .saver
            .slides
            .get(self.saver.idx)
            .map(|(_, t)| t.clone())
            .unwrap_or_default();
        self.saver.use_b = !self.saver.use_b;
        if self.saver.use_b {
            ui.set_saver_b(img);
        } else {
            ui.set_saver_a(img);
        }
        ui.set_saver_use_b(self.saver.use_b);
        ui.set_saver_title(title.into());
        ui.set_saver_show(true);
        if self.saver.slides.is_empty() {
            return;
        }
        self.saver.idx = (self.saver.idx + 1) % self.saver.slides.len();
        let next = self.saver.slides[self.saver.idx].0.clone();
        self.saver.want = Some(next.clone());
        if let Some(l) = self.hero_loader.clone() {
            self.saver
                .timer
                .start(TimerMode::SingleShot, SAVER_SLIDE, move || l.request(&next));
        }
    }
}
