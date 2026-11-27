# 01 · Overview

## Vision

One box behind the TV that feels like a modern streaming device (Google TV / Apple TV smoothness),
runs on a Raspberry Pi 3 with 1 GB RAM, and does exactly what this household uses:

- **Watch**: browse and play from the Stremio add-on ecosystem, YouTube, and anything sent from the phone.
- **Play**: stream PC games with Moonlight (Sunshine on the gaming PC).
- **Mirror**: AirPlay from iPhone/Mac (UxPlay).

## Goals

1. Faster and lighter than Kodi on the same Pi (target: smooth focus movement; shell <= 60 MB RAM idle).
2. A better catalog and stream picker than Rivulet: modern layout, smart stream choice, fewer clicks.
3. Controller-first; phone as remote, keyboard and "Send to TV".
4. Reliable as an appliance: boots straight into it, recovers from crashes, never needs a keyboard.
5. A learning project: clean Rust codebase the owner can read, extend and maintain.

## Principles

0. **RAM is the hardest limit (1 GB).** Every feature states its Pi RAM cost; budgets in D15.
1. **Pi = thin screen, server = brain.** Anything heavy (add-on calls, metadata, image resizing,
   transcoding, search, history) runs on the home server. The Pi draws UI and plays video.
2. **Never block the UI.** No network or disk work on the render thread; show placeholders, fill in later.
3. **Reuse open protocols** instead of reinventing: Stremio add-on protocol, mpv, Moonlight/Sunshine, AirPlay.
4. **Controller only must be enough.** Every screen works with the Xbox controller.
5. **SD card friendly.** Almost no writes on the Pi; state lives on the server.
6. **Graceful degradation.** Server down -> clear message; Games, AirPlay and Kodi still work.
7. **One change at a time, tested on the TV** (same rules as the Pi setup notes).

## Scope

In scope: home screen, Watch (Stremio ecosystem), player UI on mpv, Send to TV, phone remote,
YouTube, Games launcher, AirPlay launcher, profiles, English + Portuguese UI, system screens.

Out of scope (now): DRM services (Netflix, Prime: impossible on a 32-bit Pi 3), live TV recording,
a local media library/scraper (no local media), running on other hardware (may come later for free).

## Success criteria

- Kodi no longer needed day to day (it stays as a tile for rare cases).
- Faster from power-on to playing an episode than Kodi + Rivulet.
- The owner prefers using it.
