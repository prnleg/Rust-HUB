//! Stremio account (optional): sign in once from Rust-HUB's Settings, then hub-server uses the
//! account's add-ons and shows its library ("My list" on Home).
//!
//! Only the auth key is kept (`cache/stremio.json`); the password is passed through to
//! api.strem.io once and never stored or logged.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use hub_protocol::{Item, Row};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Mutex;

use crate::images;

const API: &str = "https://api.strem.io/api";
const LIBRARY_TTL: Duration = Duration::from_secs(5 * 60);
const LIBRARY_MAX: usize = 40;

#[derive(Serialize, Deserialize, Clone, Default)]
pub struct Saved {
    pub email: String,
    pub auth_key: String,
    /// Manifest URLs of the account's add-ons (in the account's order).
    pub addons: Vec<String>,
}

pub struct Account {
    path: PathBuf,
    saved: Mutex<Option<Saved>>,
    /// "My list" row + every id in the library (for the title page's My list button).
    library: Mutex<Option<(Instant, Row, HashSet<String>)>>,
    /// Last progress push per title (Stremio gets at most one per minute per title).
    synced: Mutex<HashMap<String, Instant>>,
}

async fn call(http: &reqwest::Client, method: &str, body: Value) -> Result<Value, String> {
    let r = http
        .post(format!("{API}/{method}"))
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("Stremio: {e}"))?;
    let v: Value = r.json().await.map_err(|e| format!("Stremio: {e}"))?;
    if let Some(err) = v.get("error").filter(|e| !e.is_null()) {
        let msg = err
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("request failed");
        return Err(msg.to_string());
    }
    v.get("result")
        .cloned()
        .ok_or_else(|| "Stremio: empty answer".to_string())
}

/// Add-on manifest URLs of an account (skips the local add-on of the Stremio app itself).
async fn fetch_addons(http: &reqwest::Client, key: &str) -> Result<Vec<String>, String> {
    let r = call(
        http,
        "addonCollectionGet",
        json!({"type": "AddonCollectionGet", "authKey": key, "update": true}),
    )
    .await?;
    let list = r
        .get("addons")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    Ok(list
        .iter()
        .filter_map(|a| a.get("transportUrl").and_then(Value::as_str))
        .filter(|u| u.starts_with("http") && !u.contains("127.0.0.1") && !u.contains("localhost"))
        .map(str::to_string)
        .collect())
}

