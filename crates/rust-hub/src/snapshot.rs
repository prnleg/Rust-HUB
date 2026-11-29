//! Headless screenshots: `rust-hub --snapshot out.png [actions...]`
//! Renders with Slint's software renderer (no window, no screen access needed) at 1280x720,
//! after replaying actions like `down right right select`. Used to review the UI remotely.

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use slint::Rgb8Pixel;
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter};
use slint::{PhysicalSize, PlatformError};

const W: u32 = 1280;
const H: u32 = 720;

/// `rust-hub --splash "Title" "Text" "Hint"`: draw a full-screen card into the Linux framebuffer
/// (RGB565, at the framebuffer's own size: 1920x1080, 1280x720, ...) while another app takes over
/// the screen, then exit.
/// `HUB_SPLASH_OUT=file.png` writes a PNG instead (to review on the Mac).
pub fn splash(title: &str, text: &str, hint: &str) -> Result<(), String> {
    use slint::ComponentHandle;
    let png_out = std::env::var("HUB_SPLASH_OUT").ok();
    // Framebuffer size and line length in bytes (sysfs); PNG review: 1920x1080.
    let fb = |f: &str| std::fs::read_to_string(format!("/sys/class/graphics/fb0/{f}")).ok();
    let (w, h) = png_out
        .is_none()
        .then(|| fb("virtual_size"))
        .flatten()
        .and_then(|v| {
            let (a, b) = v.trim().split_once(',')?;
            Some((a.parse::<u32>().ok()?, b.parse::<u32>().ok()?))
        })
        .filter(|&(w, h)| w > 0 && h > 0)
        .unwrap_or((1920, 1080));
    let stride = fb("stride")
        .and_then(|v| v.trim().parse::<usize>().ok())
        .filter(|&s| s >= w as usize * 2)
        .unwrap_or(w as usize * 2);
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    let now = Rc::new(Cell::new(Duration::ZERO));
    slint::platform::set_platform(Box::new(SnapPlatform {
        window: window.clone(),
        now: now.clone(),
    }))
    .map_err(|e| e.to_string())?;
    window.dispatch_event(slint::platform::WindowEvent::ScaleFactorChanged {
        scale_factor: crate::screen::scale_for(w, h),
    });
    window.set_size(PhysicalSize::new(w, h));
    let ui = crate::AppWindow::new().map_err(|e| e.to_string())?;
    crate::skin::use_skin(
        &ui,
        &crate::skin::current_id(&crate::settings::Prefs::load().skin),
    );
    ui.set_intro(false);
    ui.set_splash_title(title.into());
    ui.set_splash_text(text.into());
    ui.set_splash_hint(hint.into());
    ui.show().map_err(|e| e.to_string())?;
    for _ in 0..20 {
        now.set(now.get() + Duration::from_millis(50));
        slint::platform::update_timers_and_animations();
    }
    window.request_redraw();
    if let Some(out) = png_out {
        let mut buf = vec![Rgb8Pixel { r: 0, g: 0, b: 0 }; (w * h) as usize];
        window.draw_if_needed(|r| {
            r.render(&mut buf, w as usize);
        });
        let file = std::io::BufWriter::new(std::fs::File::create(&out).map_err(|e| e.to_string())?);
        let mut enc = png::Encoder::new(file, w, h);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut wr = enc.write_header().map_err(|e| e.to_string())?;
        let bytes: Vec<u8> = buf.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        wr.write_image_data(&bytes).map_err(|e| e.to_string())?;
        return Ok(());
    }
    use slint::platform::software_renderer::Rgb565Pixel;
    let mut buf = vec![Rgb565Pixel(0); (w * h) as usize];
    window.draw_if_needed(|r| {
        r.render(&mut buf, w as usize);
    });
    // Rows padded to the framebuffer's line length.
    let mut bytes = vec![0u8; stride * h as usize];
    for (y, row) in buf.chunks(w as usize).enumerate() {
        for (x, p) in row.iter().enumerate() {
            bytes[y * stride + x * 2..][..2].copy_from_slice(&p.0.to_le_bytes());
        }
    }
    std::fs::write("/dev/fb0", bytes).map_err(|e| format!("/dev/fb0: {e}"))
}

struct SnapPlatform {
    window: Rc<MinimalSoftwareWindow>,
    now: Rc<Cell<Duration>>,
}

impl Platform for SnapPlatform {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, PlatformError> {
        Ok(self.window.clone())
    }
    fn duration_since_start(&self) -> Duration {
        self.now.get()
    }
}

pub struct Snapshot {
    window: Rc<MinimalSoftwareWindow>,
    now: Rc<Cell<Duration>>,
}

impl Snapshot {
    /// Must be called before any Slint component is created.
    pub fn install() -> Self {
        let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
        window.set_size(PhysicalSize::new(W, H));
        let now = Rc::new(Cell::new(Duration::ZERO));
        slint::platform::set_platform(Box::new(SnapPlatform {
            window: window.clone(),
            now: now.clone(),
        }))
        .expect("platform already set");
        Self { window, now }
    }

    /// Advance the fake clock so animations finish.
    pub fn settle(&self) {
        for _ in 0..20 {
            self.now.set(self.now.get() + Duration::from_millis(50));
            slint::platform::update_timers_and_animations();
        }
    }

    pub fn save(&self, path: &str) -> std::io::Result<()> {
        self.settle();
        let mut buf = vec![Rgb8Pixel { r: 0, g: 0, b: 0 }; (W * H) as usize];
        self.window.request_redraw();
        self.window.draw_if_needed(|r| {
            r.render(&mut buf, W as usize);
        });
        let file = std::io::BufWriter::new(std::fs::File::create(path)?);
        let mut enc = png::Encoder::new(file, W, H);
        enc.set_color(png::ColorType::Rgb);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header()?;
        let bytes: Vec<u8> = buf.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
        w.write_image_data(&bytes)?;
        Ok(())
    }
}
