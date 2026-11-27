# 05 · Phases

Each phase ends with something the owner tests on the TV. Status: ⬜ todo · 🔄 in progress · ✅ done.

| # | Phase | Status |
|---|---|---|
| 0 | mpv spike on the Pi (deal-breaker test) | ✅ 2026-11-26 direct play passed; transcoded seek needs hub-server (D21) |
| 1 | Shell skeleton on the Mac | ✅ 2026-11-26 (reviewed on the TV in phase 2) |
| 2 | Shell on the Pi + launchers | ✅ 2026-11-26 (owner-tested: launchers, status bar, Power) |
| 3 | hub-server v0 + catalogs | 🔄 server live (Docker :7070), real rows + posters in the shell; TV test + Stremio account import left |
| 4 | Watch MVP (title page, stream picker, player) | 🔄 ✅ 2026-11-27 (4a title page/streams/player, 4b overlay, 4c own transcoder, 4d resume + Continue watching — all owner-tested) |
| 5 | Rust-HUB becomes the default at boot | ✅ 2026-11-26 (reboot-tested); **Kodi removed 2026-11-27** |
| 6 | Phone web app (remote, keyboard, Send to TV) | ⬜ parked by owner |
| 7 | v1 features | 🔄 2026-11-27 built: Search, YouTube, Settings, Stremio sign-in + My list, Games apps + WoL, BT speaker, connecting screens — **TV tests pending**, next batch planned: see [11-next.md](11-next.md) |
| 8 | Later / polish | 🔄 player menus smooth (owner-tested); rest in [11-next.md](11-next.md) |

---

## Phase 0 · mpv spike on the Pi
**Goal:** prove the Pi can play our streams well with mpv, controlled from outside. If this fails, stop or rethink.
- Install `mpv` (apt, low priority). Kodi untouched.
- Find the best options: `--vo=gpu --gpu-context=drm` vs `--vo=drm`, `--hwdec=v4l2m2m-copy` vs `drm`, at 1080p.
- Control via JSON IPC: seek, pause, change audio/subtitle track, read position.
- Measure: RAM, CPU, dropped frames.

**Remote (me):** install, start/stop mpv through scripts, collect logs and stats.
**TV test (owner), 2026-11-26:**
- [x] x264 1080p Stremio stream: smooth, sound OK ("perfectly")
- [x] Seek 10 s / 30 s / 5 min / -1 min: correct, ~1.5 s to resume; pause/resume OK
- [x] Audio track switch (pt-BR AC3 5.1 <-> eng AAC) and external subtitles (OpenSubtitles add-on, pt-BR + eng): OK, in sync
- [x] HEVC via stremio-server hlsv2: plays smoothly (14 s to start, 0 drops)
- [ ] HEVC seek outside the buffer: **fails** (mpv/ffmpeg HLS reads every audio segment, never reaches the target). Even `start=` fails. -> D21
- [x] Back to Kodi cleanly

**Measured:** mpv `--vo=gpu --gpu-context=drm --hwdec=v4l2m2m` = zero-copy (drmprime overlay plane), 0-1 dropped frames,
system CPU ~27%, mpv RSS 150-168 MB with a 50 MiB demuxer cache (can be lowered). Harmless log noise:
`h264_v4l2m2m: Frame tracking failure`. mpv also detects the Xbox controller by itself (`--input-gamepad`).

## Phase 1 · Shell skeleton (Mac)
**Goal:** first look and feel.
- Cargo workspace, `rust-hub` crate, Slint UI.
- Home screen with tabs/tiles, focus movement, fake data rows with posters.
- Keyboard + controller input layer; English/Portuguese switch.

**TV test:** none yet. **Owner on the Mac:** look, feel, layout feedback (`cargo run`).

## Phase 2 · Shell on the Pi + launchers
**Goal:** it runs on the Pi and can hand the screen to the other apps.
- Cross-build in Docker on the home server; deploy script.
- `rust-hub.service` (not at boot yet; started from Kodi or SSH).
- Games / AirPlay / Kodi tiles start the services and come back.
- Power menu; status bar (PC/server online, undervoltage).
- Decide the mpv screen handoff.
- Measure RAM + smoothness vs Kodi/Mimic LR.

