# 10 · Dev workflow

## Layout (planned)

```
rust-hub/
  README.md
  docs/                       this documentation
  Cargo.toml                  workspace
  crates/hub-protocol/        shared types (Stremio + our API)
  crates/rust-hub/            the shell (Slint UI) - Pi + Mac
  crates/hub-server/          server (Docker)
  mpv/                        mpv.conf + overlay Lua script
  deploy/                     systemd units, Dockerfiles, build-pi.sh, deploy.sh
```

## Mac (UI development)

- Rust: `~/.cargo/bin` (add to PATH: `export PATH="$HOME/.cargo/bin:$PATH"` in `~/.zshrc`).
- Run the shell in a window: `cargo run -p rust-hub` (keyboard arrows/Enter/Esc = controller; a USB/BT
  Xbox controller on the Mac works too via gilrs).
- Demo data built in for now (`src/demo.rs`), so the UI works without the server.
- Keys: arrows = move, Enter = A, Esc/Backspace = B, `[` `]` (or q/e) = LB/RB, h = Xbox button.
- Headless screenshot (no window, works over SSH):
  `cargo run -p rust-hub -- --snapshot out.png down right right select`
  (actions: up down left right select back prev-tab next-tab home).

## Pi build + deploy

1. `deploy/build-pi.sh`: sends the source to the home server, builds in a Docker image
   (Debian bookworm + armhf sysroot) for `armv7-unknown-linux-gnueabihf`, release, stripped.
2. `deploy/deploy.sh`: rsync binary + assets to the Pi, `systemctl restart rust-hub`.
3. Never compile on the Pi.

## Server

- `~/rust-hub-server/docker-compose.yml` on 192.168.15.3, CPU-limited, LAN only.
- `docker compose up -d --build`.

## Testing

- Unit tests for parsing/ranking (stream labels, playback decision) run on the Mac: `cargo test`.
- Every phase has a TV checklist in `05-phases.md`; the owner reports what the TV shows.
- Performance numbers (RAM, CPU, FPS) recorded in `02-current-state.md` per phase.

## Conventions

- Rust 2024 edition, `cargo fmt` + `cargo clippy` clean.
- Small commits; commit only when the owner asks (project rule).
- Same Pi rules as raspi-hub (its `CLAUDE.md`): no reboots while the owner is away,
  back up system files, heavy work at low priority, log changes in `SETUP_LOG.md`.
