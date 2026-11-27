//! Images sized for the TV, so the Pi never scales or blends.
//! - poster: 192x288 JPEG
//! - hero:   1920x450 JPEG, darkened, with left and bottom fades into the UI background baked in.
//!
//! Key = base64url(source URL); results cached on disk by sha256.

use std::path::PathBuf;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD as B64;
use image::{DynamicImage, Rgb, RgbImage, imageops::FilterType};
use sha2::{Digest, Sha256};

use crate::AppState;
use hub_protocol::{HERO_H, HERO_W, POSTER_H, POSTER_W, WALL_H, WALL_W};

/// UI background (Theme.bg in app.slint).
const BG: [f32; 3] = [14.0, 15.0, 18.0];
const MAX_SOURCE_BYTES: usize = 15 * 1024 * 1024;

#[derive(Clone, Copy)]
pub enum Kind {
    Poster,
    Hero,
    /// Screensaver backdrop.
    Wall,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "poster" => Some(Self::Poster),
            "hero" => Some(Self::Hero),
            "wall" => Some(Self::Wall),
            _ => None,
        }
    }
    fn name(self) -> &'static str {
        match self {
            Self::Poster => "poster",
            Self::Hero => "hero",
            Self::Wall => "wall",
        }
    }
}

/// Server-relative path for a source image URL.
pub fn path(kind: Kind, source_url: &str) -> String {
    format!("/img/{}/{}", kind.name(), B64.encode(source_url))
}

fn cache_file(st: &AppState, kind: Kind, url: &str) -> PathBuf {
    let h = Sha256::digest(format!("v4:{}:{url}", kind.name()).as_bytes());
    let hex: String = h.iter().take(16).map(|b| format!("{b:02x}")).collect();
    st.cache_dir.join("img").join(format!("{hex}.jpg"))
}

pub async fn get(st: &AppState, kind: Kind, key: &str) -> Result<Vec<u8>, String> {
    let url = String::from_utf8(B64.decode(key).map_err(|e| e.to_string())?)
        .map_err(|e| e.to_string())?;
    if !url.starts_with("https://") && !url.starts_with("http://") {
        return Err("bad url".into());
    }
    let file = cache_file(st, kind, &url);
    if let Ok(b) = tokio::fs::read(&file).await {
        return Ok(b);
    }

    let resp = st.http.get(&url).send().await.map_err(|e| e.to_string())?;
    if !resp.status().is_success() {
        return Err(format!("HTTP {}", resp.status()));
    }
    let src = resp.bytes().await.map_err(|e| e.to_string())?;
    if src.len() > MAX_SOURCE_BYTES {
        return Err("source too big".into());
    }

    let _permit = st.img_jobs.acquire().await.map_err(|e| e.to_string())?;
    let out = tokio::task::spawn_blocking(move || render(kind, &src))
        .await
        .map_err(|e| e.to_string())??;
    let tmp = file.with_extension("tmp");
    if tokio::fs::write(&tmp, &out).await.is_ok() {
        let _ = tokio::fs::rename(&tmp, &file).await;
    }
    Ok(out)
}

fn render(kind: Kind, src: &[u8]) -> Result<Vec<u8>, String> {
    let img = image::load_from_memory(src).map_err(|e| e.to_string())?;
    let rgb = match kind {
        Kind::Poster => round_corners(
            img.resize_to_fill(POSTER_W, POSTER_H, FilterType::Triangle)
                .to_rgb8(),
            12.0,
        ),
        Kind::Hero => hero(&img),
        Kind::Wall => wall(&img),
    };
    let mut out = Vec::new();
    let mut enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 82);
    enc.encode_image(&rgb).map_err(|e| e.to_string())?;
    Ok(out)
}

/// Paint the corners outside a rounded rectangle with the UI background (anti-aliased).
/// 12 px at 1.5x = the 8 px card radius in app.slint.
fn round_corners(mut img: RgbImage, r: f32) -> RgbImage {
    let (w, h) = img.dimensions();
    let ri = r.ceil() as u32;
    for y in 0..ri.min(h) {
        for x in 0..ri.min(w) {
            for (px, py) in [
                (x, y),
                (w - 1 - x, y),
                (x, h - 1 - y),
                (w - 1 - x, h - 1 - y),
            ] {
                let dx = r - (x as f32 + 0.5);
                let dy = r - (y as f32 + 0.5);
                let d = (dx * dx + dy * dy).sqrt() - r; // >0 outside the arc
                let t = (d + 0.5).clamp(0.0, 1.0); // 1 = fully background
                if t > 0.0 {
                    let p = img.get_pixel_mut(px, py);
                    for c in 0..3 {
                        p.0[c] = (p.0[c] as f32 * (1.0 - t) + BG[c] * t).round() as u8;
                    }
                }
            }
        }
    }
    img
}

/// Screensaver backdrop: full picture, darkened, with the bottom-left (clock area) faded darker.
fn wall(img: &DynamicImage) -> RgbImage {
    let mut out = img
        .resize_to_fill(WALL_W, WALL_H, FilterType::Triangle)
        .to_rgb8();
    let (w, h) = out.dimensions();
    for y in 0..h {
        let fy = y as f32 / h as f32;
        for x in 0..w {
            let fx = x as f32 / w as f32;
            // darker towards the bottom-left corner where the clock sits
            let t = (smoothstep(0.30, 0.95, fy) * (1.0 - smoothstep(0.35, 0.9, fx)))
                .clamp(0.0, 1.0)
                * 0.94;
            let p = out.get_pixel_mut(x, y);
            for c in 0..3 {
                let dark = p.0[c] as f32 * 0.6;
                p.0[c] = (dark * (1.0 - t) + BG[c] * t).round() as u8;
            }
        }
    }
    out
}

fn smoothstep(e0: f32, e1: f32, x: f32) -> f32 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Fill 1920x450 from the upper-middle of a 16:9 backdrop, then fade into the background:
/// fully BG on the left third (text area), fading out towards the right; bottom 35% fades to BG.
fn hero(img: &DynamicImage) -> RgbImage {
    let (w, h) = (HERO_W, HERO_H);
    // Scale to width, keep the band from 12% of the height (faces/titles usually sit there).
    let scaled = img.resize(w, w * 4, FilterType::Triangle).to_rgb8();
    let sh = scaled.height();
    let y0 = if sh > h {
        ((sh as f32 * 0.12) as u32).min(sh - h)
    } else {
        0
    };
    let mut out = RgbImage::from_pixel(w, h, Rgb([BG[0] as u8, BG[1] as u8, BG[2] as u8]));
    for y in 0..h.min(sh) {
        let fy = y as f32 / h as f32;
        // bottom fade into the rows + top fade behind the tab bar
        let v = smoothstep(0.62, 1.0, fy).max(1.0 - smoothstep(0.0, 0.24, fy));
        for x in 0..w {
            let fx = x as f32 / w as f32;
            let hz = 1.0 - smoothstep(0.30, 0.78, fx); // left fade
            let t = hz.max(v).clamp(0.0, 1.0);
            let p = scaled.get_pixel(x, y + y0).0;
            let mut o = [0u8; 3];
            for c in 0..3 {
                let dark = p[c] as f32 * 0.72;
                o[c] = (dark * (1.0 - t) + BG[c] * t).round() as u8;
            }
            out.put_pixel(x, y, Rgb(o));
        }
    }
    out
}
