# 02 · Current state (2026-11-27)

Full system history and Pi rules: the companion author's Pi setup notes (separate, private).

## Hardware & network

| Machine | Facts that matter for Rust-HUB |
|---|---|
| **Pi 3 Model B** (the TV box, Wi-Fi 2.4 GHz) | 1 GB RAM, 4x Cortex-A53, VideoCore IV (GLES 2.0), 32-bit Pi OS Bookworm, `vc4-fkms-v3d`. H.264 hardware decode only (v4l2m2m). **Weak PSU** (undervoltage), no-name SD card. |
| **Home server** (the home server, wired) | Ryzen 7 PRO 1700, 31 GB RAM, Debian 13, Docker. Runs other important services: always CPU-limit our containers. |
| **Gaming PC** (the gaming PC) | Windows, Sunshine, RTX 4070 Ti. |
| **Mac** | Apple Silicon. Rust 1.100 (+ clippy, rustfmt) installed (`~/.cargo/bin`, not on PATH yet) + target `armv7-unknown-linux-gnueabihf`. Homebrew is broken (Intel install, no Rosetta). |
| **TV** | 1080p LCD; GUI runs at 720p, video at 1080p. |

## Software on the Pi today

| Piece | State |
|---|---|
| `rust-hub.service` (boot default) | Home / Movies / Series / Search / Games / AirPlay / Settings / Power. RSS ~93 MB |
| `hub-player.service` (mpv 0.35 + `hub.lua`) | Overlay with animations, track menus, "Stop watching?" on B, backup sources (D34), YouTube audio-file |
| `moonlight.service` + `hub-moonlight` | Sunshine app chosen on the Games tab; Wake-on-LAN (D41); `hub-splash` connecting screen (D42) |
| `uxplay.service` + `hub-airplay-screen` | AirPlay the device name (ui.device_name); splash card, text fallback |
| Bluetooth speaker (`hub-bt-speaker`, BlueALSA) | Off by default; Settings turns on / opens 2-min pairing (D43) |
| `hub-home-button`, `hub-go-home` | Xbox/B leaves AirPlay and the player; every app exit returns to Rust-HUB |
| Kodi | Removed 2026-11-27 (D33) |
| RAM | ~670 MB available with Rust-HUB on screen |

## Software on the home server today

| Piece | State |
|---|---|
| `stremio/server` (Docker, ports 11470/12470) | Torrent streaming engine |
| hub-server (Docker `hub-server`, port **7070**) | Catalogs, TV-sized images, meta/streams, HEVC→H.264 transcoder, history, weather, search, Stremio account, YouTube (yt-dlp + Deno) |

## Accounts / external

- Stremio account: optional sign-in from Settings (D39); hub-server keeps only the auth key.
- YouTube: no account; yt-dlp on the server.
- Spotify Connect: dead (Spotify blocks librespot). Use AirPlay or the Bluetooth speaker.

## Rust-HUB code

- `crates/rust-hub`: shell (Slint 1.19). Modules: `main` (app, pages, saver), `nav` (unit-tested),
  `details` (title page, picker, play request), `search`, `settings` (prefs, sign-in), `games`,
  `content` (hub-server calls, image loader), `status`, `gamepad`, `snapshot` (`--snapshot`, `--splash`).
- `crates/hub-server`: `addons`, `title`, `images`, `transcode`, `history`, `weather`, `account`, `youtube`.
- `crates/hub-protocol`: shared JSON types.
- `player/`: hub-player, hub.lua, input.conf. `deploy/`: build/deploy scripts and Dockerfiles.
- Review: `rust-hub --snapshot out.png [actions...]` (`type:some_text` types into Search);
  `HUB_SPLASH_OUT=x.png rust-hub --splash "Title" "Text" "Hint"`.
