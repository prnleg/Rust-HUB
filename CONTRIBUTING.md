# Contributing to Rust-HUB

Thanks for helping! Rust-HUB is a TV home screen for small Linux boards. Everything is Rust except
the player overlay (Lua, for mpv) and a few shell scripts.

## Get going (no TV needed)

```
git clone https://github.com/prnleg/Rust-HUB && cd Rust-HUB
cargo test --workspace                       # unit tests
cargo run -p rust-hub -- --demo              # the shell in a window, with demo content
cargo run -p rust-hub -- --snapshot shot.png down right select   # headless screenshot
cargo run -p hub-server                      # the server on 127.0.0.1:7070 (standalone defaults)
```

`--snapshot` renders exactly what the TV shows (software renderer) after replaying focus actions
(`up down left right select back prev-tab next-tab home option`, plus `type:some_text` for Search
and `np-demo` for Now Playing). Use it to review UI changes and to add screenshots to PRs.
`RUST_HUB_SKIN=<id>` picks a skin, `RUST_HUB_CONFIG=<file>` a config.

Linux needs: `libfontconfig1-dev libxkbcommon-dev libinput-dev libudev-dev` (and a C toolchain).

## Map

Start with [docs/03-architecture.md](docs/03-architecture.md) (parts, crates, modules, files on a
device). Then:

| You want to… | Look at |
|---|---|
| Change how it looks | `crates/rust-hub/ui/app.slint`; make it skinnable via `Theme` ([docs/skins.md](docs/skins.md)) |
| Make a skin | [docs/skins.md](docs/skins.md) — no Rust needed |
| Add a setting | `crates/rust-hub/src/settings/mod.rs` (`Id`, `CATS`, `label`, `hint`, `value`, `settings_activate`) + `prefs.rs` if it's saved |
| Add a server endpoint | route in `crates/hub-server/src/main.rs`, handler in `api.rs`, shared types in `crates/hub-protocol` |
| Add a config key | `crates/hub-config/src/lib.rs` + `config/hub.example.toml` |
| Change what runs on the device | `system/` (scripts, units, player, firewall), `deploy/install.sh` |
| Support a new board | `deploy/Dockerfile.cross`, `deploy/bundle.sh`, notes in `docs/install.md` |

## Rules of the house

- **RAM first.** Every change says what it costs on a 1 GB Pi 3. Heavy work belongs in hub-server.
- **The UI thread never blocks.** Network and disk on threads; results come back through `Msg`.
- **Security** ([docs/12-security.md](docs/12-security.md)): new hub-server routes sit behind the
  key; URLs from add-ons or clients are http(s)-only and go through `netguard`; anything parsing
  network data on the TV box runs sandboxed (systemd); the phone remote stays paired-only. Add an
  attack test for new network-facing code.
- **No personal data in the repo** (addresses, names, keys): it goes in `/etc/rust-hub/hub.toml`
  or `deploy/local.env` (ignored by git).
- `cargo fmt`, `cargo clippy --workspace`, `cargo test --workspace` before a PR (CI runs them).
- Small PRs, one topic each, with a screenshot (`--snapshot`) for UI changes.
- Decisions that change behaviour go into `docs/07-decisions.md` (one line: what and why).

## Testing on a device

`deploy/local.env` (from `.example`) + `deploy/deploy.sh start` builds and installs on your box.
Logs: `journalctl -u rust-hub -u hub-player -u hub-server -f`.

## License

By contributing you agree that your work is licensed under MIT OR Apache-2.0, like the project.
