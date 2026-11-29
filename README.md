# Rust-HUB

**A fast, modern TV home screen for small Linux boards — written in Rust.**
Movies and series from the Stremio add-on ecosystem, live TV, YouTube, retro games, game streaming
from your PC, AirPlay, a Bluetooth speaker and a phone remote, all driven with a game controller.
Made to feel like Google TV / Apple TV on a 1 GB Raspberry Pi 3.

![Home](docs/screens/home.png)

## Features

| | |
|---|---|
| ![Title page](docs/screens/title.png) | **Watch** — catalogs from Stremio add-ons (Cinemeta, Torrentio, your own account), title pages with trailers, the best stream picked for your Wi-Fi, resume, Continue watching, Up next, subtitles and audio in your language. |
| ![Live TV](docs/screens/tv.png) | **Live TV** — free Pluto TV channels for your country, broadcasters' official 24/7 YouTube lives, and an antenna through tvheadend; grouped (Open TV, News, Sports, …), favorites, Up / Down to change channel. |
| ![Search](docs/screens/search.png) | **Search** — on-screen keyboard made for a controller, or type on your phone; movies, series, YouTube and your games together. |
| ![YouTube](docs/screens/youtube.png) | **YouTube** — up to 1080p (60 fps videos converted to 1080p30 on the server for small boards); queue videos from the phone. |
| ![Retro games](docs/screens/retro.png) | **Retro games** — SNES, NES, Mega Drive, Game Boy, PlayStation and more with RetroArch, emulators picked for a Pi 3; box art, A–Z rows for big collections, progress kept on quit, saves backed up. Add games from the phone. |
| ![Games](docs/screens/games.png) | **PC games** — your Sunshine apps with Steam box art; Moonlight streaming; wakes the PC with Wake-on-LAN. |
| ![Now Playing](docs/screens/nowplaying.png) | **Bluetooth speaker** — phones play music through the TV; Now Playing with album art; control the phone with the controller. |
| ![Settings](docs/screens/settings.png) | **Settings** — playback, screen, Bluetooth, games, Stremio account, system (Wi-Fi, speed test, power check), phone remote pairing. |

Also: **AirPlay** mirroring (PIN for new devices), a **screensaver** with backdrops, clock and
weather, **Stremio account** sync both ways, **skins**, a button guide on the View button, and a
screen that fits any TV (1080p, 720p, older 4:3 sets).

![Buttons](docs/screens/help.png)

### Skins

Change the whole look without rebuilding — colours, shapes, card sizes, tabs, fonts, a background
picture. Pick one in Settings or [make your own](docs/skins.md) as a folder with a `skin.toml`.

| Default | OLED Black | Sunset |
|---|---|---|
| ![Default](docs/screens/skin-default.png) | ![OLED Black](docs/screens/skin-oled.png) | ![Sunset](docs/screens/skin-sunset.png) |

### Phone remote

<img src="docs/screens/remote.png" width="260" align="right" alt="Phone remote">

Scan a QR code on the TV once (Settings → System → Phone remote) and your phone becomes a remote
with a keyboard: type a search, paste a YouTube link to play it on the TV, control the player.
Paired phones only.

| Connecting to the PC | AirPlay |
|---|---|
| ![Games splash](docs/screens/splash-games.png) | ![AirPlay splash](docs/screens/splash-airplay.png) |

<br clear="right">

## Light on purpose

On a Raspberry Pi 3 (1 GB): the home screen uses ~95 MB, the phone remote 2 MB, the home-button
helper 2 MB; ~680 MB stay free. Videos play with the GPU decoder (mpv, zero-copy H.264). Heavy work —
catalogs, artwork resizing, HEVC→H.264 conversion, YouTube — can run on a home server, or on the
box itself when it's strong enough.

## Two ways to run it

- **Standalone** — everything on one box, with a built-in torrent engine (no extra server). Pi 4 /
  Pi 5 / Orange Pi / mini PC.
- **Split** — the box shows and plays; a "server" does the heavy lifting. Any computer at home
  that stays on and runs Docker (an old PC, a NAS). Pi 3.

