# 07 · Decision log

Newest last. Format: decision · why · date. Change a decision by adding a new entry that replaces it.

| # | Decision | Why | Date |
|---|---|---|---|
| D1 | Build our own TV shell instead of tuning Kodi further | Kodi is heavy for the Pi 3 and Rivulet's UX is weak; we use ~5% of Kodi | 2026-11-26 |
| D2 | Name: **Rust-HUB** | Simple, straight, sounds reliable (owner) | 2026-11-26 |
| D3 | Rust + Slint for the shell | Fast, low RAM, Slint draws directly to KMS on embedded Linux and also runs on the Mac for development | 2026-11-26 |
| D4 | mpv as a separate process, controlled over JSON IPC | Mature hw-decode player with tracks/seek/HLS; crash isolation; no compositing cost | 2026-11-26 |
| D5 | Heavy work on the home server (hub-server) | Pi has 1 GB RAM and a slow CPU; server has 31 GB and 8 cores | 2026-11-26 |
| D6 | Stremio add-on protocol is our add-on system; our own add-ons are Stremio add-ons | Huge existing ecosystem, runs off the Pi, works from the phone's Stremio too | 2026-11-26 |
| D7 | ~~Kodi stays installed as a tile~~ (replaced by D33) | Fallback for anything not built yet; zero cost when not running | 2026-11-26 |
| D8 | Cross-compile in Docker on the home server; never compile on the Pi | Pi 3 compile would take hours and stress the weak PSU | 2026-11-26 |
| D9 | UI in English and Português (BR) | Owner wants both | 2026-11-26 |
| D10 | Design direction: Google TV / Apple TV style | Owner likes their smoothness more than Plex or Stremio | 2026-11-26 |
| D11 | Profiles supported, stored on the server | Negligible cost on the Pi (owner OK if RAM impact is small) | 2026-11-26 |
| D12 | Import add-ons + library from the owner's Stremio account | Owner only uses Stremio; no Trakt/Jellyfin/etc. | 2026-11-26 |
| D13 | ~~Lives in `raspi-hub/rust-hub/`~~ -> own repo `prnleg/Rust-HUB` since 2026-11-27 | Started inside raspi-hub to share context; split once Kodi was gone | 2026-11-26 |
| D14 | LAN only; phone pairing by token/QR | No exposure to the internet | 2026-11-26 |
| D15 | **Strict Pi RAM budget.** Every feature states its Pi RAM cost; anything that can run on the server does. Budget: shell <= 60 MB idle, <= 120 MB browsing; shell + mpv during playback <= 250 MB | 1 GB RAM total; owner's top constraint | 2026-11-26 |
| D16 | Stremio account import (add-ons + library) runs on hub-server; token stays on the server | Zero RAM on the Pi (Q1) | 2026-11-26 |
| D17 | Default UI language: English (Português selectable) | Owner (Q3) | 2026-11-26 |
| D18 | ~~Avoid HDMI mode switches~~ (replaced by D19) | | 2026-11-26 |
| D19 | A 1-2 s blank when a video starts/stops is acceptable. Preferred: screen stays 1080p60 the whole time (UI drawn at 1080p); 720p UI + switch only if 1080p UI isn't smooth and the switch itself is clean. UI animation capped at 30 FPS. No refresh switching during a video | Owner (Q5 clarified). TV EDID accepts 1080p at 24/30/60 Hz; 60 Hz signal + 30 FPS UI halves GPU work while 24p video still gets standard 3:2 cadence | 2026-11-26 |
| D20 | mpv settings on the Pi: `--vo=gpu --gpu-context=drm --hwdec=v4l2m2m --ao=alsa` (video on a DRM overlay plane, zero-copy) | Phase 0: smooth 1080p, 0-1 drops, ~27% CPU | 2026-11-26 |
| D21 | Transcoded streams (HEVC/AV1/10-bit) come from hub-server's own ffmpeg, as one muxed stream; seeking outside the buffer = restart the stream at the new time (like Plex/Jellyfin). Not stremio-server `hlsv2` | mpv cannot seek in stremio-server's split audio/video fMP4 HLS (phase 0) | 2026-11-26 |
| D22 | Images are finished on the server: exact TV size, rounded corners and backdrop fades baked into the JPEG | Slint `Image` has no border-radius and clipping/blending is slow on the Pi GPU; the Pi just draws opaque pictures | 2026-11-26 |
| D23 | Posters load lazily around the focus with an LRU of 80 decoded posters (~13 MB); hero after 220 ms dwell, LRU 3 | RAM budget D15 (measured 92 MB RSS with real content) | 2026-11-26 |
| D24 | Until the Stremio account login exists, hub-server uses the same add-on list as Rivulet (HUB_ADDONS) | Account import needs the owner to type their login; never handled by Claude | 2026-11-26 |
| D25 | Screensaver: after 5 min idle, 3 s fade to black, then server-made 1280x720 backdrops crossfading every 20 s with clock + temperature; any button wakes (press swallowed) | Owner request; ~5 MB extra RAM; GPU scales 720p->1080p for free | 2026-11-26 |
| D26 | Temperature from hub-server: location looked up once from the public IP (ip-api.com, saved in cache), weather from Open-Meteo every 30 min; HUB_LAT/HUB_LON override | 0 MB on the Pi; owner asked for one-time geolocation | 2026-11-26 |
| D27 | Bundle the Inter font (OFL) in the binary; no light weights | Pi's system font faked a light weight -> dotted digits on the GPU; same look on Mac and Pi; +0.7 MB RSS | 2026-11-26 |
| D28 | "Home" app is a setting (`/etc/default/hub-home`, now rust-hub.service); every app exit goes through `hub-go-home` | One place to switch between Kodi and Rust-HUB; guard avoids killing an app being launched | 2026-11-26 |
| D29 | Player = `hub-player.service` (mpv, our controller map in /etc/hub/mpv) taking the screen like Games; Rust-HUB saves where it was (`/tmp/hub-return.json`) and reopens the title page on return | Simple screen hand-over (no DRM sharing); feels continuous | 2026-11-26 |
| D30 | Best stream = direct play, fits the Wi-Fi (movie <= 10 GB, episode <= 4 GB), 1080p > 720p, most seeders | 28 GB BDRips were picked first; Pi Wi-Fi ~10-12 Mbps | 2026-11-26 |
| D31 | Player buttons don't auto-repeat except D-pad seek (6/s after 0.4 s) | Analogue triggers fired dozens of 5-min jumps | 2026-11-26 |
| D32 | Watch history = one JSON file on hub-server (`cache/history.json`), keyed by movie/series id; player reports every 15 s, on pause, quit and end (curl from hub.lua). >= 92% = finished: movie leaves Continue watching, series moves to the next episode | No database needed for one household; 0 MB on the Pi | 2026-11-27 |
| D33 | Kodi removed (packages, ~/.kodi, kodi.service, Rivulet patch, sudo rule, Kodi tab). Backup `raspi-state_2026-11-27_0002.tar.gz`; old files in raspi-hub `retired/kodi/` | Rust-HUB covers everything used daily; frees ~1 GB disk; owner decision. Lost: Kodi's UPnP/DLNA renderer (AirPlay covers the iPhone) | 2026-11-27 |
