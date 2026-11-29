# 12 · Security

Threat model, what protects each part, how it was tested, and what is accepted. Audit + fixes:
2026-11-27, second round 2026-11-29 (allow-lists, AirPlay PIN, Bluetooth code, uploads, backups). Re-run the tests in "How to re-test" after changes to a network-facing part.

## Who could attack

| From | Examples |
|---|---|
| The internet | Port scans; the Pi and the server have **public IPv6 addresses** |
| The home network | A guest phone, a hacked IoT device, any device on the Wi-Fi |
| Content | A malicious or hacked Stremio add-on, a crafted stream / subtitle / image, a YouTube page |
| Nearby (radio) | Bluetooth pairing |

## Controls

### Pi
- **Firewall** (`/etc/nftables-rust-hub.nft`, table `inet hub`): inbound only from your home network (SSH 22,
  remote 8080, AirPlay 7000/7001/7100 + UDP 6000/6001/7011) and IPv6 link-local (SSH, remote);
  mDNS, DHCP, ICMP. **Nothing from the internet** (public IPv6 blocked). Outbound unchanged.
- **SSH**: keys only, `PermitRootLogin no`, `X11Forwarding no`, `MaxAuthTries 3`, `AllowUsers <service user>`
  (`/etc/ssh/sshd_config.d/90-hub.conf`, device setup — not installed by Rust-HUB).
- **Sandbox** (`NoNewPrivileges`, no capabilities, `ProtectSystem=full`, kernel protections,
  address families limited) for everything that parses network data in C: **hub-player (mpv)**,
  **UxPlay**, **Moonlight**. The service user has sudo, but these processes can't use it.
- **hub-remote** (phone remote): strict sandbox (`ProtectSystem=strict`, `MemoryDenyWriteExecute`,
  syscall filter, 16 MB), **pairing key** (QR code on the TV → HttpOnly SameSite=Strict cookie),
  POSTs need the `x-hub` header (blocks cross-site requests from web pages), 16 connections max,
  8 KB lines, 5 s timeouts, security headers. No sudo: "back to the menu" = a file watched by the
  root unit `hub-remote-home.path`. YouTube queue: in memory (max 50), local socket
  `/run/hub-remote/queue.sock` (mode 600, service user only); the page may load thumbnails from
  `https://i.ytimg.com` (CSP `img-src`), nothing else external. **Game uploads** (`/upload`,
  paired phones only): only the known console folders, plain file names with a game extension
  (no paths, no hidden files), up to 1 GB, only while 1 GB stays free; written to a hidden
  `.part` file and renamed when complete. The unit may write only to the games folder.
- **AirPlay**: a new iPhone / Mac types a **4-digit PIN** shown on the TV, once
  (`/etc/rust-hub/airplay-pin`; UxPlay ≥ 1.67, built by the bundle for Debian 12). Remembered
  devices: `~/.uxplay.register`.
- **Bluetooth**: the box is hidden and refuses pairing except during the 2-minute window started
  from Settings. In that window a new phone must **type the 6-digit code shown on the TV**
  (passkey entry); paired devices are trusted and reconnect later.
- **Player input**: only `http(s)` links reach mpv (stream, audio, subtitles, backups), and `--`
  ends mpv's options (a link can never become an option such as `--o=<file>`).
- Local sockets `/tmp/rust-hub.sock` and `/tmp/mpv.sock`: owner-only (service user).
- Secrets: `/etc/rust-hub/server-key` (root:<service user> 640), `/var/lib/hub-remote/key` (service user, 600).

### hub-server (home server, Docker)
- **Key**: every route except `/health` needs `x-hub-key` (HUB_KEY in `~/rust-hub-server/.env`, 600,
  not in git; synced to the Pi by `deploy.sh`). Constant-time compare.
- **Allow-list** (`HUB_ALLOW` / `hub_server.allow`): only these IPs / ranges may connect at all,
  before the key is checked (403 otherwise; loopback always allowed). Set it to your home network
  plus the Docker ranges.
- **stremio-server** (no login of its own): no published port; an nginx gate in front of it lets
  in only the home network and the server's containers
  ([`deploy/stremio-server/`](../deploy/stremio-server/)).
- **Backups** (`/api/backup/<name>`): key + allow-list, names `[a-z0-9-]`, gzip only, 64 MB max,
  the 10 newest kept per name.
- **No SSRF**: URLs from clients/add-ons (images, transcoder) must resolve to **public** addresses
  (`netguard.rs`), redirects included; the only private exception is stremio-server for the
  transcoder. ffmpeg/ffprobe limited to `http,https,tcp,tls,crypto`.
