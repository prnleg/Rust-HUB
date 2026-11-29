//! Stremio add-on protocol (catalog side): manifests -> catalogs -> rows.
//! Spec: https://github.com/Stremio/stremio-addon-sdk/blob/master/docs/protocol.md

use futures::future::join_all;
use hub_protocol::{Home, Item, Row, Tab};
use serde::Deserialize;
use serde_json::Value;

use crate::images;

const ITEMS_PER_ROW: usize = 25;
const MAX_ROWS: usize = 12;

#[derive(Deserialize)]
struct Manifest {
    name: String,
    #[serde(default)]
    catalogs: Vec<CatalogDef>,
}

#[derive(Deserialize, Clone)]
struct CatalogDef {
    #[serde(rename = "type")]
    kind: String,
    id: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    extra: Vec<Extra>,
}

#[derive(Deserialize, Clone)]
struct Extra {
    #[serde(default)]
    name: String,
    #[serde(default, rename = "isRequired")]
    is_required: bool,
}

#[derive(Deserialize)]
struct CatalogResp {
    #[serde(default)]
    metas: Vec<MetaPreview>,
}

/// Fields we use from a catalog entry (Cinemeta sends many more).
#[derive(Deserialize, Clone)]
struct MetaPreview {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    poster: Option<String>,
    #[serde(default)]
    background: Option<String>,
    #[serde(default)]
    description: Option<String>,
    #[serde(default, rename = "releaseInfo")]
    release_info: Option<String>,
    #[serde(default, rename = "imdbRating")]
    imdb_rating: Option<String>,
    #[serde(default)]
    runtime: Option<String>,
}

struct Catalog {
    addon: String,
    base: String,
    def: CatalogDef,
}

fn base_url(manifest_url: &str) -> String {
    manifest_url.trim_end_matches("/manifest.json").to_string()
}

pub async fn fetch_json<T: for<'de> Deserialize<'de>>(
    http: &reqwest::Client,
    url: &str,
) -> Result<T, String> {
    let r = http.get(url).send().await.map_err(|e| e.to_string())?;
    if !r.status().is_success() {
        return Err(format!("HTTP {}", r.status()));
    }
    r.json::<T>().await.map_err(|e| e.to_string())
}

async fn catalogs(http: &reqwest::Client, manifests: &[String]) -> Vec<Catalog> {
    let fetched = join_all(
        manifests
            .iter()
            .map(|u| async move { (u, fetch_json::<Manifest>(http, u).await) }),
    )
    .await;
    let mut out = Vec::new();
    for (url, m) in fetched {
        match m {
            Ok(m) => {
                for def in m.catalogs {
                    // Catalogs that need a search/genre/id list can't be shown as a plain row.
                    if def.extra.iter().any(|e| e.is_required) {
                        continue;
                    }
                    if def.kind != "movie" && def.kind != "series" {
                        continue;
                    }
                    out.push(Catalog {
                        addon: m.name.clone(),
                        base: base_url(url),
                        def,
                    });
                }
            }
            Err(e) => eprintln!("manifest {url}: {e}"),
        }
    }
    out
}

fn meta_line(m: &MetaPreview) -> String {
    let kind = if m.kind == "series" {
        "Series"
    } else {
        "Movie"
    };
    let mut parts = vec![kind.to_string()];
    if let Some(y) = m.release_info.as_deref().filter(|s| !s.is_empty()) {
        parts.push(y.to_string());
    }
    if let Some(r) = m.runtime.as_deref().filter(|s| !s.is_empty()) {
        parts.push(r.to_string());
    }
    if let Some(r) = m.imdb_rating.as_deref().filter(|s| !s.is_empty()) {
        parts.push(format!("★ {r}"));
    }
    parts.join(" · ")
}

fn to_item(m: MetaPreview) -> Item {
    let poster = m
        .poster
        .as_deref()
        .map(|u| images::path(images::Kind::Poster, u));
    let hero = m
        .background
        .as_deref()
        .or(m.poster.as_deref())
        .map(|u| images::path(images::Kind::Hero, u));
    Item {
        meta: meta_line(&m),
        description: m.description.clone().unwrap_or_default(),
        id: m.id,
        kind: m.kind,
        name: m.name,
        poster,
        hero,
        progress: 0.0,
    }
}

fn row_title(c: &Catalog) -> String {
    let what = if c.def.kind == "series" {
        "series"
    } else {
        "movies"
    };
    let name = c.def.name.clone().unwrap_or_else(|| c.def.id.clone());
    if c.addon == "Cinemeta" {
        format!("{name} {what}")
    } else {
        format!("{name} {what} · {}", c.addon)
    }
}

