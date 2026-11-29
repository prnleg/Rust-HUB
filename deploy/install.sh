#!/bin/bash
# Install or update Rust-HUB from this bundle (run on the TV box):
#   sudo ./install.sh [--user NAME] [--lan CIDR] [--no-firewall] [--standalone] [--start]
#
#   --user NAME     account that runs Rust-HUB (default: the one running sudo)
#   --lan CIDR      home network allowed through the firewall (default: detected)
#   --no-firewall   don't install the firewall
#   --standalone    also run hub-server on this device (bundle built with --with-server)
#   --start         (re)start Rust-HUB now (takes the screen)
#
# Layout: /opt/rust-hub/{bin,share}, /etc/rust-hub/{hub.toml,server-key}, units in /etc/systemd/system.
# Needs (apt): mpv socat curl python3-evdev netcat-openbsd fontconfig; optional: uxplay (AirPlay),
# moonlight-embedded (Games), bluez-alsa-utils bluez-tools (Bluetooth speaker).
set -euo pipefail
HERE=$(cd "$(dirname "$0")" && pwd)
USER_NAME=${SUDO_USER:-}
LAN="" FIREWALL=1 STANDALONE=0 START=0
while [ $# -gt 0 ]; do
  case "$1" in
    --user) USER_NAME=$2; shift ;;
    --lan) LAN=$2; shift ;;
    --no-firewall) FIREWALL=0 ;;
    --standalone) STANDALONE=1 ;;
    --start) START=1 ;;
    *) echo "unknown option $1"; exit 2 ;;
  esac
  shift
done
[ "$(id -u)" = 0 ] || { echo "run with sudo"; exit 1; }
[ -n "$USER_NAME" ] && id "$USER_NAME" >/dev/null 2>&1 || { echo "--user NAME (an existing account)"; exit 1; }
P=/opt/rust-hub
TMPD=$(mktemp -d)   # private temp dir (shared /tmp files may belong to other users)
trap 'rm -rf "$TMPD"' EXIT
say() { echo "rust-hub install: $*"; }
changed=0
put() { # mode src dst: install only when different
  if ! cmp -s "$2" "$3"; then install -D -m "$1" "$2" "$3.new" && mv -f "$3.new" "$3"; changed=1; return 0; fi; return 1; }

