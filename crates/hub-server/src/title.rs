//! Title page data: meta (details, seasons/episodes), streams (ranked + labelled), subtitles.
//! Stremio protocol: {base}/meta|stream|subtitles/{type}/{id}.json
//! Direct streams play from stremio-server; heavy ones go through our transcoder (transcode.rs).

use futures::future::join_all;
use hub_protocol::{Episode, Meta, Season, StreamOption, Streams, Subtitle};
use serde::Deserialize;
use serde_json::Value;

use crate::addons::{AddonInfo, fetch_json, to_item_value};

/// stremio-server as the Pi reaches it (torrent -> HTTP), and as stremio-server reaches itself.
fn stremio_public() -> String {
    crate::settings::get().engine_url()
}
/// hub-server as the Pi reaches it.
fn hub_public() -> String {
    crate::settings::get().public_url.clone()
}

/// Subtitle languages offered, in order (Brazilian Portuguese, Portuguese, English).
const SUB_LANGS: &[&str] = &["pob", "por", "eng"];

fn s(v: &Value, k: &str) -> String {
    match v.get(k) {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn num(v: &Value, k: &str) -> Option<u32> {
    match v.get(k) {
        Some(Value::Number(n)) => n.as_u64().map(|x| x as u32),
        Some(Value::String(x)) => x.parse().ok(),
        _ => None,
    }
}

pub async fn meta(
    http: &reqwest::Client,
    addons: &[AddonInfo],
    kind: &str,
    id: &str,
) -> Result<Meta, String> {
    let mut last_err = "no add-on provides meta for this title".to_string();
    for a in addons.iter().filter(|a| a.supports("meta", kind, id)) {
        let url = format!("{}/meta/{kind}/{}.json", a.base, urlencode(id));
        match fetch_json::<Value>(http, &url).await {
            Ok(v) => {
                let Some(m) = v.get("meta") else { continue };
                return Ok(to_meta(m));
            }
            Err(e) => last_err = format!("{url}: {e}"),
        }
    }
    Err(last_err)
}

fn to_meta(m: &Value) -> Meta {
    let item = to_item_value(m);
    let genres = m
        .get("genres")
        .or_else(|| m.get("genre"))
        .and_then(|g| g.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default();
    let mut seasons: Vec<Season> = Vec::new();
    if let Some(videos) = m.get("videos").and_then(|v| v.as_array()) {
        for v in videos {
            let (Some(season), Some(ep)) = (
                num(v, "season"),
                num(v, "episode").or_else(|| num(v, "number")),
            ) else {
                continue;
            };
            if season == 0 {
                continue; // specials / sneak peeks
            }
            let e = Episode {
                id: s(v, "id"),
                season,
                episode: ep,
                title: Some(s(v, "name"))
                    .filter(|x| !x.is_empty())
                    .unwrap_or_else(|| s(v, "title")),
                overview: Some(s(v, "overview"))
                    .filter(|x| !x.is_empty())
                    .unwrap_or_else(|| s(v, "description")),
                released: s(v, "released").chars().take(10).collect(),
            };
            match seasons.iter_mut().find(|x| x.number == season) {
                Some(sn) => sn.episodes.push(e),
                None => seasons.push(Season {
                    number: season,
                    episodes: vec![e],
                }),
            }
        }
    }
    seasons.sort_by_key(|x| x.number);
    for sn in &mut seasons {
        sn.episodes.sort_by_key(|e| e.episode);
        sn.episodes.dedup_by_key(|e| e.episode);
    }
    let trailer = m
        .get("trailerStreams")
        .and_then(|t| t.as_array())
        .and_then(|a| {
            a.iter()
                .find_map(|t| t.get("ytId").and_then(|y| y.as_str()))
        })
        .or_else(|| {
            m.get("trailers").and_then(|t| t.as_array()).and_then(|a| {
                a.iter()
                    .find_map(|t| t.get("source").and_then(|y| y.as_str()))
            })
        })
        .filter(|id| crate::youtube::valid_id(id))
        .map(str::to_string);
    Meta {
        item,
        genres,
        seasons,
        resume: None,
        trailer,
        in_library: None,
    }
}

/// Plain http(s) link without spaces: the only kind passed on to the player (add-ons are
/// third-party code; mpv understands many other schemes).
pub fn web_url(u: &str) -> bool {
    (u.starts_with("http://") || u.starts_with("https://")) && !u.chars().any(char::is_whitespace)
}

fn urlencode(id: &str) -> String {
    id.replace('/', "%2F")
}

#[derive(Deserialize)]
struct StreamsResp {
    #[serde(default)]
    streams: Vec<Value>,
}

#[derive(Deserialize)]
struct SubsResp {
    #[serde(default)]
    subtitles: Vec<Value>,
}

fn heavy_re() -> &'static [&'static str] {
    &[
        "hevc", "x265", "h265", "h.265", "10bit", "10-bit", "av1", "hi10",
    ]
}

/// Turn regional-indicator flag emoji (🇵🇹) into letters ("PT").
fn flags(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let cs: Vec<char> = text.chars().collect();
    let ri = |c: char| (0x1F1E6..=0x1F1FF).contains(&(c as u32));
    let mut i = 0;
    while i + 1 < cs.len() {
        if ri(cs[i]) && ri(cs[i + 1]) {
            let a = char::from(b'A' + (cs[i] as u32 - 0x1F1E6) as u8);
            let b = char::from(b'A' + (cs[i + 1] as u32 - 0x1F1E6) as u8);
            let code = match format!("{a}{b}").as_str() {
                "GB" | "US" => "EN".to_string(),
                "BR" => "PT-BR".to_string(),
                x => x.to_string(),
            };
            if !out.contains(&code) {
                out.push(code);
            }
            i += 2;
        } else {
            i += 1;
        }
    }
    out
}

fn after(text: &str, marker: &str) -> Option<String> {
    let i = text.find(marker)? + marker.len();
    let rest = text[i..].trim_start();
    Some(
        rest.split(['⚙', '\n', '👤', '💾'])
            .next()
            .unwrap_or("")
            .trim()
            .to_string(),
    )
}

fn to_option(addon: &str, v: &Value) -> Option<StreamOption> {
    let name = s(v, "name");
    let title = Some(s(v, "title"))
        .filter(|x| !x.is_empty())
        .unwrap_or_else(|| s(v, "description"));
    let filename = v
        .get("behaviorHints")
        .map(|b| s(b, "filename"))
        .unwrap_or_default();
    let all = format!("{name}\n{title}\n{filename}");
    let low = all.to_lowercase();
    if low.contains("cam")
        && (low.contains("hdcam") || low.contains(" cam ") || low.contains(".cam."))
    {
        return None;
    }

    let quality = if low.contains("2160p") || low.contains("4k") {
        "2160p"
    } else if low.contains("1080p") {
        "1080p"
    } else if low.contains("720p") {
        "720p"
    } else {
        "SD"
    };
    let heavy = heavy_re().iter().any(|k| low.contains(k));
    let codec = if low.contains("av1") {
        "AV1"
    } else if heavy {
        "HEVC"
    } else {
        "H.264"
    };
    let direct = !heavy && quality != "2160p";

    let seeders = after(&title, "👤")
        .and_then(|x| x.split_whitespace().next()?.parse().ok())
        .unwrap_or(0);
    let size = after(&title, "💾").unwrap_or_default();
    let site = after(&title, "⚙️")
        .or_else(|| after(&title, "⚙"))
        .unwrap_or_default();
    let mut langs = flags(&title);
    // Portuguese audio often shows only in the release name (Brazilian groups).
    let pt_words = [
        "dublado",
        "nacional",
        "pt-br",
        "ptbr",
        "pt.br",
        "portugu",
        "dual áudio",
    ];
    // "Legendado" = Portuguese subtitles only, unless it also says dubbed / dual audio.
    let subs_only = low.contains("legendado") && !low.contains("dublado") && !low.contains("dual");
    if !subs_only
        && pt_words.iter().any(|w| low.contains(w))
        && !langs.iter().any(|l| l.starts_with("PT"))
    {
        langs.push("PT-BR".into());
    }
    if low.contains("dual audio")
        || low.contains("dual-audio")
        || low.contains("dual áudio")
        || low.contains("dublado")
    {
        langs.insert(0, "Dual audio".into());
    }
    let release = title.lines().next().unwrap_or("").trim().to_string();

    let url = if let Some(hash) = v.get("infoHash").and_then(|h| h.as_str()) {
        // A torrent hash is 40 hex characters; anything else could walk stremio-server's paths.
        if hash.len() != 40 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let idx = num(v, "fileIdx")
            .map(|i| i.to_string())
            .unwrap_or_else(|| "-1".into());
        let file = format!("{hash}/{idx}");
        let set = crate::settings::get();
        if set.engine == "builtin" && !cfg!(feature = "torrent") {
            return None; // no engine on this server
        }
        // Where the file is served: stremio-server, or our own engine (signed link).
        let source = if set.engine == "builtin" {
            #[cfg(feature = "torrent")]
            {
                let i: usize = idx.parse().unwrap_or(0);
                let sig = crate::engine::sig(set.key.as_deref().unwrap_or(""), hash, i);
                format!("{}/{file}?sig={sig}", stremio_public())
            }
            #[cfg(not(feature = "torrent"))]
            unreachable!()
        } else {
            format!("{}/{file}", stremio_public())
        };
        if direct {
            source
        } else {
            // Our transcoder (H.264 for the Pi); the player adds &t=<seconds> to seek.
            format!("{}/api/transcode?src={}", hub_public(), urlenc_all(&source))
        }
    } else {
        let u = s(v, "url");
        if !web_url(&u) {
            return None;
        }
        u
    };
    Some(StreamOption {
        title: if release.is_empty() {
            filename
        } else {
            release
        },
        quality: quality.into(),
        codec: codec.into(),
        direct,
        size,
        seeders,
        languages: langs.join(" · "),
        source: if site.is_empty() {
            addon.to_string()
        } else {
            format!("{addon} · {site}")
        },
        transcode: !direct && v.get("infoHash").is_some(),
        url,
    })
}

fn urlenc_all(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// "1.3 GB" / "912.76 MB" -> GB
fn size_gb(s: &str) -> Option<f64> {
    let mut it = s.split_whitespace();
    let n: f64 = it.next()?.replace(',', ".").parse().ok()?;
    match it.next()?.to_ascii_uppercase().as_str() {
        "GB" => Some(n),
        "MB" => Some(n / 1024.0),
        "TB" => Some(n * 1024.0),
        _ => None,
    }
}

fn quality_rank(q: &str) -> u32 {
    match q {
        "1080p" => 0,
        "720p" => 1,
        "2160p" => 3,
        _ => 2,
    }
}

pub async fn streams(
    http: &reqwest::Client,
    addons: &[AddonInfo],
    kind: &str,
    id: &str,
) -> Streams {
    let stream_addons: Vec<&AddonInfo> = addons
        .iter()
        .filter(|a| a.supports("stream", kind, id))
        .collect();
    let sub_addons: Vec<&AddonInfo> = addons
        .iter()
        .filter(|a| a.supports("subtitles", kind, id))
        .collect();

    let st = join_all(stream_addons.iter().map(|a| async move {
        let url = format!("{}/stream/{kind}/{}.json", a.base, urlencode(id));
        match fetch_json::<StreamsResp>(http, &url).await {
            Ok(r) => r
                .streams
                .iter()
                .filter_map(|v| to_option(&a.name, v))
                .collect::<Vec<_>>(),
            Err(e) => {
                eprintln!("streams {url}: {e}");
                Vec::new()
            }
        }
    }));
    let su = join_all(sub_addons.iter().map(|a| async move {
        let url = format!("{}/subtitles/{kind}/{}.json", a.base, urlencode(id));
        fetch_json::<SubsResp>(http, &url)
            .await
            .map(|r| r.subtitles)
            .unwrap_or_default()
    }));
    let (st, su) = futures::join!(st, su);

    let mut options: Vec<StreamOption> = st.into_iter().flatten().collect();
    // No transcoder on this device: only streams the player can play directly.
    if !crate::settings::get().transcode {
        options.retain(|o| !o.transcode);
    }
    // Pi Wi-Fi (2.4 GHz) streams ~10-12 Mbps reliably: prefer files that fit.
    let episode = id.contains(':');
    let max_gb = if episode { 4.0 } else { 10.0 };
    let fits = |o: &StreamOption| size_gb(&o.size).is_none_or(|g| g <= max_gb);
    // Direct play first, then "fits the Wi-Fi", then 1080p > 720p > SD > 4K, then seeders.
    options.sort_by(|a, b| {
        b.direct
            .cmp(&a.direct)
            .then(fits(b).cmp(&fits(a)))
            .then(quality_rank(&a.quality).cmp(&quality_rank(&b.quality)))
            .then(b.seeders.cmp(&a.seeders))
    });
    options.truncate(40);
    let best = options
        .iter()
        .position(|o| o.direct && o.seeders >= 5)
        .or(if options.is_empty() { None } else { Some(0) });

    let mut subtitles = Vec::new();
    for lang in SUB_LANGS {
        if let Some(v) = su
            .iter()
            .flatten()
            .find(|v| s(v, "lang") == *lang && web_url(&s(v, "url")))
        {
            subtitles.push(Subtitle {
                lang: lang.to_string(),
                url: s(v, "url"),
            });
        }
    }
    Streams {
        options,
        best,
        subtitles,
    }
}