impl Account {
    pub fn load(path: PathBuf) -> Self {
        let saved = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice::<Saved>(&b).ok());
        Self {
            path,
            saved: Mutex::new(saved),
            library: Mutex::new(None),
            synced: Mutex::new(HashMap::new()),
        }
    }

    pub async fn get(&self) -> Option<Saved> {
        self.saved.lock().await.clone()
    }

    fn store(&self, s: Option<&Saved>) {
        match s {
            Some(s) => {
                let tmp = self.path.with_extension("tmp");
                if let Ok(b) = serde_json::to_vec(s)
                    && std::fs::write(&tmp, b).is_ok()
                {
                    let _ = std::fs::rename(&tmp, &self.path);
                }
            }
            None => {
                let _ = std::fs::remove_file(&self.path);
            }
        }
    }

    pub async fn login(
        &self,
        http: &reqwest::Client,
        email: &str,
        password: &str,
    ) -> Result<Saved, String> {
        let r = call(
            http,
            "login",
            json!({"type": "Login", "email": email, "password": password, "facebook": false}),
        )
        .await?;
        let key = r
            .get("authKey")
            .and_then(Value::as_str)
            .ok_or("Stremio: no auth key")?
            .to_string();
        let email = r
            .pointer("/user/email")
            .and_then(Value::as_str)
            .unwrap_or(email)
            .to_string();
        let addons = fetch_addons(http, &key).await.unwrap_or_default();
        let saved = Saved {
            email,
            auth_key: key,
            addons,
        };
        self.store(Some(&saved));
        *self.saved.lock().await = Some(saved.clone());
        *self.library.lock().await = None;
        Ok(saved)
    }

    pub async fn logout(&self, http: &reqwest::Client) {
        let old = self.saved.lock().await.take();
        self.store(None);
        *self.library.lock().await = None;
        if let Some(s) = old {
            let _ = call(
                http,
                "logout",
                json!({"type": "Logout", "authKey": s.auth_key}),
            )
            .await;
        }
    }

    /// Re-read the account's add-on list (called when the add-on cache expires).
    pub async fn refresh_addons(&self, http: &reqwest::Client) {
        let Some(key) = self.get().await.map(|s| s.auth_key) else {
            return;
        };
        if let Ok(addons) = fetch_addons(http, &key).await
            && !addons.is_empty()
        {
            let mut g = self.saved.lock().await;
            if let Some(s) = g.as_mut() {
                s.addons = addons;
                let copy = s.clone();
                drop(g);
                self.store(Some(&copy));
            }
        }
    }

    /// "My list": the account's library, most recently changed first (cached 5 min).
    pub async fn library(&self, http: &reqwest::Client) -> Option<Row> {
        let key = self.get().await?.auth_key;
        if let Some((at, row, _)) = self.library.lock().await.as_ref()
            && at.elapsed() < LIBRARY_TTL
        {
            return Some(row.clone());
        }
        let r = call(
            http,
            "datastoreGet",
            json!({"authKey": key, "collection": "libraryItem", "ids": [], "all": true}),
        )
        .await
        .map_err(|e| eprintln!("library: {e}"))
        .ok()?;
        let mut list: Vec<Value> = r
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .filter(|v| {
                let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
                let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
                !b("removed") && !b("temp") && (kind == "movie" || kind == "series")
            })
            .collect();
        let mtime = |v: &Value| {
            v.get("_mtime")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        list.sort_by_key(|v| std::cmp::Reverse(mtime(v)));
        let ids: HashSet<String> = list
            .iter()
            .filter_map(|v| v.get("_id").and_then(Value::as_str).map(str::to_string))
            .collect();
        let items: Vec<Item> = list
            .iter()
            .take(LIBRARY_MAX)
            .map(|v| {
                let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("").to_string();
                let poster = Some(s("poster")).filter(|p| p.starts_with("http"));
                let bg = Some(s("background")).filter(|p| p.starts_with("http"));
                Item {
                    id: s("_id"),
                    kind: s("type"),
                    name: s("name"),
                    meta: if s("type") == "series" {
                        "Series"
                    } else {
                        "Movie"
                    }
                    .into(),
                    description: String::new(),
                    hero: bg
                        .as_deref()
                        .or(poster.as_deref())
                        .map(|u| images::path(images::Kind::Hero, u)),
                    poster: poster.map(|u| images::path(images::Kind::Poster, &u)),
                    progress: 0.0,
                }
            })
            .filter(|i| !i.id.is_empty() && !i.name.is_empty())
            .collect();
        let row = Row {
            title: "My list".into(),
            wide: false,
            items,
        };
        *self.library.lock().await = Some((Instant::now(), row.clone(), ids));
        Some(row)
    }

    /// Is this title in the account's library? None when not signed in.
    pub async fn in_library(&self, http: &reqwest::Client, id: &str) -> Option<bool> {
        self.library(http).await?;
        let g = self.library.lock().await;
        g.as_ref().map(|(_, _, ids)| ids.contains(id))
    }

    /// The account's library item for `id` (None if it has none yet).
    async fn item(&self, http: &reqwest::Client, key: &str, id: &str) -> Option<Value> {
        let r = call(
            http,
            "datastoreGet",
            json!({"authKey": key, "collection": "libraryItem", "ids": [id], "all": false}),
        )
        .await
        .ok()?;
        r.as_array()?.first().cloned()
    }

    async fn put(&self, http: &reqwest::Client, key: &str, item: Value) -> Result<(), String> {
        call(
            http,
            "datastorePut",
            json!({"authKey": key, "collection": "libraryItem", "changes": [item]}),
        )
        .await
        .map(|_| ())
    }

    /// New library item in the shape the Stremio apps write (not in the library: removed + temp).
    fn new_item(id: &str, kind: &str, name: &str, poster: &str, video_id: &str) -> Value {
        let now = iso_now();
        json!({
            "_id": id, "name": name, "type": kind, "poster": poster, "posterShape": "poster",
            "removed": true, "temp": true, "_ctime": now, "_mtime": now,
            "state": {
                "lastWatched": now, "timeWatched": 0, "timeOffset": 0, "overallTimeWatched": 0,
                "timesWatched": 0, "flaggedWatched": 0, "duration": 0, "video_id": video_id,
                "watched": "", "noNotif": false
            },
            "behaviorHints": {"defaultVideoId": null, "featuredVideoId": null, "hasScheduledVideos": false}
        })
    }

    /// Player progress -> the account, so Stremio on the phone shows the same Continue watching.
    pub async fn sync_progress(&self, http: &reqwest::Client, p: &hub_protocol::Progress) {
        let Some(key) = self.get().await.map(|s| s.auth_key) else {
            return;
        };
        let finished = p.duration > 0.0 && p.position / p.duration >= 0.92;
        {
            let mut g = self.synced.lock().await;
            let recent = g
                .get(&p.id)
                .is_some_and(|t| t.elapsed() < Duration::from_secs(60));
            if recent && !finished {
                return;
            }
            g.insert(p.id.clone(), Instant::now());
        }
        let poster = p
            .poster
            .as_deref()
            .and_then(images::source_url)
            .unwrap_or_default();
        let mut item = match self.item(http, &key, &p.id).await {
            Some(i) => i,
            None => Self::new_item(&p.id, &p.kind, &p.name, &poster, &p.video_id),
        };
        let now = iso_now();
        let ms = |s: f64| (s.max(0.0) * 1000.0) as u64;
        item["_mtime"] = json!(now);
        let st = &mut item["state"];
        st["lastWatched"] = json!(now);
        st["video_id"] = json!(p.video_id);
        st["duration"] = json!(ms(p.duration));
        st["timeOffset"] = json!(if finished { 0 } else { ms(p.position) });
        st["timeWatched"] = json!(ms(p.position));
        if finished {
            let n = st["timesWatched"].as_u64().unwrap_or(0);
            st["timesWatched"] = json!(n + 1);
            st["flaggedWatched"] = json!(1);
        }
        if let Err(e) = self.put(http, &key, item).await {
            eprintln!("stremio progress {}: {e}", p.id);
        }
    }

    /// Title page: add to / remove from the account's library ("My list").
    pub async fn set_in_library(
        &self,
        http: &reqwest::Client,
        kind: &str,
        id: &str,
        name: &str,
        poster: &str,
        add: bool,
    ) -> Result<(), String> {
        let key = self.get().await.ok_or("Not signed in to Stremio")?.auth_key;
        let poster = images::source_url(poster).unwrap_or_default();
        let mut item = match self.item(http, &key, id).await {
            Some(i) => i,
            None => Self::new_item(id, kind, name, &poster, id),
        };
        item["removed"] = json!(!add);
        item["temp"] = json!(false);
        item["_mtime"] = json!(iso_now());
        self.put(http, &key, item).await?;
        *self.library.lock().await = None; // "My list" changes
        Ok(())
    }
}

