#!/bin/bash
# Build a Rust-HUB bundle for a TV box:  deploy/bundle.sh [armv7|aarch64] [--with-server]
#   -> dist/rust-hub-<arch>/ (binaries, scripts, player, skins, units, firewall, example config,
#      install.sh). Copy it to the device and run:  sudo ./install.sh
# Cross-compiles in Docker on BUILD_HOST (deploy/local.env; "local" = this computer).
# --with-server also builds hub-server for the device (standalone mode: no home server needed).
set -euo pipefail
cd "$(dirname "$0")/.."
[ -r deploy/local.env ] && . deploy/local.env
ARCH=${1:-${ARCH:-armv7}}
WITH_SERVER=0
[ "${2:-}" = "--with-server" ] && WITH_SERVER=1
case "$ARCH" in
  armv7)   DEBARCH=armhf; TRIPLE=arm-linux-gnueabihf; TARGET_TRIPLE=armv7-unknown-linux-gnueabihf ;;
  aarch64) DEBARCH=arm64; TRIPLE=aarch64-linux-gnu;   TARGET_TRIPLE=aarch64-unknown-linux-gnu ;;
  *) echo "unknown arch $ARCH (armv7 | aarch64)"; exit 2 ;;
esac
BUILD_HOST=${BUILD_HOST:-local}
IMAGE=rust-hub-cross-$DEBARCH:1
PKGS="-p rust-hub -p hub-remote -p hub-buttons"
FEAT_SERVER=""
[ $WITH_SERVER = 1 ] && { PKGS="$PKGS -p hub-server"; FEAT_SERVER=",hub-server/torrent"; }

build() {  # runs where Docker is; $1 = folder holding src/ and cache/
  cd "$1"
  mkdir -p cache/cargo cache/target
  docker image inspect "$IMAGE" >/dev/null 2>&1 \
    || docker build -q -t "$IMAGE" --build-arg DEBARCH="$DEBARCH" --build-arg TRIPLE="$TRIPLE" \
         -f src/deploy/Dockerfile.cross src/deploy
  docker run --rm --cpus=4 --cpu-shares=256 \
    -v "$PWD/src:/src" -v "$PWD/cache/cargo:/cache/cargo" -v "$PWD/cache/target:/src/target" \
    -u "$(id -u):$(id -g)" "$IMAGE" \
    nice -n 10 cargo build --release --locked --target "$TARGET_TRIPLE" \
      $PKGS --no-default-features --features rust-hub/tv$FEAT_SERVER
}

OUT=dist/rust-hub-$ARCH
rm -rf "$OUT" && mkdir -p "$OUT/bin" "$OUT/share"
REL=release
if [ "$BUILD_HOST" = local ]; then
  mkdir -p target/cross && rm -rf target/cross/src && mkdir -p target/cross/src
  rsync -a --exclude target --exclude .git --exclude dist ./ target/cross/src/
  ( build "$PWD/target/cross" )
  BIN_DIR=target/cross/cache/target/$TARGET_TRIPLE/$REL
  for b in rust-hub hub-remote hub-buttons $([ $WITH_SERVER = 1 ] && echo hub-server); do cp "$BIN_DIR/$b" "$OUT/bin/"; done
else
  DIR=rust-hub-build
  ssh "$BUILD_HOST" "mkdir -p $DIR/src"
  rsync -a --delete --exclude target --exclude .git --exclude dist --exclude 'docs/screens' ./ "$BUILD_HOST:$DIR/src/"
  ssh "$BUILD_HOST" "$(declare -f build); DEBARCH=$DEBARCH TRIPLE=$TRIPLE TARGET_TRIPLE=$TARGET_TRIPLE IMAGE=$IMAGE PKGS='$PKGS' FEAT_SERVER='$FEAT_SERVER' build ~/$DIR"
  for b in rust-hub hub-remote hub-buttons $([ $WITH_SERVER = 1 ] && echo hub-server); do
    scp -q "$BUILD_HOST:$DIR/cache/target/$TARGET_TRIPLE/$REL/$b" "$OUT/bin/"
  done
fi

cp system/bin/* "$OUT/bin/"
# The Rust home button replaces the old Python script of the same name.
mv "$OUT/bin/hub-buttons" "$OUT/bin/hub-home-button"
cp -r system/player "$OUT/share/player"
mkdir -p "$OUT/share/fonts" && cp crates/rust-hub/ui/fonts/Inter-*.ttf crates/rust-hub/ui/fonts/*LICENSE* "$OUT/share/fonts/" 2>/dev/null || true
[ -d skins ] && cp -r skins "$OUT/share/skins"
cp -r system/units system/firewall "$OUT/"
mkdir -p "$OUT/config" && cp config/hub.example.toml "$OUT/config/"
cp deploy/install.sh "$OUT/" && chmod +x "$OUT/install.sh" "$OUT"/bin/*
echo "$ARCH $(date -u +%Y-%m-%dT%H:%MZ) $(git rev-parse --short HEAD 2>/dev/null || echo dev)" > "$OUT/VERSION"
ls -la "$OUT/bin" | awk 'NR>1 {print $5, $9}' | column -t
echo "bundle: $OUT"
