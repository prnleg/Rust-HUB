//! Temperature for the status bar / screensaver.
//! Location: HUB_LAT + HUB_LON (+ HUB_CITY) if set, else looked up ONCE from the public IP
//! (ip-api.com) and saved in the cache dir. Weather: Open-Meteo (no account), cached 30 min.

use std::path::Path;
use std::time::{Duration, Instant};

use hub_protocol::Weather;
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

const TTL: Duration = Duration::from_secs(30 * 60);

#[derive(Clone, Serialize, Deserialize)]
struct Location {
    lat: f64,
    lon: f64,
    city: String,
}

#[derive(Default)]
pub struct WeatherCache {
    loc: Mutex<Option<Location>>,
    last: Mutex<Option<(Instant, Weather)>>,
}

#[derive(Deserialize)]
struct IpApi {
    status: String,
    lat: f64,
    lon: f64,
    #[serde(default)]
    city: String,
}

#[derive(Deserialize)]
struct OpenMeteo {
    current: Current,
}

#[derive(Deserialize)]
struct Current {
    temperature_2m: f32,
    weather_code: u8,
}

async fn location(
    http: &reqwest::Client,
    cache_dir: &Path,
    c: &WeatherCache,
) -> Result<Location, String> {
    let mut loc = c.loc.lock().await;
    if let Some(l) = loc.as_ref() {
        return Ok(l.clone());
    }
    let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    let l = if let (Some(lat), Some(lon)) = (env("HUB_LAT"), env("HUB_LON")) {
        Location {
            lat: lat.parse().map_err(|_| "bad HUB_LAT")?,
            lon: lon.parse().map_err(|_| "bad HUB_LON")?,
            city: env("HUB_CITY").unwrap_or_default(),
        }
    } else {
        let file = cache_dir.join("location.json");
        match tokio::fs::read(&file)
            .await
            .ok()
            .and_then(|b| serde_json::from_slice::<Location>(&b).ok())
        {
            Some(l) => l,
            None => {
                let r: IpApi = http
                    .get("http://ip-api.com/json/?fields=status,lat,lon,city")
                    .send()
                    .await
                    .map_err(|e| e.to_string())?
                    .json()
                    .await
                    .map_err(|e| e.to_string())?;
                if r.status != "success" {
                    return Err("ip location lookup failed".into());
                }
                let l = Location {
                    lat: r.lat,
                    lon: r.lon,
                    city: r.city,
                };
                let _ = tokio::fs::write(&file, serde_json::to_vec(&l).unwrap_or_default()).await;
                eprintln!("weather: location from IP: {}", l.city);
                l
            }
        }
    };
    *loc = Some(l.clone());
    Ok(l)
}

pub async fn get(
    http: &reqwest::Client,
    cache_dir: &Path,
    c: &WeatherCache,
) -> Result<Weather, String> {
    if let Some((at, w)) = c.last.lock().await.as_ref()
        && at.elapsed() < TTL
    {
        return Ok(w.clone());
    }
    let l = location(http, cache_dir, c).await?;
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={:.3}&longitude={:.3}&current=temperature_2m,weather_code&timezone=auto",
        l.lat, l.lon
    );
    let r: OpenMeteo = http
        .get(&url)
        .send()
        .await
        .map_err(|e| e.to_string())?
        .json()
        .await
        .map_err(|e| e.to_string())?;
    let w = Weather {
        temp_c: r.current.temperature_2m,
        code: r.current.weather_code,
        city: l.city,
    };
    *c.last.lock().await = Some((Instant::now(), w.clone()));
    Ok(w)
}
