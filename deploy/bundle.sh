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

# PlayStation emulator built for the Raspberry Pi 3 (NEON graphics renderer, Cortex-A53): the
# generic armhf core from libretro's build server has no NEON and ran PS1 at ~27 fps instead of
# 60+. Built once, cached in cache/cores (RETRO_REBUILD=1 to rebuild).
build_pcsx() {  # runs where Docker is; $1 = build folder
  cd "$1"
  mkdir -p cache/cores
  [ -s cache/cores/pcsx_rearmed_libretro.so ] && [ "${RETRO_REBUILD:-0}" != 1 ] && return 0
  docker run --rm --cpus=4 --cpu-shares=256 -v "$PWD/cache/cores:/out" "$IMAGE" sh -c '
    apt-get update -qq >/dev/null && apt-get install -y -qq git >/dev/null 2>&1 &&
    git clone -q --depth 1 --recursive --shallow-submodules https://github.com/libretro/pcsx_rearmed /b &&
    cd /b && make -s -f Makefile.libretro platform=rpi3 CC=arm-linux-gnueabihf-gcc \
      CXX=arm-linux-gnueabihf-g++ AR=arm-linux-gnueabihf-ar -j4 >/dev/null &&
    cp pcsx_rearmed_libretro.so /out/ && chown "'"$(id -u):$(id -g)"'" /out/*'
}

UXPLAY_TAG=v1.73.7
build_uxplay() {  # runs where Docker is; $1 = build folder. AirPlay with a PIN (Debian 12 has 1.62)
  cd "$1"
  mkdir -p "cache/uxplay-$DEBARCH"
  [ -s "cache/uxplay-$DEBARCH/uxplay" ] && [ "$(cat "cache/uxplay-$DEBARCH/version" 2>/dev/null)" = "$UXPLAY_TAG" ] && return 0
  docker run --rm --cpus=4 --cpu-shares=256 -v "$PWD/cache/uxplay-$DEBARCH:/out" debian:bookworm sh -c '
    set -e; dpkg --add-architecture '"$DEBARCH"'; apt-get update -qq >/dev/null
    DEBIAN_FRONTEND=noninteractive apt-get install -y -qq git cmake pkg-config crossbuild-essential-'"$DEBARCH"' \
      libssl-dev:'"$DEBARCH"' libplist-dev:'"$DEBARCH"' libavahi-compat-libdnssd-dev:'"$DEBARCH"' \
      libgstreamer1.0-dev:'"$DEBARCH"' libgstreamer-plugins-base1.0-dev:'"$DEBARCH"' >/dev/null 2>&1
    git clone -q --depth 1 --branch '"$UXPLAY_TAG"' https://github.com/FDH2/UxPlay /b 2>/dev/null
    mkdir /b/o && cd /b/o
    PKG_CONFIG_LIBDIR=/usr/lib/'"$TRIPLE"'/pkgconfig cmake .. -DCMAKE_SYSTEM_NAME=Linux \
      -DCMAKE_C_COMPILER='"$TRIPLE"'-gcc -DCMAKE_CXX_COMPILER='"$TRIPLE"'-g++ \
      -DNO_MARCH_NATIVE=ON -DNO_X11_DEPS=ON -DCMAKE_BUILD_TYPE=Release >/dev/null
    make -s -j4 >/dev/null 2>&1 && '"$TRIPLE"'-strip uxplay && cp uxplay /out/ && echo '"$UXPLAY_TAG"' > /out/version
    chown -R '"$(id -u):$(id -g)"' /out'
}

OUT=dist/rust-hub-$ARCH
rm -rf "$OUT" && mkdir -p "$OUT/bin" "$OUT/share"
REL=release
if [ "$BUILD_HOST" = local ]; then
  mkdir -p target/cross && rm -rf target/cross/src && mkdir -p target/cross/src
  rsync -a --exclude target --exclude .git --exclude dist ./ target/cross/src/
  ( build "$PWD/target/cross" )
  if [ "$ARCH" = armv7 ]; then
    ( build_pcsx "$PWD/target/cross" ) && mkdir -p "$OUT/cores" \
      && cp target/cross/cache/cores/pcsx_rearmed_libretro.so "$OUT/cores/"
  fi
  if [ "$ARCH" != x86_64 ]; then
    ( build_uxplay "$PWD/target/cross" ) && mkdir -p "$OUT/extra" \
      && cp "target/cross/cache/uxplay-$DEBARCH/uxplay" "$OUT/extra/"
  fi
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
  if [ "$ARCH" = armv7 ]; then
    ssh "$BUILD_HOST" "$(declare -f build_pcsx); IMAGE=$IMAGE RETRO_REBUILD=${RETRO_REBUILD:-0} build_pcsx ~/$DIR" \
      && mkdir -p "$OUT/cores" && scp -q "$BUILD_HOST:$DIR/cache/cores/pcsx_rearmed_libretro.so" "$OUT/cores/"
  fi
  if [ "$ARCH" != x86_64 ]; then
    ssh "$BUILD_HOST" "$(declare -f build_uxplay); UXPLAY_TAG=$UXPLAY_TAG DEBARCH=$DEBARCH TRIPLE=$TRIPLE build_uxplay ~/$DIR" \
      && mkdir -p "$OUT/extra" && scp -q "$BUILD_HOST:$DIR/cache/uxplay-$DEBARCH/uxplay" "$OUT/extra/"
  fi
fi

cp system/bin/* "$OUT/bin/"
# The Rust home button replaces the old Python script of the same name.
mv "$OUT/bin/hub-buttons" "$OUT/bin/hub-home-button"
cp -r system/player "$OUT/share/player"
cp -r system/share/. "$OUT/share/"
mkdir -p "$OUT/share/fonts" && cp crates/rust-hub/ui/fonts/Inter-*.ttf crates/rust-hub/ui/fonts/*LICENSE* "$OUT/share/fonts/" 2>/dev/null || true
[ -d skins ] && cp -r skins "$OUT/share/skins"
cp -r system/units system/firewall "$OUT/"
mkdir -p "$OUT/config" && cp config/hub.example.toml "$OUT/config/"
cp deploy/install.sh "$OUT/" && chmod +x "$OUT/install.sh" "$OUT"/bin/*
echo "$ARCH $(date -u +%Y-%m-%dT%H:%MZ) $(git rev-parse --short HEAD 2>/dev/null || echo dev)" > "$OUT/VERSION"
ls -la "$OUT/bin" | awk 'NR>1 {print $5, $9}' | column -t
echo "bundle: $OUT"