**TV test (2026-11-26):**
- [x] Moves smoothly ("feels smooth"); tab switch needed a dim transition + animated tab bar (done)
- [x] Games, AirPlay, Kodi open (fade to black). Return goes to Kodi until phase 5
- [x] Controller works
- [ ] Power menu (built 2026-11-26: Power tab, 2nd press of A confirms reboot/shutdown), status bar (PC / Server dots, "Low power")
- Measured: RSS 84 MB (52 MB shared), idle CPU 0.5%; 15-23 FPS while moving at 1080p (FemtoVG).
- Learned: group `opacity` and rounded `clip` are expensive on VideoCore IV; rebuilding a page on tab switch causes a hitch
  (all pages are now built once). Kernel CRIT messages (undervoltage) printed on the console -> `kernel.printk = 2 4 1 3`.

## Phase 3 · hub-server v0 + catalogs
**Goal:** real content on screen.
- hub-server in Docker (CPU-limited); add-on manager; Stremio account import; image service.
- Shell shows real catalog rows with posters.

**Built 2026-11-26 (owner away):**
- `crates/hub-server` (axum, Docker `hub-server`, port 7070, cpus 2, 512 MB cap; ~6 MB RAM idle).
  Add-ons from Rivulet's list (HUB_ADDONS in `deploy/hub-server-compose.yml`). `/api/home` -> Home/Movies/Series rows
  (Cinemeta Popular/Featured, Torrent Catalogs Top seeded). Cached 30 min.
- `/img/poster/<key>` 192x288 JPEG with rounded corners baked in; `/img/hero/<key>` 1920x450 with left/top/bottom fades
  baked in. Disk cache in `~/rust-hub-server/cache`.
- `crates/hub-protocol`: shared JSON types.
- Shell: fetches home on start (retry 30 s, refresh 30 min), posters lazily around the focus (2 threads, LRU 80 decoded),
  hero backdrop after 220 ms on a title (LRU 3). `--demo` for offline/Mac.
- Pi measured with real content: RSS 92 MB (anon 39 MB). Screens: `docs/screens/phase3-*.png`.

**TV test:**
- [ ] Your Stremio add-ons/catalogs appear
- [ ] Posters load fast; scrolling stays smooth
- [ ] Stremio account import (needs the owner's login, entered by them)

## Phase 4 · Watch MVP
**Goal:** watch an episode end to end without Kodi.
- Title page, seasons/episodes, smart stream picker + "best playable".
- Playback decision (direct vs transcode) on the server.
- mpv overlay: seek bar, tracks, resume, next-episode prompt.
- Settings screen (languages, server, dead zone).

**TV test:**
- [ ] Movie + series episode, x264 and HEVC
- [ ] Seek, tracks, resume after stop
- [ ] Next-episode prompt

## Phase 5 · Default at boot
**Goal:** Rust-HUB replaces Kodi as the home screen (one boot change, owner at home).
- `rust-hub.service` enabled, Kodi disabled at boot (still a tile).
- systemd restart + watchdog; crash/offline screens.
- One week of daily use ("Kodi-free week"), bug list.

## Phase 6 · Phone web app
- Pairing with QR code; remote; keyboard for search; Send to TV; iOS Shortcut; add-on management; logs.

## Phase 7 · v1 features
- Done 2026-11-27 (TV tests pending, [11-next.md](11-next.md)): Search, YouTube (1080p, 60 fps via
  server), Settings, Stremio sign-in + My list, Games app list + Wake-on-LAN, Bluetooth speaker,
  connecting screens, player backup sources + exit confirm.
- Next: Now Playing (Bluetooth), bigger Settings, trailers, two-way Stremio sync, Up next — order and
  details in [11-next.md](11-next.md).
- Still open: profiles, self-update, stats overlay.

## Phase 8 · Later / polish
- Ambient mode, trailers, cast pages, SponsorBlock, CEC, BT pairing screen, AirPlay idle screen restyle.
