//! Watch history: where each movie / series was left, in one small JSON file (cache dir).
//! Feeds the "Continue watching" row and the title page's Resume button.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use hub_protocol::{Item, Progress, Resume, Row};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

/// Watched this much = finished.
const DONE: f64 = 0.92;
/// Less than this (seconds) = not really started.
const MIN_START: f64 = 60.0;

#[derive(Clone, Serialize, Deserialize)]
struct Entry {
    p: Progress,
    updated: u64,
}

pub struct History {
    path: PathBuf,
    map: Mutex<HashMap<String, Entry>>,
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn fmt_time(s: f64) -> String {
    let s = s.max(0.0) as u64;
    let (h, m) = (s / 3600, s % 3600 / 60);
    if h > 0 {
        format!("{h} h {m:02} min")
    } else {
        format!("{m} min")
    }
}

impl History {
    pub fn load(path: PathBuf) -> Self {
        let map = std::fs::read(&path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        Self {
            path,
            map: Mutex::new(map),
        }
    }

    async fn save(&self, map: &HashMap<String, Entry>) {
        let tmp = self.path.with_extension("tmp");
        if let Ok(b) = serde_json::to_vec(map)
            && tokio::fs::write(&tmp, b).await.is_ok()
        {
            let _ = tokio::fs::rename(&tmp, &self.path).await;
        }
    }

    /// Forget everything (Settings → Clear Continue watching).
    pub async fn clear(&self) {
        let mut map = self.map.lock().await;
        map.clear();
        self.save(&map).await;
    }

    /// Forget one title (Y on a Continue watching card).
    pub async fn remove(&self, id: &str) {
        let mut map = self.map.lock().await;
        if map.remove(id).is_some() {
            self.save(&map).await;
        }
    }

    /// Record progress. `next` = the following episode (video_id, label, title) when this one is done.
    pub async fn update(&self, p: Progress, next: Option<(String, String, String)>) {
        let mut map = self.map.lock().await;
        let done = p.duration > 0.0 && p.position / p.duration >= DONE;
        if done {
            match (p.kind.as_str(), next) {
                ("series", Some((vid, label, title))) => {
                    let mut n = p.clone();
                    n.video_id = vid;
                    n.label = label;
                    n.episode_title = title;
                    n.position = 0.0;
                    n.duration = 0.0;
                    map.insert(
                        p.id.clone(),
                        Entry {
                            p: n,
                            updated: now(),
                        },
                    );
                }
                _ => {
                    map.remove(&p.id);
                }
            }
        } else if p.position >= MIN_START {
            map.insert(p.id.clone(), Entry { p, updated: now() });
        } else {
            return;
        }
        self.save(&map).await;
    }

    pub async fn resume(&self, id: &str) -> Option<Resume> {
        let map = self.map.lock().await;
        map.get(id).map(|e| Resume {
            video_id: e.p.video_id.clone(),
            label: e.p.label.clone(),
            episode_title: e.p.episode_title.clone(),
            position: e.p.position,
            duration: e.p.duration,
        })
    }

    /// "Continue watching": most recent first.
    pub async fn row(&self) -> Option<Row> {
        let map = self.map.lock().await;
        let mut v: Vec<&Entry> = map.values().collect();
        if v.is_empty() {
            return None;
        }
        v.sort_by(|a, b| b.updated.cmp(&a.updated));
        let items = v
            .into_iter()
            .take(20)
            .map(|e| {
                let p = &e.p;
                let left = (p.duration - p.position).max(0.0);
                let meta = match (p.label.is_empty(), p.position > 0.0) {
                    (true, _) => format!("Movie · {} left", fmt_time(left)),
                    (false, true) => format!(
                        "{} · {} · {} left",
                        p.label,
                        p.episode_title,
                        fmt_time(left)
                    ),
                    (false, false) => format!("Next: {} · {}", p.label, p.episode_title),
                };
                Item {
                    id: p.id.clone(),
                    kind: p.kind.clone(),
                    name: p.name.clone(),
                    meta,
                    description: String::new(),
                    poster: p.poster.clone(),
                    hero: p.hero.clone(),
                    progress: if p.duration > 0.0 {
                        (p.position / p.duration) as f32
                    } else {
                        0.0
                    },
                }
            })
            .collect();
        Some(Row {
            title: "Continue watching".into(),
            wide: false,
            items,
        })
    }
}