/// UTC now as Stremio writes dates: 2026-11-27T14:03:05.123Z
fn iso_now() -> String {
    iso(std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default())
}

fn iso(d: Duration) -> String {
    let secs = d.as_secs() as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    // civil-from-days (Howard Hinnant)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{:03}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60,
        d.subsec_millis()
    )
}

/// Add-ons to use: the account's (when signed in), plus configured ones from hosts the account
/// doesn't already cover (so a personal Torrentio config isn't doubled).
pub fn merge_addons(account: Option<&Saved>, configured: &[String]) -> Vec<String> {
    let Some(acc) = account.filter(|a| !a.addons.is_empty()) else {
        return configured.to_vec();
    };
    let host = |u: &str| u.split('/').nth(2).unwrap_or("").to_string();
    let mut out = acc.addons.clone();
    for u in configured {
        if !acc.addons.iter().any(|a| host(a) == host(u)) {
            out.push(u.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn iso_dates() {
        use std::time::Duration;
        assert_eq!(
            super::iso(Duration::from_millis(0)),
            "1970-01-01T00:00:00.000Z"
        );
        assert_eq!(
            super::iso(Duration::from_millis(951_782_400_000)),
            "2000-02-29T00:00:00.000Z"
        );
        assert_eq!(
            super::iso(Duration::from_millis(1_795_791_785_123)),
            "2026-11-27T15:03:05.123Z"
        );
    }
}
