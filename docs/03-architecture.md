# 03 · Architecture

## Big picture

```
           Phone / Mac (browser)                        Internet
       remote, typing, "Send to TV"              Stremio add-ons (Torrentio,
                   |                              Cinemeta, OpenSubtitles, ...)
                   v                              Stremio API (account sync)
+--------------------- Home server 192.168.15.3 (Docker) ---------------------+
|  hub-server (Rust, axum, SQLite)                                            |
|   - add-on manager: calls Stremio add-ons, merges + caches responses        |
|   - Stremio account import: add-on list + library                           |
|   - image service: resize/crop/blur posters + backdrops to exact UI sizes   |
|   - profiles, history, continue watching, watchlist                         |
|   - playback decision: direct play vs transcode (HEVC/AV1/10-bit -> H.264)  |
|   - YouTube via yt-dlp                                                      |
|   - phone web app (remote, keyboard, Send to TV), WebSocket events to Pi    |
|  stremio-server (existing): torrents + HLS transcoder                       |
+-----------------------------------------------------------------------------+
                   | HTTP + WebSocket, LAN only
                   v
+--------------------- Pi 3 -------------------------------------------------+
|  rust-hub shell (Rust + Slint, linuxkms, GLES2)                             |
|   - UI + focus navigation, gamepad input, i18n                              |
|   - starts/stops: mpv, moonlight.service, uxplay.service, kodi.service      |
|  mpv (child process): hw H.264, JSON IPC socket, our overlay Lua script     |
+-----------------------------------------------------------------------------+
```

## Components

### rust-hub shell (Pi)
- **UI**: Slint. On the Pi: `backend-linuxkms` (draws straight to DRM/KMS, no X/Wayland) with the
  FemtoVG GLES2 renderer. On the Mac: `winit` backend for development.
- **Input**: `gilrs` (evdev) for the Xbox controller; our own dead zone, key repeat and mapping
  to focus events. Keyboard works too (dev + emergencies).
- **Core**: `tokio` runtime on a background thread; talks to hub-server over HTTP/WebSocket and
  pushes results into the Slint models on the UI thread.
- **Images**: fetched already resized from the server, decoded off the UI thread, small LRU cache in RAM.
- **Modes**: the shell owns the screen except while mpv, Moonlight, UxPlay or Kodi run.

### Player (mpv)
- Separate process, started by the shell, controlled over the JSON IPC socket
  (`loadfile`, `seek`, `set aid/sid`, `observe_property time-pos`...).
- Owns the display while playing (no compositing cost; crash doesn't take the shell down).
- Our overlay (seek bar, track menus, next episode) as an mpv Lua script, styled like the shell.
- Progress reported to hub-server (resume, continue watching).

### hub-server (home server)
- Rust + `axum`, SQLite (`sqlx`), `image` crate, `yt-dlp` in the container.
- Docker, CPU-limited (`cpus`, `cpu_shares`), next to stremio-server.
- Caches add-on responses and resized images on disk (server has room; Pi has none).

### hub-protocol (shared crate)
- Stremio types (Manifest, MetaPreview, Meta, Stream, Subtitle) and our API types, used by both sides.

## Process / screen ownership

```
rust-hub.service (default at boot)
   |-- mpv (child)                       shell hides, mpv owns DRM; exit -> shell redraws
   |-- moonlight.service / uxplay.service / kodi.service
          systemd Conflicts= stops the shell; their ExecStopPost starts rust-hub.service again
```
How the shell gives the display to mpv (release DRM master vs exit and restart) is decided in phase 2.

## Data flow: playing an episode

1. Shell asks hub-server: catalog -> meta (seasons, episodes) -> streams for episode.
2. hub-server queries every enabled add-on in parallel, merges, ranks, labels each stream
   (resolution, codec, size, seeders, "plays direct" / "needs transcode").
3. User picks (or "best playable"). hub-server returns the final URL: direct, or stremio-server HLS.
4. Shell starts mpv with that URL + preferred audio/subtitle languages + resume position.
5. mpv overlay handles controls; progress goes back to hub-server every few seconds.

## API sketch (hub-server, JSON over HTTP)

| Endpoint | Purpose |
|---|---|
| `GET /api/home?profile=` | Rows for the home screen (continue watching, catalogs) |
| `GET /api/catalog/:type/:id?skip=` | Catalog page |
| `GET /api/meta/:type/:id` | Title details + episodes |
| `GET /api/streams/:type/:id` | Ranked, labelled streams |
| `POST /api/play` | Resolve chosen stream -> playable URL (direct or transcode) |
| `POST /api/progress` | Position updates |
| `GET /img/:size/:url-hash` | Resized image |
| `GET /api/search?q=` | Search across add-ons |
| `WS /api/events` | Push to the Pi: Send to TV, phone keyboard text, remote keys |
| `GET /` | Phone web app |

## Tech stack

| Area | Choice |
|---|---|
| Language | Rust (stable), Cargo workspace |
| UI | Slint (`.slint` markup + Rust), FemtoVG renderer |
| Async / HTTP | tokio, reqwest (rustls), axum |
| Storage | SQLite on the server; Pi keeps only a small config file |
| Player | mpv 0.35 (Pi OS package) |
| Gamepad | gilrs |
| i18n | Slint `@tr()` + gettext catalogs (en, pt-BR) |
| Build for Pi | Docker on the home server, Debian bookworm armhf sysroot, target `armv7-unknown-linux-gnueabihf` |
| Deploy | rsync + systemd units |

## Security

- Everything LAN only. hub-server not exposed to the internet.
- Phone web app and Pi share a token (QR code on the TV to pair a phone).
- Stremio account token stored only on the server.
