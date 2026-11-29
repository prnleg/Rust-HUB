# 03 · Architecture

Rust-HUB is a TV home screen for small Linux boards (Raspberry Pi and similar): catalogs from
Stremio add-ons, a player, YouTube, game streaming (Moonlight), AirPlay, a Bluetooth speaker and a
phone remote. It runs on **one device** (standalone) or splits the heavy work onto a **home
server** (split setup), with the same code.

## Parts

```mermaid
flowchart LR
  subgraph TV["TV box (Pi)"]
    shell["rust-hub<br/>shell (Slint, DRM/KMS)"]
    player["hub-player<br/>mpv + hub.lua"]
    remote["hub-remote<br/>phone page :8080"]
    buttons["hub-home-button<br/>Xbox/B, AirPlay idle"]
    apps["Moonlight · UxPlay · RetroArch<br/>Bluetooth speaker"]
  end
  subgraph SRV["hub-server (same box or home server)"]
    api["HTTP API :7070<br/>catalogs · images · search · live TV<br/>account · history · YouTube · backups"]
    engine["torrent engine<br/>built-in (librqbit) or stremio-server"]
    tc["transcoder<br/>ffmpeg → H.264"]
  end
  phone(("phone")) --> remote
  remote -- "/tmp/rust-hub.sock" --> shell
  remote -- "/tmp/mpv.sock" --> player
  shell -- "x-hub-key" --> api
  player --> engine
  player --> tc
  api --> addons(("Stremio add-ons<br/>Cinemeta · YouTube · Pluto TV<br/>Steam · iTunes · libretro-thumbnails"))
```

One app owns the screen at a time (systemd `Conflicts=`): `rust-hub`, `hub-player`, `moonlight`,
`uxplay`, `retroarch`. Every app exit goes through `hub-go-home`, which brings `rust-hub` back.

## Crates (`crates/`)

| Crate | What | Runs on |
|---|---|---|
| `rust-hub` | The shell: tabs, rows, title page, search, settings, skins, screensaver, Now Playing | TV box |
| `hub-server` | Catalogs (Stremio add-ons), TV-sized images, streams, transcoder, history, account, YouTube, built-in torrent engine (feature `torrent`) | TV box or home server |
| `hub-remote` | Phone remote: one web page, pairing by QR code, forwards to the shell / player | TV box |
| `hub-buttons` | Home button (installed as `hub-home-button`) + AirPlay idle return | TV box |
| `hub-config` | `/etc/rust-hub/hub.toml` (shared by all) | — |
| `hub-protocol` | JSON types between shell and server | — |

### Inside the shell (`crates/rust-hub/src`)

| Module | Owns |
|---|---|
| `main.rs` | Startup: config, skin, threads, Slint callbacks, `--snapshot`, `--splash`, `--config` |
| `app.rs` | `App` state, pages, focus sync, posters/backdrops (LRU), input dispatch, `Msg` inbox |
| `nav.rs` | Focus movement (pure, unit-tested) |
| `details.rs` | Title page, stream picker, play request (`/tmp/hub-play.json`), Up next, My list |
| `search.rs` | Search tab + on-screen keyboard, YouTube playback |
| `settings/` | Settings page (`mod.rs`), saved preferences (`prefs.rs`), Stremio sign-in (`login.rs`), device facts + QR (`sysinfo.rs`) |
| `skin.rs` | Skins: load `skin.toml`, apply to the `Theme` global |
| `saver.rs` | Screensaver, black screen |
| `games.rs` · `retro.rs` | Games tab: PC apps (Moonlight), retro consoles and their A–Z pages, recently played |
| `tv.rs` · `help.rs` · `screen.rs` | TV tab (groups, favorites, channel list for zapping), button guide, screen scale |
| `player.rs` | `rust-hub --player`: prepares the play request and becomes mpv |
| `nowplaying.rs` · `remote.rs` · `status.rs` · `system.rs` | Bluetooth Now Playing, remote socket, status bar, launching apps / power |
| `content.rs` | HTTP to hub-server, image loader threads |
| `ui/app.slint` | The whole UI; `Theme` = the skin contract |

Threads never touch the UI: they push a `Msg` into `INBOX` and wake the UI thread
(`invoke_inbox`), which handles it in `main.rs`.

## Setups

| | Standalone | Split |
|---|---|---|
| hub-server | on the TV box (`hub-server.service`, localhost) | on a home server (Docker) |
| Torrents | built-in engine (`engine.url = "builtin"`) | stremio-server, or the built-in engine |
| Transcoding (HEVC → H.264) | only if ffmpeg is installed and the board is fast enough | ffmpeg on the server |
| YouTube | if yt-dlp is installed | yt-dlp on the server |
| Good for | Pi 4 / Pi 5 / x86 mini PCs | Pi 3 and other small boards |

Features follow what's available: no ffmpeg → streams that need conversion are hidden; no yt-dlp →
no YouTube row; no `games.pc_host` → no PC row on the Games tab; no RetroArch → no retro consoles.

Measured on a Pi 3 (32-bit), standalone hub-server with the built-in engine: 9 MB idle, 23–26 MB
streaming; with `engine_download_mbps = 20` it delivers ~4.5 Mbit/s (enough for 720p / light 1080p;
the SD card is the limit). Pi 4/5 with Ethernet: no such limit.

## Files on a device

| Path | What |
|---|---|
| `/opt/rust-hub/bin` | `rust-hub`, `hub-remote`, `hub-home-button`, `hub-server` (standalone), scripts |
| `/opt/rust-hub/share` | `player/` (hub.lua, input.conf), `skins/` |
| `/etc/rust-hub/hub.toml` | Configuration (example: `config/hub.example.toml`) |
| `/etc/rust-hub/server-key` | Shared key between the box and hub-server |
| `/etc/rust-hub/airplay-pin` | AirPlay PIN for new devices |
| `/var/lib/rust-hub/roms/<console>/` · `/var/lib/rust-hub/cores/` | Retro games (and `bios/`), emulator cores |
| `~/.local/share/rust-hub/retro/` | Game saves, memory cards, resume snapshots (copied to hub-server by `hub-retro-backup`) |
| `~/.config/rust-hub/` | User choices: `settings.json`, own `skins/`, learned PC MAC |
| `/var/lib/hub-remote/key` | Phone remote pairing key |
| `/etc/systemd/system/*.service` | Units from `system/units` (`@USER@` filled in by the installer) |
| `/etc/nftables-rust-hub.nft` | Firewall (home network only) |

## Repository

| Folder | What |
|---|---|
| `crates/` | Rust code |
| `system/` | Everything installed on the device besides binaries: scripts (`bin/`), player (`player/`), units (`units/`), firewall |
| `skins/` | Built-in skins (`default`, `oled`, `sunset`) |
| `config/` | `hub.example.toml` |
| `deploy/` | `bundle.sh` (build; also PCSX ReARMed for the Pi 3 and UxPlay with PIN support), `install.sh` (on the device), `deploy.sh` (both), server Docker files, `stremio-server/` (allow-list gate example) |
| `docs/` | Design docs, decisions, security, skins, install |

## Security

Summary (details and tests: [12-security.md](12-security.md)): hub-server needs the shared key on
every route; it only fetches public internet addresses (no SSRF); torrent engine links are signed
per file; the player only takes http(s) links; network-facing C programs run sandboxed; the phone
remote needs pairing; the firewall lets only the home network in.
