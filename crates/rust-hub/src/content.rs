//! Talking to hub-server: home rows (JSON) and images (JPEG, already sized for the TV).
//! Network + JPEG decode run on worker threads; results are handed to the UI thread.

use std::sync::{Arc, Mutex, mpsc};

use slint::{Rgb8Pixel, SharedPixelBuffer};

pub fn server_url() -> String {
    std::env::var("HUB_SERVER").unwrap_or_else(|_| "http://192.168.15.3:7070".into())
}

fn get(url: &str) -> Result<Vec<u8>, String> {
    let mut resp = ureq::get(url).call().map_err(|e| format!("{url}: {e}"))?;
    resp.body_mut()
        .with_config()
        .limit(20 * 1024 * 1024)
        .read_to_vec()
        .map_err(|e| format!("{url}: {e}"))
}

pub fn fetch_home(base: &str) -> Result<hub_protocol::Home, String> {
    let bytes = get(&format!("{base}/api/home"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("home json: {e}"))
}

pub fn fetch_meta(base: &str, kind: &str, id: &str) -> Result<hub_protocol::Meta, String> {
    let bytes = get(&format!("{base}/api/meta/{kind}/{id}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("meta json: {e}"))
}

pub fn fetch_streams(base: &str, kind: &str, id: &str) -> Result<hub_protocol::Streams, String> {
    let bytes = get(&format!("{base}/api/streams/{kind}/{id}"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("streams json: {e}"))
}

pub fn fetch_weather(base: &str) -> Result<hub_protocol::Weather, String> {
    let bytes = get(&format!("{base}/api/weather"))?;
    serde_json::from_slice(&bytes).map_err(|e| format!("weather json: {e}"))
}

/// A decoded image, ready to become a `slint::Image` on the UI thread.
pub struct Decoded {
    pub path: String,
    pub buf: SharedPixelBuffer<Rgb8Pixel>,
    /// Average colour (for gradients while/where images aren't shown).
    pub avg: [u8; 3],
}

pub fn load(base: &str, path: &str) -> Result<Decoded, String> {
    let bytes = get(&format!("{base}{path}"))?;
    let img = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg)
        .map_err(|e| format!("{path}: {e}"))?
        .to_rgb8();
    let (w, h) = img.dimensions();
    let raw = img.as_raw();
    let (mut sum, mut n) = ([0u64; 3], 0u64);
    for px in raw.chunks_exact(3).step_by(16) {
        for c in 0..3 {
            sum[c] += px[c] as u64;
        }
        n += 1;
    }
    let avg = if n == 0 {
        [40, 40, 48]
    } else {
        sum.map(|s| (s / n) as u8)
    };
    Ok(Decoded {
        path: path.to_string(),
        buf: SharedPixelBuffer::clone_from_slice(raw, w, h),
        avg,
    })
}

/// A small pool of worker threads fetching + decoding images.
#[derive(Clone)]
pub struct Loader {
    tx: mpsc::Sender<String>,
}

impl Loader {
    pub fn spawn(
        name: &str,
        base: String,
        threads: usize,
        done: impl Fn(Result<Decoded, String>) + Send + Sync + 'static,
    ) -> Self {
        let (tx, rx) = mpsc::channel::<String>();
        let rx = Arc::new(Mutex::new(rx));
        let done = Arc::new(done);
        for i in 0..threads {
            let (rx, done, base) = (rx.clone(), done.clone(), base.clone());
            std::thread::Builder::new()
                .name(format!("{name}-{i}"))
                .spawn(move || {
                    loop {
                        let Ok(path) = rx.lock().map(|r| r.recv()) else {
                            return;
                        };
                        let Ok(path) = path else { return };
                        done(load(&base, &path).map_err(|e| format!("{path}|{e}")));
                    }
                })
                .expect("spawn loader");
        }
        Self { tx }
    }

    pub fn request(&self, path: &str) {
        let _ = self.tx.send(path.to_string());
    }
}
