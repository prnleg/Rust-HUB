#!/bin/bash
# Build a bundle and install it on your TV box (machines in deploy/local.env):
#   deploy/deploy.sh [start]      start = (re)start Rust-HUB afterwards (takes the screen)
# Split setup (SERVER_HOST set): also copies hub-server's shared key to the TV box.
set -euo pipefail
cd "$(dirname "$0")/.."
[ -r deploy/local.env ] || { echo "create deploy/local.env (see deploy/local.env.example)"; exit 1; }
. deploy/local.env
STANDALONE=""
BUNDLE_ARGS=""
[ -z "${SERVER_HOST:-}" ] && { STANDALONE="--standalone"; BUNDLE_ARGS="--with-server"; }
[ "${SKIP_BUILD:-}" = 1 ] || deploy/bundle.sh "$ARCH" $BUNDLE_ARGS
B=dist/rust-hub-$ARCH
rsync -a --delete "$B/" "$TARGET:/tmp/rust-hub-bundle/"
LANARG=""; [ -n "${LAN:-}" ] && LANARG="--lan $LAN"
START=""; [ "${1:-}" = start ] && START="--start"
ssh "$TARGET" "sudo /tmp/rust-hub-bundle/install.sh --user $SERVICE_USER $LANARG $STANDALONE $START && rm -rf /tmp/rust-hub-bundle"
# Split setup: the shared key from the server -> /etc/rust-hub/server-key (piped, never shown).
if [ -n "${SERVER_HOST:-}" ]; then
  ssh "$SERVER_HOST" 'sed -n "s/^HUB_KEY=//p" ~/rust-hub-server/.env 2>/dev/null' \
    | ssh "$TARGET" "k=\$(cat); [ -n \"\$k\" ] || exit 0
        cur=\$(sudo cat /etc/rust-hub/server-key 2>/dev/null)
        [ \"\$k\" = \"\$cur\" ] && exit 0
        printf '%s\n' \"\$k\" | sudo sh -c 'umask 027; cat > /etc/rust-hub/server-key; chown root:$SERVICE_USER /etc/rust-hub/server-key; chmod 640 /etc/rust-hub/server-key'
        echo 'server key updated'"
fi
