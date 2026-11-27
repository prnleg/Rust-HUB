#!/bin/bash
# Build + (re)start hub-server on the home server.
set -euo pipefail
cd "$(dirname "$0")/.."
. deploy/local.env
SERVER=${SERVER_HOST:?set SERVER_HOST in deploy/local.env}
ssh "$SERVER" "mkdir -p rust-hub-build/src rust-hub-server"
rsync -a --delete --exclude target --exclude .git --exclude 'docs/screens' ./ "$SERVER:rust-hub-build/src/"
scp -q deploy/hub-server-compose.yml "$SERVER:rust-hub-server/docker-compose.yml"
# Shared secret with the Pi (x-hub-key): created once, owner-readable only, never in the repo.
ssh "$SERVER" 'cd ~/rust-hub-server && umask 077 && { [ -s .env ] || echo "HUB_KEY=$(head -c 24 /dev/urandom | od -An -tx1 | tr -d " \n")" > .env; } && chmod 600 .env'
# The container runs as uid 10001: its data must belong to it (docker, no sudo needed).
ssh "$SERVER" 'cd ~/rust-hub-server && mkdir -p cache && docker run --rm -v "$PWD/cache:/c" debian:bookworm-slim sh -c "chown -R 10001:10001 /c && chmod 700 /c && find /c -maxdepth 1 -name \"*.json\" -exec chmod 600 {} +"'
ssh "$SERVER" 'cd ~/rust-hub-server && nice -n 10 docker compose up -d --build 2>&1 | tail -5 && sleep 2 && curl -s -m 5 localhost:7070/health && echo'
