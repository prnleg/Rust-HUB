# 10 · Dev workflow

Layout of the repository and of a device: [03-architecture.md](03-architecture.md).
Getting started and house rules: [CONTRIBUTING.md](../CONTRIBUTING.md).

## On a computer (UI development)

- Run the shell in a window: `cargo run -p rust-hub -- --demo` (keyboard arrows/Enter/Esc =
  controller; a USB/BT Xbox controller works too via gilrs).
- Keys: arrows = move, Enter = A, Esc/Backspace = B, `[` `]` (or q/e) = LB/RB, h = Xbox button,
  y = Y.
- Headless screenshot (works over SSH, also on the device):
  `cargo run -p rust-hub -- --snapshot out.png down right right select`
  (actions: up down left right select back prev-tab next-tab home option, `type:text`, `np-demo`).
  `RUST_HUB_SKIN=<id>` and `RUST_HUB_CONFIG=<file>` to try skins / configs.
- hub-server locally: `cargo run -p hub-server` (standalone defaults: 127.0.0.1:7070, built-in
  engine only with `--features torrent`).

## Build + install on a device

1. `deploy/local.env` (copy of `local.env.example`): your TV box, its CPU, where to build.
2. `deploy/bundle.sh <armv7|aarch64> [--with-server]`: cross-compiles in Docker
   (`deploy/Dockerfile.cross`, Debian Bookworm sysroot) and assembles `dist/rust-hub-<arch>/`.
3. `deploy/install.sh` runs on the device (installs to `/opt/rust-hub`, units, firewall).
4. `deploy/deploy.sh [start]` = 2 + 3 for the machines in `local.env` (+ the server key in a split
   setup). Never compile on a Pi 3.

## Server (split setup)

- `deploy/deploy-server.sh`: builds the hub-server Docker image on `SERVER_HOST`, creates the
  shared key, starts the container (IPv4 only, low CPU priority, 1 GB RAM).

## Testing

- `cargo test --workspace` (navigation, config, skins, SSRF guard, links, dates).
- UI: `--snapshot` screenshots; player overlay: mpv on the device (`HUB_OSD_DUMP`).
- Security tests: [12-security.md](12-security.md) — re-run after changing anything network-facing.
- TV checklists in [11-next.md](11-next.md).

## Conventions

- Rust 2024 edition, `cargo fmt` + `cargo clippy` clean, CI on every push.
- Small commits; behaviour changes get a line in `07-decisions.md`.
- No personal data in the repo: it goes in `/etc/rust-hub/hub.toml` / `deploy/local.env`.
