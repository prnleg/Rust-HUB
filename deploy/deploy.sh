#!/bin/bash
# Copy the Pi build, the player and the units to the Pi. Does NOT start Rust-HUB unless asked.
#   deploy/deploy.sh          copy only
#   deploy/deploy.sh start    copy + (re)start rust-hub.service (takes the screen)
set -euo pipefail
cd "$(dirname "$0")/.."
ssh raspi 'mkdir -p ~/rust-hub /tmp/rh-deploy'
scp -q target/pi/rust-hub raspi:rust-hub/rust-hub.new
scp -q deploy/rust-hub.service player/hub-player player/hub-player.service player/input.conf player/hub.lua \
  crates/rust-hub/ui/fonts/Inter-Regular.ttf crates/rust-hub/ui/fonts/Inter-SemiBold.ttf raspi:/tmp/rh-deploy/
ssh raspi 'set -e; cd /tmp/rh-deploy
  mv ~/rust-hub/rust-hub.new ~/rust-hub/rust-hub && chmod +x ~/rust-hub/rust-hub
  changed=0
  inst() { # mode src dst
    if ! cmp -s "$2" "$3"; then sudo install -D -m "$1" "$2" "$3"; echo "updated $3"; changed=1; fi; }
  inst 644 rust-hub.service /etc/systemd/system/rust-hub.service
  inst 644 hub-player.service /etc/systemd/system/hub-player.service
  inst 755 hub-player /usr/local/bin/hub-player
  inst 644 input.conf /etc/hub/mpv/input.conf
  inst 644 hub.lua /etc/hub/mpv/hub.lua
  # Inter for mpv on-screen text (same font as Rust-HUB)
  f=0; for t in Inter-Regular.ttf Inter-SemiBold.ttf; do
    cmp -s $t /usr/local/share/fonts/inter/$t || { sudo install -D -m 644 $t /usr/local/share/fonts/inter/$t; f=1; }; done
  [ $f = 1 ] && sudo fc-cache -f /usr/local/share/fonts >/dev/null && echo "fonts updated"
  [ $changed = 1 ] && sudo systemctl daemon-reload || true'
if [ "${1:-}" = start ]; then ssh raspi 'sudo systemctl restart rust-hub.service && echo started'; fi
