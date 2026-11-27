#!/bin/bash
# Build + (re)start hub-server on the home server.
set -euo pipefail
cd "$(dirname "$0")/.."
SERVER=host@192.168.15.3
ssh "$SERVER" "mkdir -p rust-hub-build/src rust-hub-server"
rsync -a --delete --exclude target --exclude .git --exclude 'docs/screens' ./ "$SERVER:rust-hub-build/src/"
scp -q deploy/hub-server-compose.yml "$SERVER:rust-hub-server/docker-compose.yml"
ssh "$SERVER" 'cd ~/rust-hub-server && nice -n 10 docker compose up -d --build 2>&1 | tail -5 && sleep 2 && curl -s -m 5 localhost:7070/health && echo'
