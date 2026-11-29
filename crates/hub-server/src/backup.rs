//! Small backups from the TV box (game saves and memory cards): kept on this server so a new SD
//! card or a broken one doesn't lose them.
//!
//!   POST /api/backup/{name}         body = a .tar.gz (up to 64 MB) → stored, the 10 newest kept
//!   GET  /api/backup/{name}/latest  → the newest one
//!
//! Stored in `<cache>/backups/<name>/<unix time>.tar.gz`. An upload equal to the newest copy is
//! not stored again.

use axum::body::Bytes;
use axum::extract::{Path, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};

use crate::Shared;

pub const MAX: usize = 64 << 20;
const KEEP: usize = 10;

fn valid(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 32
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

async fn copies(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    if let Ok(mut rd) = tokio::fs::read_dir(dir).await {
        while let Ok(Some(e)) = rd.next_entry().await {
            let p = e.path();
            if p.extension().is_some_and(|x| x == "gz") {
                v.push(p);
            }
        }
    }
    v.sort(); // fixed-width unix times: oldest first
    v
}

pub async fn put(State(st): State<Shared>, Path(name): Path<String>, body: Bytes) -> Response {
    if !valid(&name) {
        return (StatusCode::BAD_REQUEST, "bad name").into_response();
    }
    if body.len() < 2 || body[..2] != [0x1f, 0x8b] {
        return (StatusCode::BAD_REQUEST, "not a .tar.gz").into_response();
    }
    let dir = st.cache_dir.join("backups").join(&name);
    if let Err(e) = tokio::fs::create_dir_all(&dir).await {
        return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    let list = copies(&dir).await;
    if let Some(last) = list.last()
        && tokio::fs::read(last).await.is_ok_and(|b| b == body)
    {
        return (StatusCode::OK, "unchanged").into_response();
    }
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let file = dir.join(format!("{now:011}.tar.gz"));
    let tmp = dir.join(format!(".{now:011}.part"));
    if let Err(e) = tokio::fs::write(&tmp, &body).await {
        return (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response();
    }
    let _ = tokio::fs::rename(&tmp, &file).await;
    let list = copies(&dir).await;
    for old in list.iter().take(list.len().saturating_sub(KEEP)) {
        let _ = tokio::fs::remove_file(old).await;
    }
    (StatusCode::CREATED, "saved").into_response()
}

pub async fn latest(State(st): State<Shared>, Path(name): Path<String>) -> Response {
    if !valid(&name) {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let dir = st.cache_dir.join("backups").join(&name);
    let Some(last) = copies(&dir).await.pop() else {
        return StatusCode::NOT_FOUND.into_response();
    };
    match tokio::fs::read(&last).await {
        Ok(b) => ([(header::CONTENT_TYPE, "application/gzip")], b).into_response(),
        Err(_) => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn names() {
        assert!(super::valid("retro"));
        assert!(super::valid("retro-2"));
        assert!(!super::valid("../x"));
        assert!(!super::valid("Retro"));
        assert!(!super::valid(""));
    }
}
