# Install

Rust-HUB runs on a Linux board connected to a TV (tested: Raspberry Pi 3 B, Raspberry Pi OS
Bookworm 32-bit). Two ways to set it up:

- **Standalone** — everything on the TV box. Best on a Pi 4 / Pi 5 (64-bit OS) or a mini PC.
- **Split** — the TV box shows and plays; a home server (any Linux machine with Docker) does
  catalogs, images, torrents, transcoding and YouTube. Best for a Pi 3.

The "server" can be any computer at home that stays on (an old PC, a NAS with Docker). Nothing
needs to be reachable from the internet.

| Feature | Standalone (Pi 4/5, mini PC) | Split (Pi 3 + home server) |
|---|---|---|
| Movies / series (Stremio add-ons), resume, Up next | ✅ | ✅ |
| Torrents | ✅ built-in engine | ✅ stremio-server or built-in on the server |
| HEVC → H.264 conversion | ✅ if the box is fast enough (`ffmpeg`) | ✅ on the server |
| YouTube | ✅ (`yt-dlp`, `ffmpeg`) | ✅ on the server |
| Live TV (Pluto TV, broadcasters' YouTube lives, antenna) | ✅ | ✅ |
| Retro games, game saves | ✅ (saves stay on the box) | ✅ (saves also copied to the server daily) |
| PC games (Moonlight), AirPlay, Bluetooth speaker, phone remote | ✅ | ✅ |

## 1. Prepare the TV box

Raspberry Pi OS **Lite** (Bookworm), SSH on, then:

```
sudo apt install mpv socat curl netcat-openbsd fontconfig nftables
# optional
sudo apt install uxplay                       # AirPlay
sudo apt install bluez-alsa-utils bluez-tools # Bluetooth speaker
sudo apt install ffmpeg yt-dlp                # standalone transcoding / YouTube (Pi 4/5)
```

Games need Moonlight Embedded (see its project page) and a PC running Sunshine.

Boot to console (no desktop) and use the `vc4-fkms-v3d` overlay on a Pi 3 (Moonlight Embedded
needs it).

**Screen size**: Rust-HUB fits itself to the TV's resolution (1080p, 720p, 1024x768, ...). If the
TV was off when the box started, Linux may pick a small fallback mode: Rust-HUB asks the TV again
each time it starts, and Settings → Screen → Screen resolution does it by hand.

## 2. Build a bundle

On your computer (needs Docker, locally or on another machine):

```
cp deploy/local.env.example deploy/local.env   # your machines: TV box, CPU, build host
deploy/bundle.sh armv7                # 32-bit OS (Pi 2/3)     -> dist/rust-hub-armv7/
deploy/bundle.sh aarch64 --with-server  # 64-bit OS, standalone  -> dist/rust-hub-aarch64/
```

## 3. Install

Copy the bundle to the box and run its installer:

```
rsync -a dist/rust-hub-aarch64/ pi@tvbox:/tmp/rust-hub/
ssh pi@tvbox sudo /tmp/rust-hub/install.sh --user pi --standalone --start
```

Options: `--user NAME` (account that runs it), `--lan 192.168.1.0/24` (home network for the
firewall; detected if left out), `--no-firewall`, `--standalone` (also run hub-server on the box),
`--start` (take the screen now). Running it again updates in place.

`deploy/deploy.sh [start]` does steps 2 and 3 in one go with the machines in `deploy/local.env`.

## 4. Configure

Edit `/etc/rust-hub/hub.toml` (created from `config/hub.example.toml`), then
`sudo systemctl restart rust-hub`. The keys you'll most likely set:

| Key | Standalone | Split |
|---|---|---|
| `server.url` | `http://127.0.0.1:7070` (default) | `http://<server-ip>:7070` |
| `engine.url` | `builtin` (default) | `http://<server-ip>:11470` (stremio-server) or `builtin` |
| `games.pc_host` | IP of the Sunshine PC (empty = no PC row on the Games tab) | same |
| `games.roms_dir` | Retro games folder (default `/var/lib/rust-hub/roms`) | same |
| `ui.device_name` | name phones see (AirPlay, Bluetooth, remote) | same |
| `airplay.audio_sink` / `extra_args` | Pi 3: `alsasink device=plughw:CARD=b1,DEV=0` / `-rpifb -bt709` | same |
| `hub_server.engine_download_mbps` | Pi 3: `20` (keeps the SD card / Wi-Fi free for the stream) | — |
| `hub_server.pluto_tv` | `true` (default): Pluto TV's free channels for your country on the TV tab | Docker: `HUB_PLUTO=off` |
| `hub_server.tv_playlists` | M3U channel lists, e.g. an antenna via tvheadend (below) | Docker: `HUB_TV_M3U="url …"` |

## Split setup: the server

On the home server (Docker):

```
deploy/deploy-server.sh     # uses SERVER_HOST from deploy/local.env
```

It builds the hub-server image, creates `~/rust-hub-server/.env` with a random `HUB_KEY`, and starts
the container on port 7070 (IPv4 only). Put the server's addresses in that `.env`:

```
HUB_PUBLIC=http://<server-ip>:7070
HUB_ENGINE=http://<server-ip>:11470     # or builtin
HUB_ALLOW=192.168.1.0/24 172.16.0.0/12   # only your home network (+ Docker) may connect
```

`deploy/deploy.sh` copies the key to the TV box (`/etc/rust-hub/server-key`).

**stremio-server** (torrents) has no login, so run it behind the small allow-list gate in
[`deploy/stremio-server/`](../deploy/stremio-server/): stremio-server gets no open port, an nginx
container (~5 MB) on 11470 lets in only your home network. Set your network in `gate.conf`, then
`docker compose up -d`.

## Antenna TV (optional)

A USB TV tuner for your country's broadcast standard (Brazil: ISDB-Tb; Europe: DVB-T2; US: ATSC)
on the home server, read by [tvheadend](https://tvheadend.org) (Docker image
`lscr.io/linuxserver/tvheadend`, port 9981):

1. In tvheadend: add the tuner, scan, map the services to channels; create a user with streaming
   rights (or allow anonymous streaming on your network) and, for a Pi 3, a stream profile that
   outputs H.264 ≤ 1080p (broadcast HD is often interlaced: let tvheadend deinterlace).
2. Give hub-server the channel list: `HUB_TV_M3U="http://<server>:9981/playlist/channels.m3u"`
   (or `tv_playlists` in hub.toml). Channels show first on the TV tab, grouped by `group-title`.

## Retro games (optional)

Old consoles with emulators picked to run full speed on a Raspberry Pi 3:

| Folder | System | Emulator (libretro core) |
|---|---|---|
| `snes` | Super Nintendo | snes9x2010 |
| `nes` | NES | fceumm |
| `megadrive` / `mastersystem` | Mega Drive / Master System | picodrive |
| `gamegear` | Game Gear | Genesis Plus GX |
| `gba` | Game Boy Advance | gpsp |
| `gb` / `gbc` | Game Boy / Color | gambatte |
| `psx` | PlayStation (`.cue`, `.chd`, `.pbp`) | PCSX ReARMed |
| `arcade` | Arcade (MAME 0.78 sets) | MAME 2003-Plus |

1. `sudo apt install retroarch`, then run the installer again: it creates the folders below and
   downloads the cores (`sudo hub-retro-cores` does that again any time). On a Pi 3 the bundle
   also builds PCSX ReARMed for the Pi 3's NEON unit: the generic download runs PlayStation games
   at ~27 fps, this build at 350+ fps (headless).
2. Copy your own game files into `/var/lib/rust-hub/roms/<folder>/`: from the phone remote
   (**Add games**, up to 1 GB per file) or over the network (e.g.
   `scp "Super Mario World (USA).sfc" pi@tvbox:/var/lib/rust-hub/roms/snes/`). File names in
   No-Intro style ("Name (Region)") get box art automatically (libretro-thumbnails, through
   hub-server). PlayStation: a BIOS dumped from your own console in `roms/bios/` (e.g.
   `scph1001.bin` for US games) runs more games than the built-in replacement.
3. Games tab: one card per console, then the console's games A–Z. Quit with the Xbox button;
   progress is saved and comes back next time. In a game: hold View + Y for the menu (resume,
   save / load, reset, quit), View + RB save, View + LB load.
4. Saves and memory cards are copied to hub-server after each game and once a day (split setup;
   the server keeps the 10 newest copies, unchanged copies aren't stored again). New SD card:
   `hub-retro-backup restore`.

## AirPlay PIN

With UxPlay 1.67 or newer, a new iPhone or Mac must type a 4-digit PIN once; the AirPlay screen
on the TV shows it (`/etc/rust-hub/airplay-pin`, made at install; write `off` there for no PIN).
Debian 12 ships UxPlay 1.62, so the bundle builds 1.73 for the box and the installer uses it when
the distro's version is older.

## After installing

- Phone remote: Settings → System → Phone remote → scan the QR code.
- Bluetooth speaker: Settings → Bluetooth → Pair a phone; the TV shows a 6-digit code to type on
  the phone.
- Stremio account: Settings → Stremio → Stremio account.
- Skins: Settings → Screen → Skin ([skins.md](skins.md)).
- Logs: `journalctl -u rust-hub -u hub-player -u hub-server`.