pub async fn build_home(http: &reqwest::Client, manifests: &[String]) -> Home {
    let cats = catalogs(http, manifests).await;
    let rows = join_all(cats.iter().map(|c| async move {
        let url = format!("{}/catalog/{}/{}.json", c.base, c.def.kind, c.def.id);
        match fetch_json::<CatalogResp>(http, &url).await {
            Ok(r) => Some((
                c,
                Row {
                    title: row_title(c),
                    wide: false,
                    items: r
                        .metas
                        .into_iter()
                        .filter(|m| !m.name.is_empty())
                        .take(ITEMS_PER_ROW)
                        .map(to_item)
                        .collect(),
                },
            )),
            Err(e) => {
                eprintln!("catalog {url}: {e}");
                None
            }
        }
    }))
    .await;
    let rows: Vec<(&Catalog, Row)> = rows
        .into_iter()
        .flatten()
        .filter(|(_, r)| !r.items.is_empty())
        .collect();

    let by_kind = |k: &str| {
        rows.iter()
            .filter(|(c, _)| c.def.kind == k)
            .map(|(_, r)| r.clone())
            .collect::<Vec<_>>()
    };
    // Home: the first two catalogs of each kind, interleaved (popular movies, popular series, ...).
    // A signed-in account can bring many catalogs: at most 12 rows per tab (the Pi builds every
    // card of every tab once).
    let mut movies = by_kind("movie");
    let mut series = by_kind("series");
    movies.truncate(MAX_ROWS);
    series.truncate(MAX_ROWS);
    let mut home_rows = Vec::new();
    for i in 0..2 {
        if let Some(r) = movies.get(i) {
            home_rows.push(r.clone());
        }
        if let Some(r) = series.get(i) {
            home_rows.push(r.clone());
        }
    }
    Home {
        tabs: vec![
            Tab {
                name: "Home".into(),
                rows: home_rows,
            },
            Tab {
                name: "Movies".into(),
                rows: movies,
            },
            Tab {
                name: "Series".into(),
                rows: series,
            },
        ],
    }
}

/// An add-on and the resources it serves (from its manifest).
pub struct AddonInfo {
    pub name: String,
    pub base: String,
    resources: Vec<(String, Vec<String>, Option<Vec<String>>)>,
}

impl AddonInfo {
    /// Does this add-on answer `resource` ("meta", "stream", "subtitles") for this type and id?
    pub fn supports(&self, resource: &str, kind: &str, id: &str) -> bool {
        self.resources.iter().any(|(name, types, prefixes)| {
            name == resource
                && types.iter().any(|t| t == kind)
                && prefixes
                    .as_ref()
                    .is_none_or(|p| p.iter().any(|x| id.starts_with(x.as_str())))
        })
    }
}

fn strings(v: Option<&Value>) -> Option<Vec<String>> {
    v.and_then(|x| x.as_array()).map(|a| {
        a.iter()
            .filter_map(|s| s.as_str().map(str::to_string))
            .collect()
    })
}

/// Fetch every manifest (resources can be plain names or objects with their own types/idPrefixes).
pub async fn load_addons(http: &reqwest::Client, manifests: &[String]) -> Vec<AddonInfo> {
    let fetched = join_all(
        manifests
            .iter()
            .map(|u| async move { (u, fetch_json::<Value>(http, u).await) }),
    )
    .await;
    let mut out = Vec::new();
    for (url, m) in fetched {
        let m = match m {
            Ok(m) => m,
            Err(e) => {
                eprintln!("manifest {url}: {e}");
                continue;
            }
        };
        let types = strings(m.get("types")).unwrap_or_default();
        let prefixes = strings(m.get("idPrefixes"));
        let mut resources = Vec::new();
        for r in m
            .get("resources")
            .and_then(|r| r.as_array())
            .into_iter()
            .flatten()
        {
            match r {
                Value::String(name) => {
                    resources.push((name.clone(), types.clone(), prefixes.clone()))
                }
                Value::Object(o) => {
                    let Some(name) = o.get("name").and_then(|n| n.as_str()) else {
                        continue;
                    };
                    resources.push((
                        name.to_string(),
                        strings(o.get("types")).unwrap_or_else(|| types.clone()),
                        strings(o.get("idPrefixes")).or_else(|| prefixes.clone()),
                    ));
                }
                _ => {}
            }
        }
        out.push(AddonInfo {
            name: m
                .get("name")
                .and_then(|n| n.as_str())
                .unwrap_or("Add-on")
                .to_string(),
            base: base_url(url),
            resources,
        });
    }
    out
}

