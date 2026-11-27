#!/bin/bash
# Build Rust-HUB for the Pi on the home server (Docker), copy the binary back to the Mac.
#   deploy/build-pi.sh            -> target/pi/rust-hub
# Never compiles on the Pi. CPU-limited so the server's other services aren't affected.
set -euo pipefail
cd "$(dirname "$0")/.."
SERVER=host@192.168.15.3
DIR=rust-hub-build
IMAGE=rust-hub-pi-build:1

ssh "$SERVER" "mkdir -p $DIR/src"
ssh "$SERVER" "mkdir -p $DIR/src"
rsync -a --delete --exclude target --exclude .git --exclude 'docs/screens' ./ "$SERVER:$DIR/src/"
ssh "$SERVER" bash -s <<REMOTE
set -euo pipefail
cd ~/$DIR
mkdir -p cache/cargo cache/target
docker image inspect $IMAGE >/dev/null 2>&1 || docker build -q -t $IMAGE -f src/deploy/Dockerfile.pi-build src/deploy
docker run --rm --cpus=4 --cpu-shares=256 \
  -v "\$PWD/src:/src" -v "\$PWD/cache/cargo:/cache/cargo" -v "\$PWD/cache/target:/src/target" \
  -u "\$(id -u):\$(id -g)" $IMAGE \
  nice -n 10 cargo build --release --locked --target armv7-unknown-linux-gnueabihf \
    -p rust-hub --no-default-features --features pi
REMOTE
mkdir -p target/pi
scp -q "$SERVER:$DIR/cache/target/armv7-unknown-linux-gnueabihf/release/rust-hub" target/pi/rust-hub
ls -la target/pi/rust-hub
