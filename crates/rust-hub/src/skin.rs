//! Skins: the look of Rust-HUB, changed at runtime without rebuilding.
//!
//! A skin is a folder with `skin.toml` (+ an optional background picture). Folders searched, first
//! wins: `~/.config/rust-hub/skins/<id>`, `ui.skin_dirs` from hub.toml, `/opt/rust-hub/share/skins/<id>`,
//! and `./skins/<id>` (development). "default" is built in. Every key is optional: a missing value
//! keeps the default skin's. The full contract is the `Theme` global in ui/app.slint; docs/skins.md.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use slint::{Color, ComponentHandle};

use crate::{AppWindow, Theme};

const DEFAULT: &str = include_str!("../../../skins/default/skin.toml");

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SkinFile {
    pub name: String,
    pub author: String,
    pub description: String,
    pub colors: Colors,
    pub shape: Shape,
    pub layout: Layout,
    pub font: Font,
    pub background: Background,
    pub motion: Motion,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Colors {
    pub background: Option<String>,
    pub surface: Option<String>,
    pub text: Option<String>,
    pub text_dim: Option<String>,
    pub accent: Option<String>,
    pub focus: Option<String>,
    pub focus_text: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Shape {
    pub roundness: Option<f32>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Layout {
    pub margin: Option<f32>,
    pub row_height: Option<f32>,
    pub poster_width: Option<f32>,
    pub poster_height: Option<f32>,
    pub wide_width: Option<f32>,
    pub wide_height: Option<f32>,
    pub card_gap: Option<f32>,
    pub focus_grow: Option<f32>,
    pub tabs: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Font {
    pub family: Option<String>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Background {
    pub image: Option<String>,
    pub dim: Option<f32>,
}

#[derive(Debug, Default, Clone, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Motion {
    pub speed: Option<f32>,
}

/// A loaded skin: the default values with this skin's file on top.
#[derive(Debug, Clone)]
pub struct Skin {
    pub id: String,
    pub dir: Option<PathBuf>,
    pub file: SkinFile,
}

/// Folders that may hold skins (each skin is a sub-folder with skin.toml).
pub fn dirs() -> Vec<PathBuf> {
    let mut v = Vec::new();
    if let Ok(h) = std::env::var("HOME") {
        v.push(Path::new(&h).join(".config/rust-hub/skins"));
    }
    v.extend(crate::cfg().ui.skin_dirs.iter().cloned());
    v.push("/opt/rust-hub/share/skins".into());
    v.push("skins".into());
    v
}

/// (id, name) of every skin found, "default" first.
pub fn list() -> Vec<(String, String)> {
    let mut out = vec![("default".to_string(), "Default".to_string())];
    for d in dirs() {
        let Ok(entries) = std::fs::read_dir(&d) else {
            continue;
        };
        let mut found: Vec<_> = entries.flatten().map(|e| e.path()).collect();
        found.sort();
        for p in found {
            let id = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_string();
            if id.is_empty() || out.iter().any(|(i, _)| *i == id) {
                continue;
            }
            if let Ok(f) = read(&p.join("skin.toml")) {
                let name = if f.name.is_empty() {
                    id.clone()
                } else {
                    f.name
                };
                out.push((id, name));
            }
        }
    }
    out
}

fn read(path: &Path) -> Result<SkinFile, String> {
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
}

/// Load a skin by id ("default" never fails).
pub fn load(id: &str) -> Result<Skin, String> {
    let base: SkinFile = toml::from_str(DEFAULT).expect("built-in default skin");
    if id == "default" || id.is_empty() {
        return Ok(Skin {
            id: "default".into(),
            dir: None,
            file: base,
        });
    }
    if id.contains('/') || id.contains("..") {
        return Err(format!("bad skin id {id:?}"));
    }
    for d in dirs() {
        let dir = d.join(id);
        let path = dir.join("skin.toml");
        if path.exists() {
            let f = read(&path)?;
            return Ok(Skin {
                id: id.into(),
                dir: Some(dir),
                file: merge(base, f),
            });
        }
    }
    Err(format!("skin {id:?} not found"))
}

/// `over` on top of `base`: every value the skin sets replaces the default.
fn merge(base: SkinFile, over: SkinFile) -> SkinFile {
    macro_rules! pick {
        ($($sec:ident . $field:ident),*) => {
            SkinFile {
                name: over.name,
                author: over.author,
                description: over.description,
                colors: Colors { $( $field: over.colors.$field.or(base.colors.$field), )* ..Default::default() },
                ..Default::default()
            }
        };
    }
    let mut out = pick!(
        colors.background,
        colors.surface,
        colors.text,
        colors.text_dim,
        colors.accent,
        colors.focus,
        colors.focus_text
    );
    out.shape = Shape {
        roundness: over.shape.roundness.or(base.shape.roundness),
    };
    let (b, o) = (base.layout, over.layout);
    out.layout = Layout {
        margin: o.margin.or(b.margin),
        row_height: o.row_height.or(b.row_height),
        poster_width: o.poster_width.or(b.poster_width),
        poster_height: o.poster_height.or(b.poster_height),
        wide_width: o.wide_width.or(b.wide_width),
        wide_height: o.wide_height.or(b.wide_height),
        card_gap: o.card_gap.or(b.card_gap),
        focus_grow: o.focus_grow.or(b.focus_grow),
        tabs: o.tabs.or(b.tabs),
    };
    out.font = Font {
        family: over.font.family.or(base.font.family),
    };
    out.background = Background {
        image: over.background.image.or(base.background.image),
        dim: over.background.dim.or(base.background.dim),
    };
    out.motion = Motion {
        speed: over.motion.speed.or(base.motion.speed),
    };
    out
}

/// "#RRGGBB" or "#RRGGBBAA".
pub fn color(s: &str) -> Option<Color> {
    let h = s.trim().strip_prefix('#')?;
    let byte = |i: usize| u8::from_str_radix(h.get(i..i + 2)?, 16).ok();
    match h.len() {
        6 => Some(Color::from_rgb_u8(byte(0)?, byte(2)?, byte(4)?)),
        8 => Some(Color::from_argb_u8(byte(6)?, byte(0)?, byte(2)?, byte(4)?)),
        _ => None,
    }
}

/// A picture for the background (JPEG or PNG), decoded here (no image support needed in Slint).
fn picture(path: &Path) -> Option<slint::Image> {
    let img = image::open(path).ok()?.to_rgb8();
    let (w, h) = img.dimensions();
    let buf = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::clone_from_slice(img.as_raw(), w, h);
    Some(slint::Image::from_rgb8(buf))
}

/// Background colour of the active skin as "RRGGBB" (for image requests; any thread).
pub fn bg_hex() -> String {
    BG_HEX
        .lock()
        .map(|s| s.clone())
        .unwrap_or_else(|_| "0E0F12".into())
}

static BG_HEX: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// Set every Theme value from the skin.
pub fn apply(ui: &AppWindow, skin: &Skin) {
    if let Some(hex) = skin.file.colors.background.as_deref().and_then(|h| {
        let h = h.trim().trim_start_matches('#');
        (h.len() >= 6).then(|| h[..6].to_uppercase())
    }) && let Ok(mut g) = BG_HEX.lock()
    {
        *g = hex;
    }
    let t = ui.global::<Theme>();
    let f = &skin.file;
    let c = &f.colors;
    let set = |v: &Option<String>, setter: &dyn Fn(Color)| {
        if let Some(col) = v.as_deref().and_then(color) {
            setter(col);
        }
    };
    set(&c.background, &|v| t.set_bg(v));
    set(&c.surface, &|v| t.set_surface(v));
    set(&c.text, &|v| t.set_text(v));
    set(&c.text_dim, &|v| t.set_text_dim(v));
    set(&c.accent, &|v| t.set_accent(v));
    set(&c.focus, &|v| t.set_focus(v));
    set(&c.focus_text, &|v| t.set_focus_text(v));
    if let Some(r) = f.shape.roundness {
        t.set_roundness(r.clamp(0.0, 3.0));
    }
    let l = &f.layout;
    let len = |v: Option<f32>, lo: f32, hi: f32| v.map(|x| x.clamp(lo, hi));
    if let Some(v) = len(l.margin, 0.0, 200.0) {
        t.set_margin(v);
    }
    if let Some(v) = len(l.row_height, 150.0, 500.0) {
        t.set_row_height(v);
    }
    if let Some(v) = len(l.poster_width, 60.0, 300.0) {
        t.set_poster_w(v);
    }
    if let Some(v) = len(l.poster_height, 90.0, 450.0) {
        t.set_poster_h(v);
    }
    if let Some(v) = len(l.wide_width, 100.0, 500.0) {
        t.set_wide_w(v);
    }
    if let Some(v) = len(l.wide_height, 60.0, 300.0) {
        t.set_wide_h(v);
    }
    if let Some(v) = len(l.card_gap, 0.0, 100.0) {
        t.set_card_gap(v);
    }
    if let Some(v) = len(l.focus_grow, 0.0, 30.0) {
        t.set_focus_grow(v);
    }
    t.set_tab_pill(l.tabs.as_deref() == Some("pill"));
    if let Some(fam) = f.font.family.as_deref().filter(|s| !s.is_empty()) {
        t.set_font(fam.into());
    }
    let pic = f
        .background
        .image
        .as_deref()
        .filter(|s| !s.is_empty() && !s.contains(".."))
        .zip(skin.dir.as_deref())
        .and_then(|(name, dir)| picture(&dir.join(name)));
    t.set_has_background(pic.is_some());
    t.set_background(pic.unwrap_or_default());
    if let Some(d) = f.background.dim {
        t.set_background_dim(d.clamp(0.0, 1.0));
    }
    if let Some(sp) = f.motion.speed {
        t.set_anim((150.0 * sp.clamp(0.0, 4.0)) as i64); // milliseconds
    }
}

/// The skin to use now: RUST_HUB_SKIN, else Settings' choice, else hub.toml's ui.skin.
pub fn current_id(prefs_skin: &str) -> String {
    std::env::var("RUST_HUB_SKIN")
        .ok()
        .filter(|s| !s.is_empty())
        .or_else(|| Some(prefs_skin.to_string()).filter(|s| !s.is_empty()))
        .unwrap_or_else(|| crate::cfg().ui.skin.clone())
}

/// Load + apply; an unknown / broken skin falls back to the default (reported in the log).
pub fn use_skin(ui: &AppWindow, id: &str) -> Skin {
    let skin = load(id).unwrap_or_else(|e| {
        eprintln!("skin: {e} (using the default)");
        load("default").expect("default skin")
    });
    apply(ui, &skin);
    skin
}

/// Colours for the player overlay (hub.lua), from the skin.
pub fn player_colors(skin: &Skin) -> serde_json::Value {
    let c = &skin.file.colors;
    serde_json::json!({
        "accent": c.accent, "text": c.text, "dim": c.text_dim, "surface": c.surface,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_and_examples_parse() {
        let d: SkinFile = toml::from_str(DEFAULT).unwrap();
        assert_eq!(d.colors.background.as_deref(), Some("#0E0F12"));
        for s in ["oled", "sunset"] {
            let text = std::fs::read_to_string(format!("../../skins/{s}/skin.toml")).unwrap();
            let f: SkinFile = toml::from_str(&text).unwrap();
            let m = merge(d.clone(), f);
            assert!(m.colors.text.is_some() && m.layout.margin.is_some(), "{s}");
        }
    }

    #[test]
    fn colors() {
        assert!(color("#4C8DFF").is_some());
        assert!(color("#4C8DFF80").is_some());
        assert!(color("blue").is_none());
    }

    #[test]
    fn typo_is_an_error() {
        assert!(toml::from_str::<SkinFile>("[colors]\nbackgroud = \"#000000\"\n").is_err());
    }
}
