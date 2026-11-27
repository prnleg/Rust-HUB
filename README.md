# Rust-HUB

**A fast, modern TV home screen for small Linux boards — written in Rust.**
Movies and series from the Stremio add-on ecosystem, YouTube, game streaming from your PC, AirPlay,
a Bluetooth speaker and a phone remote, all driven with a game controller. Made to feel like
Google TV / Apple TV on a 1 GB Raspberry Pi 3.

![Home](docs/screens/home.png)

## Features

| | |
|---|---|
| ![Title page](docs/screens/title.png) | **Watch** — catalogs from Stremio add-ons (Cinemeta, Torrentio, your own account), title pages with trailers, the best stream picked for your Wi-Fi, resume, Continue watching, Up next, subtitles and audio in your language. |
| ![Search](docs/screens/search.png) | **Search** — on-screen keyboard or type on your phone; movies, series and YouTube together. |
| ![YouTube](docs/screens/youtube.png) | **YouTube** — up to 1080p (60 fps videos converted to 1080p30 on the server for small boards). |
| ![Games](docs/screens/games.png) | **Games** — your Sunshine apps with Steam box art; Moonlight streaming; wakes the PC with Wake-on-LAN. |
| ![Now Playing](docs/screens/nowplaying.png) | **Bluetooth speaker** — phones play music through the TV; Now Playing with album art; control the phone with the controller. |
| ![Settings](docs/screens/settings.png) | **Settings** — playback, screen, Bluetooth, games, Stremio account, system (Wi-Fi, speed test, power check), phone remote pairing. |

Also: **AirPlay** mirroring, a **screensaver** with backdrops, clock and weather, **Stremio
account** sync both ways, and **skins**.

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
  Pi 5 / mini PC.
- **Split** — the box shows and plays; a home server (Docker) does the heavy lifting. Pi 3.

Same code, one config file (`/etc/rust-hub/hub.toml`). Features adapt to what's installed.
→ [Install guide](docs/install.md)

## Secure by default

The server needs a shared key; it never fetches addresses on your home network for others; video
players and receivers run sandboxed; the phone remote needs pairing; a firewall lets only your home
network in. → [Security](docs/12-security.md)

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