Same code, one config file (`/etc/rust-hub/hub.toml`). Each part is optional and features adapt
to what's installed: no PC → no PC row; no RetroArch → no retro games; no server → standalone.
→ [Install guide](docs/install.md) (with a feature table for both setups)

## Secure by default

- **Only your home network gets in.** A firewall on the box, an allow-list on the server, and a
  gate in front of stremio-server (which has no password of its own).
- **The server needs a shared key** and never fetches addresses on your home network for others.
- **Video players and receivers run sandboxed** (mpv, UxPlay, Moonlight, RetroArch).
- **The phone remote needs pairing** (QR code on the TV).
- **New devices prove they can see the TV:** AirPlay needs a PIN, and Bluetooth needs a code typed on the phone.

→ [Security](docs/12-security.md): threat model, tests, and what is accepted.

## What talks to what

Nothing here needs to be reachable from the internet. No account is needed, and there is no
tracking or telemetry.

| From → to | Port | What |
|---|---|---|
| TV box → server (hub-server) | 7070 | Catalogs, images, YouTube links, live TV, conversion, game-save backups. Key + allow-list. |
| TV box → server (stremio-server) | 11470 | Torrent video. Allow-list gate. |
| TV box → gaming PC (Sunshine) | 47984–48010 | Moonlight streaming, after pairing with a PIN. Wake-on-LAN packet when the PC is off. |
| Phone → TV box | 8080 | Phone remote, paired phones only. |
| iPhone / Mac → TV box | 7000–7100 | AirPlay, PIN once per device. |
| Phone ↔ TV box | Bluetooth | Speaker, only paired phones. Pairing only for 2 minutes after you start it. |
| Server → internet | 443 | The Stremio add-ons you choose (and the artwork they point to); your Stremio account if you sign in (api.strem.io); YouTube (yt-dlp); Pluto TV; weather (Open-Meteo) for an approximate location from the server's IP (ip-api.com); album art (iTunes Search); box art (Steam, libretro-thumbnails on GitHub). |
| TV box → internet | 443 | Only the video itself when the source is a direct web link (YouTube, Pluto TV, web streams). Everything else goes through the server; standalone, the box does the server's list itself. |

**Plain HTTP on your home network:** traffic between the box and the server isn't encrypted,
because a Pi 3 can't spare the CPU. Keep the Wi-Fi password private, and put guests on a guest
network.

## Build it

```
cargo run -p rust-hub -- --demo                      # the UI in a window, demo content
cargo run -p rust-hub -- --snapshot shot.png down    # headless screenshot
deploy/bundle.sh aarch64 --with-server               # build for a 64-bit board
```

→ [Contributing](CONTRIBUTING.md) · [Architecture](docs/03-architecture.md)

## Docs

| File | What's in it |
|---|---|
| [docs/install.md](docs/install.md) | Install on a board, standalone or split |
| [docs/skins.md](docs/skins.md) | Use and make skins |
| [docs/03-architecture.md](docs/03-architecture.md) | Parts, crates, modules, files on a device |
| [docs/12-security.md](docs/12-security.md) | Threat model, protections, tests |
| [docs/01-overview.md](docs/01-overview.md) | Vision, goals, principles |
| [docs/04-features.md](docs/04-features.md) | Feature catalog |
| [docs/05-phases.md](docs/05-phases.md) | Milestones |
| [docs/06-design.md](docs/06-design.md) | UI/UX: look, layout, controller mapping, motion |
| [docs/07-decisions.md](docs/07-decisions.md) | Decision log (what we chose and why) |
| [docs/08-risks.md](docs/08-risks.md) · [docs/09-open-questions.md](docs/09-open-questions.md) | Risks, open questions |
| [docs/10-dev-workflow.md](docs/10-dev-workflow.md) | Build, deploy, test |
| [docs/11-next.md](docs/11-next.md) | Pending TV tests and planned work |

## License

MIT OR Apache-2.0, at your option. The bundled Inter font is under the SIL Open Font License.
Rust-HUB doesn't host or provide any content: it plays what the add-ons you choose point to.
