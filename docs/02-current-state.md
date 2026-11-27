# 02 · Current state (2026-11-27)

Full system history and Pi rules: the companion `raspi-hub` project (`SETUP_LOG.md`, `CLAUDE.md`).

## Hardware & network

| Machine | Facts that matter for Rust-HUB |
|---|---|
| **Pi 3 Model B** (192.168.15.139, Wi-Fi 2.4 GHz) | 1 GB RAM, 4x Cortex-A53, VideoCore IV (GLES 2.0), 32-bit Pi OS Bookworm, `vc4-fkms-v3d`. H.264 hardware decode only (v4l2m2m). **Weak PSU** (undervoltage), no-name SD card. |
| **Home server** (192.168.15.3, wired) | Ryzen 7 PRO 1700, 31 GB RAM, Debian 13, Docker. Runs other important services: always CPU-limit our containers. |
| **Gaming PC** (192.168.15.8) | Windows, Sunshine, RTX 4070 Ti. |
| **Mac** | Apple Silicon. Rust 1.100 (+ clippy, rustfmt) installed (`~/.cargo/bin`, not on PATH yet) + target `armv7-unknown-linux-gnueabihf`. Homebrew is broken (Intel install, no Rosetta). |
| **TV** | 1080p LCD; GUI runs at 720p, video at 1080p. |

## Software on the Pi today

| Piece | State | Rust-HUB plan |
|---|---|---|
| Kodi 20.5 | **Removed 2026-11-27** (D33) | — |
| Rivulet + `hub-rivulet-patch` | Removed with Kodi | Replaced by hub-server streams + transcoder |
| `moonlight.service` + `/etc/default/hub-moonlight` (1080p30, 15 Mbps) | Working | Reused as-is (Games tile) |
| `uxplay.service` + `hub-airplay-screen` + idle return | Working | Reused; idle screen redrawn in our style later |
| `hub-home-button` (Xbox/B leaves AirPlay) | Working | Reused; later folded into the shell |
| systemd `Conflicts=` between screen owners | Working | `rust-hub.service` joins the same pattern |
| Xbox controller (BT + USB), dead zone 0.45 left | Working in Kodi | Shell reads it directly (gilrs/evdev), same dead zone |
| ALSA HDMI audio (card b1, 0 dB) | Working | mpv uses ALSA directly |
| mpv 0.35.1 | Installed 2026-11-26 (not running) | Phase 0 TV test |
| RAM | ~673 MB available with Kodi running | Target: more with Rust-HUB |

## Software on the home server today

| Piece | State | Rust-HUB plan |
|---|---|---|
| `stremio/server` (Docker, ports 11470/12470, cpus 6) | Working: torrents + HLS transcode to H.264 | Reused as the streaming/transcode engine |
| hub-server (Docker `hub-server`, port **7070**, `~/rust-hub-server`) | Running since 2026-11-26: add-on rows + TV-sized images | Phase 3+ |

## Accounts / external

- Stremio account: yes (add-ons + library live there). No Trakt, Jellyfin, Plex, Navidrome or Immich.
- Spotify Connect: dead (Spotify blocks librespot). Not part of Rust-HUB.

## Rust-HUB code

Phase 1 (2026-11-26): `crates/rust-hub` builds on the Mac (Slint 1.19, gilrs 0.11).
- Home screen: tabs, hero, rows of cards (demo data), launcher pages, clock, toast.
- Navigation logic in `src/nav.rs` (unit-tested), keyboard + controller (`src/gamepad.rs`, dead zone 0.45, repeat).
- `--snapshot out.png [actions...]` renders headless PNGs (software renderer) for remote review.
  Screens: `docs/screens/`.
