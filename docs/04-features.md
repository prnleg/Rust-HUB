# 04 · Features

Priority: **MVP** = needed to replace Kodi day to day · **v1** = first big upgrade · **later** · **idea** (unsure).
Phase numbers refer to `05-phases.md`.

## Home
| Feature | Priority | Phase |
|---|---|---|
| Top tabs/tiles: Watch, Games, AirPlay, Kodi, Settings, Power | MVP | 1 |
| Clock, status bar (PC online, server online, Pi undervoltage/temperature warning) | MVP | 2 |
| Hero area: backdrop + title + synopsis of the focused item | MVP | 4 |
| Continue Watching row, Next Episode row | v1 | 7 |
| Ambient/screensaver mode (backdrop slideshow + clock + temperature) | ✅ done 2026-11-26 | 3 |
| Temperature in the top bar + screensaver | ✅ done 2026-11-26 | 3 |

## Profiles
| Feature | Priority | Phase |
|---|---|---|
| Profile picker at start (avatar + name), per-profile history/watchlist/languages | v1 | 7 |
| Optional PIN per profile | idea | |

Cost on the Pi: negligible (profiles live in the server DB; the Pi holds the current one).

## Watch (Stremio ecosystem)
| Feature | Priority | Phase |
|---|---|---|
| Import add-ons + library from the Stremio account | MVP | 3 |
| Catalog rows from add-ons (Cinemeta, Torrentio catalogs, ...) | MVP | 3 |
| Title page: backdrop, poster, synopsis, rating, seasons/episodes, watched marks | MVP | 4 |
| **Smart stream picker**: grouped by quality, "plays direct" vs "transcode" badges, hides CAM/3D/4K-only, sizes, seeders | MVP | 4 |
| "Best playable" one-button auto-pick (remember per show) | MVP | 4 |
| Search (controller keyboard + phone typing) | v1 | 6 |
| Watchlist / library (synced from Stremio) | v1 | 7 |
| Subtitles via OpenSubtitles add-on, preferred languages, auto-select | v1 | 7 |
| Add-on management (install/remove by URL) from the phone page | v1 | 6 |
| Trailers (YouTube via server) | later | 8 |
| Cast/crew pages, "more like this" | later | 8 |
| Write watch progress back to the Stremio account | idea | |
| Skip intro for anime (AniSkip) | idea | |

## Player (mpv + our overlay)
| Feature | Priority | Phase |
|---|---|---|
| Play/pause, seek 10 s / 30 s, hold to scrub, seek bar with time | MVP | 0, 4 |
| Audio + subtitle track menu | MVP | 0, 4 |
| Resume from last position | MVP | 4 |
| Next-episode prompt at the end (no surprise autoplay) | MVP | 4 |
| Subtitle size / delay, audio delay | v1 | 7 |
| Stats overlay (dropped frames, bitrate, direct vs transcode) | v1 | 7 |
| Playback speed | later | |

## Send to TV / phone
| Feature | Priority | Phase |
|---|---|---|
| Phone web app: d-pad, back, home, play/pause, seek, volume | v1 | 6 |
| Phone keyboard: type into the TV's search field | v1 | 6 |
| Send to TV: paste/share a link (YouTube, direct video, magnet, IMDb/Stremio link) | v1 | 6 |
| iOS Shortcut "Play on the device name" in the share sheet | v1 | 6 |
| Pair phone with QR code on the TV | v1 | 6 |
| Now-playing card on the phone | later | 8 |

## YouTube
| Feature | Priority | Phase |
|---|---|---|
| Search + play (yt-dlp on the server picks H.264 <= 1080p30) | v1 | 7 |
| Subscriptions without Google login (channel list stored on server) | later | 8 |
| SponsorBlock skip | later | 8 |

## Games
| Feature | Priority | Phase |
|---|---|---|
| Launch Moonlight (existing service) | MVP | 2 |
| Real Sunshine app list with box art as tiles | v1 | 7 |
| Wake-on-LAN + "waiting for PC" screen | v1 | 7 |
| Quality presets (bitrate / fps) | later | 8 |

## AirPlay
| Feature | Priority | Phase |
|---|---|---|
| Launch UxPlay (existing service + idle return) | MVP | 2 |
| Idle screen in our style | later | 8 |

## Kodi
| Feature | Priority | Phase |
|---|---|---|
| Kodi tile; leaving Kodi returns to Rust-HUB | MVP | 2 |

## System
| Feature | Priority | Phase |
|---|---|---|
| Power menu: restart shell, reboot, shut down | MVP | 2 |
| Settings: server URL, languages (UI/audio/subtitles), dead zone, profile | MVP | 4 |
| UI language English / Português (BR) | MVP | 1 (built in from the start) |
| Crash recovery: systemd restart + watchdog | MVP | 5 |
| Self-update: pull the new binary from the server | v1 | 7 |
| Logs + diagnostics on the phone page | v1 | 6 |
| HDMI-CEC (TV remote, TV on/off) | later | 8 |
| Bluetooth controller pairing screen | later | 8 |

## Other sources (ideas, only if wanted later)
IPTV (M3U + EPG) · Jellyfin · music (Subsonic) · photos (Immich). None are used today.

## Polish backlog (owner notes)
Current list: [11-next.md](11-next.md).
- Player overlay / menus: smoother opening (short fade + slide) — 2026-11-26 ✅ done 2026-11-27.
- Screensaver clock: small dot artifacts on very large text (R13).
