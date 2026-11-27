# Install

Rust-HUB runs on a Linux board connected to a TV (tested: Raspberry Pi 3 B, Raspberry Pi OS
Bookworm 32-bit). Two ways to set it up:

- **Standalone** — everything on the TV box. Best on a Pi 4 / Pi 5 (64-bit OS) or a mini PC.
- **Split** — the TV box shows and plays; a home server (any Linux machine with Docker) does
  catalogs, images, torrents, transcoding and YouTube. Best for a Pi 3.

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
needs it). 1080p output: `hdmi_group=1`, `hdmi_mode=16` in `/boot/firmware/config.txt`.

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
| `games.pc_host` | IP of the Sunshine PC (empty = no Games tab) | same |
| `ui.device_name` | name phones see (AirPlay, Bluetooth, remote) | same |
| `airplay.audio_sink` / `extra_args` | Pi 3: `alsasink device=plughw:CARD=b1,DEV=0` / `-rpifb -bt709` | same |
| `hub_server.engine_download_mbps` | Pi 3: `20` (keeps the SD card / Wi-Fi free for the stream) | — |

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
```

`deploy/deploy.sh` copies the key to the TV box (`/etc/rust-hub/server-key`). A stremio-server for
torrents: `stremio/server` Docker image on port 11470 (publish it as `0.0.0.0:11470:11470`).

## After installing

- Phone remote: Settings → System → Phone remote → scan the QR code.
- Stremio account: Settings → Stremio → Stremio account.
- Skins: Settings → Screen → Skin ([skins.md](skins.md)).
- Logs: `journalctl -u rust-hub -u hub-player -u hub-server`.
