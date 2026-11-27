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
