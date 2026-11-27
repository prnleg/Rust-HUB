//! Box art for the Games tab: Sunshine app names looked up in the Steam store (exact name match
//! only, so "Desktop" never gets a random game's picture). Cached in memory.

use std::collections::HashMap;

use serde_json::Value;
use tokio::sync::Mutex;

use crate::images;

#[derive(Default)]
pub struct GameArt(Mutex<HashMap<String, Option<String>>>);

fn norm(s: &str) -> String {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

/// Poster path (`/img/poster/...`) for an app name, if Steam has that exact game.
pub async fn find(http: &reqwest::Client, cache: &GameArt, name: &str) -> Option<String> {
    let key = norm(name);
    if let Some(v) = cache.0.lock().await.get(&key) {
        return v.clone();
    }
    let url = format!(
        "https://store.steampowered.com/api/storesearch/?term={}&l=english&cc=US",
        crate::addons::percent(name)
    );
    let found = async {
        let v: Value = http.get(url).send().await.ok()?.json().await.ok()?;
        let id = v
            .get("items")?
            .as_array()?
            .iter()
            .find(|i| i.get("name").and_then(Value::as_str).is_some_and(|n| norm(n) == key))?
            .get("id")?
            .as_u64()?;
        Some(images::path(
            images::Kind::Poster,
            &format!("https://shared.akamai.steamstatic.com/store_item_assets/steam/apps/{id}/library_600x900.jpg"),
        ))
    }
    .await;
    cache.0.lock().await.insert(key, found.clone());
    found
}