# --- files ---------------------------------------------------------------------------------------
install -d "$P/bin" "$P/share" /etc/rust-hub
for f in "$HERE"/bin/*; do put 755 "$f" "$P/bin/$(basename "$f")" || true; done
rm -rf "$P/share/player" "$P/share/skins" "$P/share/retroarch"
cp -r "$HERE/share/player" "$P/share/player"
[ -d "$HERE/share/skins" ] && cp -r "$HERE/share/skins" "$P/share/skins"
[ -d "$HERE/share/retroarch" ] && cp -r "$HERE/share/retroarch" "$P/share/retroarch"
f=0; for t in "$HERE"/share/fonts/*.ttf; do put 644 "$t" "/usr/local/share/fonts/rust-hub/$(basename "$t")" && f=1; done
[ $f = 1 ] && fc-cache -f /usr/local/share/fonts >/dev/null 2>&1 || true
cp "$HERE/VERSION" "$P/VERSION" 2>/dev/null || true

# --- config + shared key -------------------------------------------------------------------------
[ -f /etc/rust-hub/hub.toml ] || { install -m 644 "$HERE/config/hub.example.toml" /etc/rust-hub/hub.toml; say "created /etc/rust-hub/hub.toml (edit it)"; }
if [ -f /etc/hub/server-key ] && [ ! -f /etc/rust-hub/server-key ]; then mv /etc/hub/server-key /etc/rust-hub/server-key; fi
if [ ! -s /etc/rust-hub/server-key ] && [ $STANDALONE = 1 ]; then
  head -c 24 /dev/urandom | od -An -tx1 | tr -d ' \n' > /etc/rust-hub/server-key
fi
[ -f /etc/rust-hub/server-key ] && { chown root:"$USER_NAME" /etc/rust-hub/server-key; chmod 640 /etc/rust-hub/server-key; }

# --- systemd units -------------------------------------------------------------------------------
for u in "$HERE"/units/*.service "$HERE"/units/*.path "$HERE"/units/*.timer; do
  name=$(basename "$u")
  [ "$name" = hub-server.service ] && [ $STANDALONE = 0 ] && continue
  sed "s/@USER@/$USER_NAME/g" "$u" > "$TMPD/$name"
  put 644 "$TMPD/$name" "/etc/systemd/system/$name" || true
done
for d in "$HERE"/units/*.d; do
  [ -d "$d" ] || continue
  for c in "$d"/*.conf; do put 644 "$c" "/etc/systemd/system/$(basename "$d")/$(basename "$c")" || true; done
done

# --- migration from the early layout (Rust-HUB in ~/rust-hub, scripts in /usr/local/bin) ---------
for old in hub-go-home hub-home-button hub-splash hub-moonlight hub-pc-status hub-airplay-screen \
           hub-bt-speaker hub-bt-controller-pair hub-player; do
  [ -e "/usr/local/bin/$old" ] && { rm -f "/usr/local/bin/$old" "/usr/local/bin/$old".bak.*; changed=1; }
done
rm -rf /etc/hub/mpv /etc/default/hub-home /etc/default/hub-moonlight
rmdir /etc/hub 2>/dev/null || true
rm -f /etc/systemd/system/moonlight.service.d/hub-sandbox.conf /etc/systemd/system/uxplay.service.d/hub-sandbox.conf
rmdir /etc/systemd/system/moonlight.service.d /etc/systemd/system/uxplay.service.d 2>/dev/null || true
rm -f /etc/systemd/system/bluealsa.service.d/hub.conf
# The Python player wrapper became `rust-hub --player` (2026-11-28).
rm -f "$P/bin/hub-player"
home=$(getent passwd "$USER_NAME" | cut -d: -f6)
rm -f "$home/rust-hub/rust-hub" "$home/rust-hub/hub-remote"; rmdir "$home/rust-hub" 2>/dev/null || true
systemctl daemon-reload

# --- firewall: home network only -----------------------------------------------------------------
if [ $FIREWALL = 1 ]; then
  [ -n "$LAN" ] || LAN=$(ip -4 route show scope link proto kernel | awk 'NR==1 {print $1}')
  [ -n "$LAN" ] || { echo "can't detect the home network: use --lan 192.168.1.0/24"; exit 1; }
  sed "s#@LAN@#$LAN#g" "$HERE/firewall/rust-hub.nft" > "$TMPD/rust-hub.nft"
  nft -c -f "$TMPD/rust-hub.nft"
  put 644 "$TMPD/rust-hub.nft" /etc/nftables-rust-hub.nft || true
  sed -i '\#include "/etc/nftables-hub.nft"#d' /etc/nftables.conf 2>/dev/null || true
  rm -f /etc/nftables-hub.nft
  grep -q nftables-rust-hub /etc/nftables.conf 2>/dev/null || echo 'include "/etc/nftables-rust-hub.nft"' >> /etc/nftables.conf
  nft delete table inet hub 2>/dev/null || true
  nft -f /etc/nftables-rust-hub.nft
  systemctl enable --quiet nftables.service
  say "firewall: only $LAN may connect"
fi

# --- retro games (only when RetroArch is installed: apt install retroarch) --------------------------
if [ -x /usr/bin/retroarch ]; then
  ROMS=$("$P/bin/rust-hub" --config games.roms_dir 2>/dev/null)
  [ -n "$ROMS" ] || ROMS=/var/lib/rust-hub/roms
  for d in snes nes megadrive gba gbc gb psx mastersystem gamegear arcade bios; do
    install -d -o "$USER_NAME" -g "$USER_NAME" "$ROMS/$d"
  done
  if ! ls /var/lib/rust-hub/cores/*_libretro.so >/dev/null 2>&1; then
    "$P/bin/hub-retro-cores" || say "retro: core download failed (run: sudo hub-retro-cores)"
  fi
  # Cores built for this board by bundle.sh (PlayStation for the Pi 3) replace the generic ones.
  for c in "$HERE"/cores/*_libretro.so; do
    [ -f "$c" ] && install -D -m 644 "$c" "/var/lib/rust-hub/cores/$(basename "$c")" && say "retro: $(basename "$c") (built for this board)"
  done
  say "retro games: put games in $ROMS/<system>/"
fi

# --- AirPlay with a PIN ---------------------------------------------------------------------------
# The distro's UxPlay may be too old for -pin (Debian 12: 1.62): use the one bundle.sh built, if it
# runs here (same libraries). The PIN is made once; the AirPlay screen shows it.
if command -v uxplay >/dev/null 2>&1; then
  if ! uxplay -h 2>&1 | grep -q -- '-pin' && [ -x "$HERE/extra/uxplay" ] \
    && ! ldd "$HERE/extra/uxplay" 2>/dev/null | grep -q 'not found'; then
    install -m 755 "$HERE/extra/uxplay" "$P/bin/uxplay" && say "airplay: UxPlay $("$P/bin/uxplay" -v 2>&1 | grep -o '[0-9][0-9.]*' | head -1) (PIN support)"
  fi
  if [ ! -s /etc/rust-hub/airplay-pin ]; then
    ( umask 022; od -An -N2 -tu2 /dev/urandom | awk '{printf "%04d\n", $1 % 10000}' > /etc/rust-hub/airplay-pin )
  fi
fi

# --- enable + (re)start --------------------------------------------------------------------------
systemctl enable --quiet rust-hub.service hub-remote.service hub-remote-home.path hub-home-button.service
# Game saves → hub-server once a day (a home server only; standalone skips itself).
[ $STANDALONE = 0 ] && systemctl enable --quiet --now hub-retro-backup.timer
[ $STANDALONE = 1 ] && systemctl enable --quiet --now hub-server.service
if [ $changed = 1 ]; then
  systemctl restart hub-remote.service hub-home-button.service
  [ $STANDALONE = 1 ] && systemctl restart hub-server.service
fi
systemctl start hub-remote-home.path
[ $START = 1 ] && systemctl restart rust-hub.service
say "done ($(cat "$P/VERSION" 2>/dev/null))"
