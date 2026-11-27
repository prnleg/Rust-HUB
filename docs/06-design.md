# 06 · Design (UI/UX)

## Direction

Google TV / Apple TV style: dark, content first, big imagery, calm motion. Smooth beats fancy:
anything that costs frames on the Pi 3 is dropped or pre-rendered on the server.

## Canvas

- Designed at **1280x720** logical pixels, scaled 1.5x when the screen runs at 1080p.
  Preferred: screen stays at 1080p60 for UI and video; UI animation capped at 30 FPS (D19).
- Overscan-safe margins: 48 px left/right, 27 px top/bottom.
- Text minimum 18 px; body 22 px; titles 32-48 px. Readable from the sofa.
- Font: Inter (open licence), bundled. Covers Portuguese accents.

## Layout

```
+--------------------------------------------------------------------+
| [Profile]   Home   Movies   Series   Games   AirPlay      21:30  ● |  <- tabs + clock + status
|                                                                    |
|  HERO: backdrop of the focused item (pre-blurred/darkened on the   |
|  server), title, year · rating · runtime, 2-line synopsis          |
|                                                                    |
|  Continue watching                                                 |
|  [####] [    ] [    ] [    ] [    ]  ->                            |  <- 16:9 cards with progress bar
|  Popular movies                                                    |
|  [  ] [  ] [  ] [  ] [  ] [  ] [  ] ->                             |  <- 2:3 posters
+--------------------------------------------------------------------+
```

- Rows scroll horizontally; the page scrolls vertically one row at a time (focused row stays at a fixed height).
- Title page: full backdrop, big "Play" / "Resume S2E5" button first, then episodes, then streams.
- Stream picker: one line per stream: quality badge, codec badge (green "Direct" / yellow "Transcode"),
  size, source add-on, seeders. Top choice pre-focused.

## Focus

- Focused card: scale 1.06, white 3 px outline, title appears under it. No glow, no shadows (cost).
- Focus always visible, never lost after a screen change; Back restores the previous focus.
- Animations 120-160 ms ease-out; only transform/opacity. Disable on low FPS if needed.

## Controller mapping

| Button | Shell | Player |
|---|---|---|
| D-pad / left stick | Move focus (repeat when held) | Left/right seek 10 s (hold = scrub), up = overlay, down = episodes |
| A | Select | Show overlay / confirm |
| B | Back | Hide overlay / stop (asks) |
| X | Context menu (mark watched, watchlist, choose stream) | Subtitles menu |
| Y | Search | Audio menu |
| LB / RB | Previous / next tab | -30 s / +30 s |
| LT / RT | Page up / down in rows | -10 min / +10 min |
| Start (Menu) | — | Play/pause |
| Back (View) | Info | Stats overlay |
| Xbox (Guide) | Home (from anywhere, also leaves AirPlay) | Stop and go home |

Left stick dead zone 0.45 (drift), same as in Kodi today.

## Colours (initial)

| Token | Value | Use |
|---|---|---|
| bg | `#0E0F12` | background |
| surface | `#1A1C21` | cards, menus |
| text | `#F2F3F5` | main text |
| text-dim | `#A3A7B0` | secondary |
| accent | `#4C8DFF` | progress, selected tab |
| ok / warn | `#3DDC84` / `#FFC24B` | Direct / Transcode badges |

## Languages

English and Português (BR) from day one (Slint `@tr()`). UI language in Settings; audio and
subtitle language preferences separate (e.g. UI in English, audio original, subtitles pt-BR).

## Performance rules

- Images arrive at the exact display size from hub-server; no scaling on the Pi.
- Blur, gradients and darkening baked into backdrop images on the server.
- Rows virtualised: only visible cards + 2 on each side are in memory.
- Target a steady 30 FPS on focus movement at 1080p (no dropped frames beats a higher number); measure in phase 2.
