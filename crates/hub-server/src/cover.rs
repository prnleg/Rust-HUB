//! Album art for the Bluetooth speaker's Now Playing screen.
//!
//! Phones send title / artist / album over Bluetooth (AVRCP) but cover art only rarely, so the
//! cover is looked up by name in the iTunes Search API (free, no key). Results cached in memory.

use std::collections::HashMap;

use serde_json::Value;
use tokio::sync::Mutex;

use crate::images;

#[derive(Default)]
pub struct Covers(Mutex<HashMap<String, Option<String>>>);

/// (cover path, blurred backdrop path) for a track, if one is found.
pub async fn find(
    http: &reqwest::Client,
    cache: &Covers,
    artist: &str,
    album: &str,
    title: &str,
) -> Option<(String, String)> {
    let (term, entity) = if !album.is_empty() {
        (format!("{artist} {album}"), "album")
    } else {
        (format!("{artist} {title}"), "song")
    };
    let key = term.to_lowercase();
    let cached = cache.0.lock().await.get(&key).cloned();
    let url = match cached {
        Some(u) => u,
        None => {
            let u = lookup(http, term.trim(), entity).await;
            let mut c = cache.0.lock().await;
            if c.len() > 500 {
                c.clear();
            }
            c.insert(key, u.clone());
            u
        }
    }?;
    Some((
        images::path(images::Kind::Cover, &url),
        images::path(images::Kind::Blur, &url),
    ))
}

async fn lookup(http: &reqwest::Client, term: &str, entity: &str) -> Option<String> {
    if term.is_empty() {
        return None;
    }
    let url = format!(
        "https://itunes.apple.com/search?term={}&entity={entity}&limit=1",
        crate::addons::percent(term)
    );
    let r = http.get(url).send().await.ok()?;
    let v: Value = r.json().await.ok()?;
    let art = v.pointer("/results/0/artworkUrl100")?.as_str()?;
    // The same image exists at any size: ask for 600x600.
    Some(art.replace("100x100bb", "600x600bb"))
}