- **Input limits**: 64 KB request bodies, 15 MB images, 64 MB decode budget (image bombs), search
  ≤ 100 characters (after `--` for yt-dlp), YouTube ids validated, torrent hashes validated
  (40 hex), add-on stream/subtitle URLs must be plain http(s).
- **Container**: user 10001 (not root), all capabilities dropped, `no-new-privileges`, 256 pids,
  1 GB RAM, 6 CPUs at low priority; data dir 700, JSON files 600 (umask 077).
- Stremio: only the auth key is stored, never the password.

### Standalone (hub-server on the TV box)
- `hub-server.service`: localhost only by default (`hub_server.listen`), own user, strict sandbox
  (`ProtectSystem=strict`, `PrivateTmp`, no capabilities), data in `/var/lib/rust-hub/server`.
- Built-in torrent engine: `/engine/<hash>/<file>` links carry `sig` = sha256(key:hash/file)[..16];
  without it 401, and a link only opens that one file. Downloaded data is deleted after 30 min idle.
- Home button helper (`hub-home-button`) is now a small Rust program (root, reads `/dev/input` only).

### Not changed (accepted, or owner action)
| Item | Why / what to do |
|---|---|
| `rust-hub` itself runs as the service user with sudo (not sandboxed) | It needs systemctl / reboot / Bluetooth. Memory-safe Rust, only talks to hub-server (now with the key). Later: a dedicated user with a narrow sudoers file. |
| The service user has passwordless sudo (Raspberry Pi OS default) | Needed for remote admin over SSH (key-only). |
| Traffic between the TV box and the server is plain HTTP (the key included) | Home network only. Encrypting it costs CPU a Pi 3 doesn't have to spare. Someone already on your Wi-Fi could read it; keep the Wi-Fi password private and guests on a guest network. |
| Sunshine (gaming PC) | Pairing PIN on first connect; its web page listens only on the PC. **Owner**: in Sunshine's **Network** tab keep **UPnP off** (otherwise it can open ports on the router). |
| Server ports on IPv6 (admin panels, SSH, other services) | Reachable from the internet **if** the router lets IPv6 in. **Owner**: check the router's IPv6 firewall ("block inbound IPv6"), or firewall the server. |
| AirPlay PIN needs UxPlay ≥ 1.67 | Without it (bundle build skipped, other distro): LAN-only by the firewall, no PIN. |
| Bluetooth: a phone that only supports "Just Works" pairing | Pairs without the code, but still only during the 2-minute window you open. |
| GitHub repo `prnleg/Rust-HUB` is **public** | No secrets in it (checked); it shows LAN addresses and the setup. Make it private if preferred. |

## How it was tested (2026-11-27, all passed)
- Server without key: `/api/*`, `/img/*` → 401; `/health` → 200.
- SSRF with key: images from the server's admin panel, 127.0.0.1, `file://` → refused; transcoder/probe
  to admin panels, the router, localhost → 403; `file://` → 400; real CDN poster → 200.
- Robustness: broken JSON 400, wrong types 422, 1 MB body 413, 5000-char / shell-character search
  OK, traversal ids rejected, speed test capped at 50 MB, wrong key 401; no restart, 70 MB.
- Remote: unpaired page/keys 401, wrong key 401, forged cookie 401, QR link → 303 + HttpOnly
  cookie, POST without `x-hub` 401 (CSRF), 100 KB header → connection closed, traversal 404,
  security headers present; 200 parallel connections → still up, 2.2 MB, 0 restarts.
- Sandboxed apps still work: YouTube 1080p via the transcoder (key header) in mpv; UxPlay answers
  mDNS as the device name (ui.device_name) and accepts TCP 7000; Moonlight launcher runs; Home from the remote during
  AirPlay returns to Rust-HUB (path unit).
- Firewall: test listener on 9999 unreachable from the LAN; **SSH via the public IPv6 address
  blocked**; SSH via LAN open; outbound internet + server OK.

## Second round (2026-11-29, passed)
- hub-server with `HUB_ALLOW`: clients from the home network and Docker → 200; the server logs real
  client addresses (Docker keeps the source IP), so the list applies to the Pi itself.
- stremio-server behind the gate: Pi, hub-server (Docker range) and LAN → 200, stremio-server has
  no published port.
- Backups: upload 201, same upload again "unchanged", download = same bytes, wrong key 401,
  3 MB body accepted on that route (the 64 KB limit stays everywhere else).

## How to re-test
See the commands in the 2026-11-27 session summary in `the setup log`; quick checks:
`curl -s -o /dev/null -w '%{http_code}' http://the home server:7070/api/home` → 401;
`curl -s -o /dev/null -w '%{http_code}' http://<tv-box-ip>:8080/` → 401;
`sudo nft list table inet hub` on the Pi; `systemctl show hub-player -p NoNewPrivileges` → yes.
