# Skins

A skin changes how Rust-HUB looks — colours, shapes, card sizes, tabs, font, a background picture,
animation speed — **without rebuilding anything**. Like Kodi skins, anyone can make one and share
it as a folder.

| Default | OLED Black | Sunset |
|---|---|---|
| ![Default](screens/skin-default.png) | ![OLED](screens/skin-oled.png) | ![Sunset](screens/skin-sunset.png) |

## Use a skin

- **On the TV:** Settings → Screen → Skin (A cycles through the installed skins; applies at once).
- **In hub.toml:** `[ui] skin = "sunset"` (Settings' choice wins once you pick one there).
- Skins are looked up in this order (first match wins):
  1. `~/.config/rust-hub/skins/<id>/` — your own
  2. folders in `[ui] skin_dirs` of `/etc/rust-hub/hub.toml`
  3. `/opt/rust-hub/share/skins/<id>/` — installed with Rust-HUB
  4. `./skins/<id>/` — when developing

`<id>` is the folder name. "default" is built in and always works; a broken skin falls back to it
(the reason is in `journalctl -u rust-hub`).

## Make a skin

1. Copy `skins/default` to `~/.config/rust-hub/skins/myskin`.
2. Edit `skin.toml`. Every key is optional: leave out what you don't change.
3. Preview it without a TV (on any computer with the source):
   ```
   RUST_HUB_SKIN=myskin cargo run -p rust-hub -- --snapshot shot.png down
   ```
   (`--snapshot` renders one frame; actions after it move the focus: `up down left right select`.)
4. On the TV: Settings → Screen → Skin.

A typo in a key name is an error (so a misspelt key doesn't silently do nothing).

## `skin.toml` reference

Sizes are in design pixels: the UI is designed at 1280×720 and scaled to the screen.

```toml
name = "My skin"            # shown in Settings
author = "you"
description = "One line about it."

[colors]                    # "#RRGGBB" or "#RRGGBBAA"
background = "#0E0F12"      # everything behind the content
surface = "#1A1C21"         # buttons, panels, keys
text = "#F2F3F5"
text_dim = "#A3A7B0"        # secondary text
accent = "#4C8DFF"          # tab underline, progress bars, highlights
focus = "#F2F3F5"           # focused button fill, focused card ring
focus_text = "#0E0F12"      # text on a focused button

[shape]
roundness = 1.0             # multiplies every corner radius: 0 square … 3 very round

[layout]
margin = 48                 # left/right page margin
row_height = 280            # height of a row of cards (title + cards)
poster_width = 128          # poster cards (2:3)
poster_height = 192
wide_width = 240            # wide cards (16:9: Continue watching, YouTube)
wide_height = 135
card_gap = 22               # space between cards
focus_grow = 6              # how much a focused card grows
tabs = "underline"          # "underline" or "pill"

[font]
family = "Inter"            # any font installed on the device (Inter is bundled)

[background]
image = ""                  # e.g. "background.jpg" (JPEG or PNG) in the skin folder
dim = 0.6                   # 0 = picture as is … 1 = hidden behind the background colour

[motion]
speed = 1.0                 # animation length: 2 = twice as slow, 0.5 = faster, 0 = instant
```

### Notes

- **Images follow your colours.** Backdrops fade into `background` and poster corners are rounded
  in it; hub-server bakes them per colour, so any background works.
- **Low-power boards:** big background pictures and long animations cost GPU time on a Pi 3; keep
  `speed` ≤ 1.5 and pictures ≤ 1920×1080 JPEG.
- **The player** (the overlay during a video) takes `text`, `text_dim` and `accent` too.

## How it works (for developers)

The UI (`crates/rust-hub/ui/app.slint`) reads every look-related value from one global, `Theme`.
That global is the **skin contract**: `skin.rs` parses `skin.toml`, merges it over the default skin
and sets the `Theme` properties at start and when the skin changes. To make something skinnable:

1. Add an `in-out property` to `Theme` (with the default skin's value).
2. Use `Theme.<name>` in the UI instead of a literal.
3. Add the key to `SkinFile` / `merge` / `apply` in `skin.rs`, to `skins/default/skin.toml`, and to
   this page.

### Next: layout skins

Today's skins change values, not structure. The next tier is **layout skins**: a skin ships its own
`app.slint` implementing the same `AppWindow` properties and callbacks, loaded at runtime with
`slint-interpreter` (opt-in, for boards with CPU to spare). The property list of `AppWindow` is the
contract that makes this possible; keeping it stable is a rule for UI changes.
