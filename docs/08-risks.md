# 08 · Risks

| # | Risk | Impact | Test / mitigation | When |
|---|---|---|---|---|
| R1 | ~~mpv hw decode under fkms on Pi 3 not smooth~~ | — | **Closed 2026-11-26**: smooth (D20) | Phase 0 |
| R2 | Screen handoff between shell and mpv (DRM master) | Flicker, black screen, hangs | Shell releases DRM while mpv plays, or exits and systemd restarts it; test both | Phase 2 |
| R3 | UI at 1080p too heavy for the Pi 3 GPU (2.25x the pixels of 720p) | Laggy UI, or back to mode switches | Measure 1080p vs 720p in phase 2 (D18). Fallback: 720p UI with one switch per video, or 720p UI + mpv scaling to 720p | Phase 2 |
| R3b | TV off at boot -> no EDID -> Pi falls back to 1024x768 (seen 2026-11-26 00:22 boot) | Wrong resolution until restart | Force 1080p60 in config.txt (`hdmi_group=1`, `hdmi_mode=16`); boot change, owner at home | Before phase 2 |
| R4 | Slint FemtoVG too slow on VideoCore IV | Laggy UI | Flat design, pre-sized images, virtualised rows; software renderer fallback | Phase 2 |
| R5 | Cross-compiling C deps (libinput, gbm, drm, udev) | Build pain | Debian bookworm armhf sysroot in Docker on the server | Phase 2 |
| R6 | Stremio account API is unofficial | Import could break | Also allow add-on URLs by hand; cache the list on the server | Phase 3 |
| R7 | Add-on quirks / slow add-ons | Slow stream lists | Parallel queries with timeouts; show results as they arrive | Phase 3-4 |
| R8 | Server down | No catalogs | Clear offline screen; Games, AirPlay, Kodi still work | Phase 3 |
| R9 | Weak PSU / SD card on the Pi | Crashes, corrupted files | No writes on the Pi; fix hardware (the Pi setup notes step 5) | Ongoing |
| R10 | YouTube changes (yt-dlp breaks) | YouTube stops | Update yt-dlp in the container (self-update job) | Phase 7 |
| R11 | Scope creep | Never finishes | Phases with clear "done when"; MVP first | Ongoing |
| R12 | Own transcoder (D21): restart-on-seek start time, server CPU | Slow seeks on HEVC | Measure in phase 4; fast x264 preset, segment-less stream; prefer x264 releases in the stream picker | Phase 4 |
| R13 | Very large text (screensaver clock, 132 px physical) shows small dot artifacts on the Pi GPU (FemtoVG glyph rendering on VideoCore IV); real font files reduced it, owner accepts it | Cosmetic | Option later: render the clock into an image on the CPU (ab_glyph) once a minute, the GPU then only draws a picture | Later |