/// Item from a full meta object (JSON value; field types vary between add-ons).
pub fn to_item_value(m: &Value) -> Item {
    let st = |k: &str| match m.get(k) {
        Some(Value::String(x)) if !x.is_empty() => Some(x.clone()),
        Some(Value::Number(n)) => Some(n.to_string()),
        _ => None,
    };
    let p = MetaPreview {
        id: st("id").unwrap_or_default(),
        kind: st("type").unwrap_or_else(|| "movie".into()),
        name: st("name").unwrap_or_default(),
        poster: st("poster"),
        background: st("background"),
        description: st("description"),
        release_info: st("releaseInfo"),
        imdb_rating: st("imdbRating"),
        runtime: st("runtime"),
    };
    to_item(p)
}

/// Search every add-on catalog that supports `search` (Cinemeta and others): one Movies row and
/// one Series row, merged in add-on order, duplicates removed.
pub async fn search(http: &reqwest::Client, manifests: &[String], query: &str) -> Tab {
    let fetched = join_all(
        manifests
            .iter()
            .map(|u| async move { (u, fetch_json::<Manifest>(http, u).await) }),
    )
    .await;
    let mut cats = Vec::new();
    for (url, m) in fetched {
        let Ok(m) = m else { continue };
        for def in m.catalogs {
            if (def.kind == "movie" || def.kind == "series")
                && def.extra.iter().any(|e| e.name == "search")
                // one search catalog per add-on and type is enough
                && !cats.iter().any(|c: &Catalog| c.base == base_url(url) && c.def.kind == def.kind)
            {
                cats.push(Catalog {
                    addon: m.name.clone(),
                    base: base_url(url),
                    def,
                });
            }
        }
    }
    let q = percent(query);
    let results = join_all(cats.iter().map(|c| {
        let url = format!(
            "{}/catalog/{}/{}/search={q}.json",
            c.base, c.def.kind, c.def.id
        );
        async move {
            match fetch_json::<CatalogResp>(http, &url).await {
                Ok(r) => (c.def.kind.clone(), r.metas),
                Err(e) => {
                    eprintln!("search {url}: {e}");
                    (c.def.kind.clone(), Vec::new())
                }
            }
        }
    }))
    .await;
    let mut rows = Vec::new();
    for (kind, title) in [("movie", "Movies"), ("series", "Series")] {
        let mut items: Vec<Item> = Vec::new();
        for (_, metas) in results.iter().filter(|(k, _)| k == kind) {
            for m in metas {
                if m.name.is_empty() || items.iter().any(|i| i.id == m.id) {
                    continue;
                }
                items.push(to_item(m.clone()));
            }
        }
        // Titles with artwork first (the obscure ones usually have none); order kept otherwise.
        items.sort_by_key(|i| i.poster.is_none());
        items.truncate(ITEMS_PER_ROW);
        rows.push(Row {
            title: title.into(),
            wide: false,
            items,
        });
    }
    Tab {
        name: "Search".into(),
        rows,
    }
}

/// Percent-encode a search text for an add-on URL path segment.
pub fn percent(s: &str) -> String {
    s.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
                (b as char).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// "More like this": Cinemeta's top titles of the same genres (both genres first), without `id`.
pub async fn similar(http: &reqwest::Client, kind: &str, id: &str, genres: &[String]) -> Row {
    let kind = if kind == "series" { "series" } else { "movie" };
    let lists = join_all(genres.iter().take(2).map(|g| {
        let url = format!(
            "https://v3-cinemeta.strem.io/catalog/{kind}/top/genre={}.json",
            percent(g)
        );
        async move {
            fetch_json::<CatalogResp>(http, &url)
                .await
                .map(|r| r.metas)
                .unwrap_or_default()
        }
    }))
    .await;
    let in_all = |mid: &str| lists.iter().all(|l| l.iter().any(|m| m.id == mid));
    let mut items: Vec<(bool, Item)> = Vec::new();
    for m in lists.iter().flatten() {
        if m.id == id || m.name.is_empty() || items.iter().any(|(_, i)| i.id == m.id) {
            continue;
        }
        items.push((in_all(&m.id), to_item(m.clone())));
    }
    items.sort_by_key(|(both, i)| (!both, i.poster.is_none()));
    Row {
        title: "More like this".into(),
        wide: false,
        items: items
            .into_iter()
            .map(|(_, i)| i)
            .take(ITEMS_PER_ROW)
            .collect(),
    }
}
