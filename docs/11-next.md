# 11 · Next: pending TV tests and planned work

Living list. Tick a test when the owner has checked it on the TV; move planned items to
`05-phases.md` / `07-decisions.md` when they are built. Pi RAM cost in brackets (see D-rules:
every proposal states it).

## Pending TV tests (built + deployed 2026-11-27, owner not yet tested)

### Player
- [ ] Resume a started movie (e.g. Hunger Games: Mockingjay 1): loading shows "N peers · X MB/s";
      if the source is slow it switches ("Trying source 2 of 3"); if all fail → title page with a message (D34)
- [ ] B while watching → "Stop watching?" box; Left/Right + A; B again exits; Xbox button exits at once (D35)
- [ ] B inside the X (subtitles) / Y (audio) menu only closes the menu
- [ ] Menus: slide in/out, highlight glides, lists longer than 8 scroll (▲/▼) — *owner: "menus feel smooth" ✅*

### Search + YouTube
- [ ] Search tab: Down → keyboard; type "hunger"; Movies / Series rows appear while typing (D36)
- [ ] Right from the keyboard → results; Left on the first card / B → keyboard; A opens the title page
- [ ] YouTube row: focused video shows title + channel under the keyboard; A plays it directly (D40)
- [ ] 30 fps video plays at 1080p; a 60 fps video plays at 1080p30 via the server (starts ~1-2 s slower, seek works) (D44)
- [ ] After a YouTube video, back on the Search tab with the same search

### Settings
- [ ] Settings tab: values readable; A cycles Screensaver (2/5/10/15/30 min) and Black screen (15/30/60/never) (D38)
- [ ] Black screen: after the chosen idle time the screensaver fades to plain black; any button wakes (D37)
- [ ] Stremio sign-in with the TV keyboard (Shift, Next, Sign in); wrong password shows the error;
      after sign-in: "email · N add-ons", Home gets **My list**, own add-ons used (D39)
- [ ] Sign out: A twice on the Stremio row
- [ ] About this Pi: IP · temperature · free RAM · uptime

### Bluetooth speaker
- [ ] Settings → Bluetooth speaker → On; Pair a phone → phone sees the device name (ui.device_name) for 2 min; pair; play Spotify (D43)
- [ ] Later: phone reconnects without pairing again; speaker Off → phone can't connect
- [ ] Controller still works while a phone plays music

### Games + connecting screens
- [ ] Games tab: apps from the PC (turn the PC on once so the list + MAC are learned) (D41)
- [ ] Choose an app with the PC on → "Connecting to Gaming PC…" card → stream (D42)
- [ ] PC off, before the MAC is known → "The Gaming PC is off" card → back home
- [ ] PC off, MAC known, WoL enabled on the PC → "Waking the Gaming PC…" → stream
      (PC needs: BIOS Wake on LAN; adapter "Allow this device to wake" + "Wake on Magic Packet"; Fast Startup off)
- [ ] AirPlay tab → styled "AirPlay · the device name" card instead of console text

### Now Playing (Bluetooth speaker) — built 2026-11-27 (D45)
- [ ] Phone plays via the device name (ui.device_name): after ~10 s idle (or instead of the screensaver) the Now Playing page
      opens: cover, title, artist, album, progress, blurred cover background
- [ ] A = play/pause on the phone, ← / → = previous / next track, B = back to the menu
- [ ] New song while browsing: small "♪ title — artist" toast instead of taking the screen
- [ ] Phone disconnects → page closes

### Settings with categories — built 2026-11-27 (D46)
- [ ] Settings: Down → categories; Right/A → rows; Left/B → back; hint line under the rows
- [ ] Playback: Subtitles (Portuguese BR / English / Off) and Subtitle size apply on the next video;
      Audio language Portuguese picks the dubbed track; Best stream quality 720p changes the Play pick
- [ ] Bluetooth: Pair a controller (hold the pair button, then A; 60 s); Controller row shows connected / battery
- [ ] Games: Stream quality (1080p30 15 Mbit/s · 1080p60 10 · 720p60 10) used by the next Games launch;
      Wake the PC (after the Pi has seen the PC on once)
- [ ] Stremio: Refresh add-ons and catalogs; Clear Continue watching (A twice)
- [ ] System: Network, Speed to the server (expect ~40 Mbit/s), Storage, Power supply, This Pi,
      Restart Rust-HUB / Restart the Pi / Shut down (A twice). The Power tab is gone (moved here)

### Trailers + My list + Stremio sync + Up next — built 2026-11-27 (D47-D49)
- [ ] Title page: "Trailer" button (when Cinemeta has one) plays it; back to the title page after
- [ ] Signed in: "+ My list" / "✓ My list" button adds/removes the title in your Stremio library;
      Home "My list" row follows
- [ ] Signed in: watch a bit of a movie → Stremio on the phone shows it in Continue watching at the
      same time (synced at most once a minute, and at the end)
- [ ] Series episode to the end: black "Up next · S1 E4 · title · Starting in 10 s" card; A plays now,
      B goes back; then Rust-HUB opens the series on that episode and starts it (Settings → Play next
      episode = On)

### Continue watching, game art, phone remote — built 2026-11-27 (D50-D52)
- [ ] Home → Continue watching card: hint "Y  Remove from Continue watching"; Y twice removes it
- [ ] Games tab: real games added in Sunshine show Steam box art (Desktop / Steam Big Picture keep colours)
- [ ] Phone remote: open **http://<tv-box-ip>:8080** on the phone (Safari: Share → Add to Home Screen)
  - [ ] D-pad / OK / Back / Home move around Rust-HUB (hold an arrow to repeat)
  - [ ] "Search on the TV": typed text opens the Search tab with results
  - [ ] "Play a YouTube link": share a link from the YouTube app → paste → plays on the TV
  - [ ] During a video: OK = pause, ◀◀/▶▶ = ∓30 s, Back = "Stop watching?", Subtitles / Y menus
  - [ ] During Games / AirPlay: Home or Back returns to Rust-HUB

### Security changes — 2026-11-27 (D54, docs/12-security.md)
- [ ] Phone remote: Settings → System → Phone remote → QR code → scan with the phone camera → remote
      works (an unpaired phone sees "This phone isn't paired yet")
- [ ] AirPlay still connects after the firewall + fixed ports (mirror from the iPhone)
- [ ] Games still streams (Moonlight in its sandbox) when the PC is on
- [ ] Everything else as before (Home, title page, player, YouTube, Search)

### New layout, skins, standalone — 2026-11-27 (D55-D60)
- [ ] After the move to /opt/rust-hub: Home, title page, player, Search, YouTube, Settings, Games,
      AirPlay, Bluetooth speaker all as before
- [ ] Xbox / B button leaves AirPlay and the player (new Rust helper)
- [ ] AirPlay returns home 4 s after the phone stops mirroring (new Rust helper)
- [ ] Settings → Screen → Skin: Default → OLED Black → Sunset apply at once; posters / backdrops
      reload in the new colours; the choice survives a restart
- [ ] Player overlay uses the skin's accent colour

### Fixes from the owner's first tests — 2026-11-27 (D61)
- [ ] AirPlay: the "waiting" card disappears once the phone starts mirroring (black around the picture).
- [ ] AirPlay: one B / Xbox press leaves (if a press is still lost, it's the radio: see D61).
- [ ] Back from Games or AirPlay: same tab and card as before (not Home).
- [ ] Settings: moving to Bluetooth / System doesn't lag; values show "…" for a moment, then fill in.
- [ ] Status bar: a phone connected over Bluetooth shows as an accent dot with its name.
- [ ] Phone on the speaker + controller together: controller keeps working and can reconnect.
- [ ] iPhone: after "Forget This Device" + pairing again, the TV is in the AirPlay/audio output list and music plays; Now Playing shows.
- [ ] Controller input with the phone connected: no delay-then-burst. If it still happens, the fix is hardware (USB cable, or a USB Bluetooth dongle just for the controller) — the Pi 3 shares one radio for Wi-Fi + Bluetooth.
- [ ] Games: Settings → Games → Stream quality → "720p · 30 fps · 8 Mbit/s": less lag in action scenes?

### Second round — 2026-11-27 (D62–D65)
- [ ] Bluetooth music with the controller in use: fewer skips than before (medium SBC quality + 1 s buffer). `journalctl -u bluealsa | grep bit-pool` should show max 35.
- [ ] Player: one B shows "Stop watching?" and stays; B again (or Exit) quits; the Xbox button still quits at once.
- [ ] Stream picker: rest ~1 s on a stream → "Checking audio tracks…" → "Audio: Portuguese 5.1 · English 5.1 · Subtitles in the file: …".
- [ ] YouTube 60 fps videos for 20+ min: no slowdown (hub-server ffmpeg ~400 MB instead of 1 GB).
- [ ] Phone, while a video plays: paste a link → Play now / Play next / Add to queue; TV shows "Added to the queue: <title>".
- [ ] Phone Up next list: thumbnails + titles, ▲ / ▶ / ✕, Skip to next, Clear.
- [ ] End of a YouTube video with a queue: Up next countdown with the next title; A / timeout plays it, B = menu.
- [ ] Nothing playing + empty queue: "Play" / "Add to queue" start the video at once.

## Planned (owner-approved list, 2026-11-27)

### Next batch (recommended order) — ✅ all built 2026-11-27, TV tests above
1. **Now Playing for the Bluetooth speaker** — title / artist / album / progress from AVRCP (BlueZ
   MediaPlayer1); cover art looked up by hub-server (iTunes Search / Cover Art Archive; AVRCP cover
   art is unreliable on iPhone); blurred cover background; replaces the screensaver while music plays;
   go home when the phone disconnects. [~2 MB]
2. **Bigger Settings** [0 MB each]
   - Playback: subtitle language + size, preferred audio language (pt-BR / original), auto-play next
     episode, max quality (1080p / 720p for weak Wi-Fi)
   - Controller: battery %, pair a new controller (2-min window), stick dead zone
   - Games: resolution / fps / bitrate, default app, "Wake the PC now", PC status / MAC
   - Home: which catalogs/rows to show, order, clear Continue watching
   - Stremio: re-sync add-ons, enable/disable individual add-ons
   - AirPlay: name, on/off
   - System: Wi-Fi signal + speed test to the server, storage, temperature, power warnings,
     restart / shut down (fold the Power tab in), check for updates
3. **Trailers** — "Trailer" button on the title page (Cinemeta `trailers` → our YouTube path). [0 MB]
4. **Two-way Stremio sync** — write watch progress back to the account library (phone Stremio shows
   the same Continue watching); Add/Remove "My list" button on the title page. [0 MB]
5. **Up next** — countdown at the end of an episode, then play the next one. [0 MB]

### Then
6. ✅ Remove from Continue watching (Y on a card).
7. ✅ Game box art (Steam artwork via hub-server).
8. ⛔ HDMI-CEC: **blocked by the display driver** (D53). Needs a test of the full KMS driver
   (`vc4-kms-v3d`, boot change, owner at home): check Moonlight, AirPlay (UxPlay `-rpifb`), mpv and
   Rust-HUB under KMS; if all work, install `cec-utils` and add a small CEC daemon (TV remote keys →
   Rust-HUB/player, TV standby on the black screen). [~1-5 MB]
9. ✅ Phone remote / keyboard / Send to TV (hub-remote, port 8080). [1.6 MB]
10. Layout skins (tier 2): `slint-interpreter`, opt-in for stronger boards (docs/skins.md).
11. Standalone on a Pi 4/5 (64-bit): try `deploy/bundle.sh aarch64 --with-server` end to end.
12. Efficiency (needs the owner home): NetworkManager → systemd-networkd (~15 MB), polkit off
    (~8 MB), `camera_auto_detect=0`.
13. Phone remote extras (later): QR code on the TV to open it, "Send to TV" from the iOS share sheet
    (Shortcut), fixed address (DHCP reservation for the Pi).

### Polish
- Player overlay: clock and "Ends at 22:41".
- Subtitle delay / size from the X menu.
- Friendly screens when hub-server or the Wi-Fi is down.
- Back up hub-server data (`cache/history.json`, `cache/stremio.json`).
- Splash: harmless "Could not prepare the virtual console (/dev/tty0)" warning in the journal.
- Screensaver clock dot artifacts (R13).

### One Bluetooth device at a time — 2026-11-27 (D67)
- [ ] Phone connected, then the controller (Xbox button): phone is disconnected, TV says "Xbox Wireless Controller connected · <phone> disconnected …".
- [ ] Controller connected, then the phone: controller is disconnected (turns off), TV says so; music plays clean.

### Streams, search keys, Home — 2026-11-28 (D68–D70)
- [ ] Stream list: LB / RB cycles All · Portuguese · English · …; a PT pick that stalls only falls back to PT backups.
- [ ] Search keyboard: X deletes, Y = space, Start jumps to the results, Left on the first column wraps.
- [ ] A USB keyboard types straight into Search (Backspace deletes).
- [ ] Xbox button from a title page / stream list / sign-in / Now Playing / Settings: lands on the Home tab.

### Live TV + keyboard column — 2026-11-28 (D71–D72)
- [ ] TV tab: Pluto TV categories (Filmes, Séries, Novelas, Esportes …) with "Now: … · 11:10 next".
- [ ] A on a channel plays it at once; B asks "Stop watching?"; back on the same card.
- [ ] Search "acao" / a channel name: a "TV channels" row after Movies / Series.
- [ ] Keyboard: → from the last letter column (or ← from the first) lands on Delete / Space / Clear.
- [ ] LB / RB from a row onto the TV tab while it's still empty: no crash.
- [ ] (Later) antenna: tuner + tvheadend on the server, `HUB_TV_M3U` → channels first on the TV tab.

### Easier TV — 2026-11-28 (D73)
- [ ] TV tab opens with "Open TV" first: CNN Brasil, Jovem Pan News, Record News, SBT News, TV Senado, TV Aparecida (YouTube live, only while on the air) + TV Cultura / UOL (Pluto).
- [ ] A broadcaster plays live (video + sound); "Watched recently" row appears first next time.
- [ ] LT / RT jump 4 rows (all tabs); the TV tab says so once per start.

### TV groups + retro games — 2026-11-28 (D74–D75)
- [ ] TV tab: a row of big tiles (Open TV, News, Sports, Movies, Series, Novelas & Reality, Kids & Anime, Cooking, Home & Building, Music, …); A opens one with its lists; B back to the tiles.
- [ ] Back from a channel: same group and card.
- [ ] Retro: copy a game into /var/lib/rust-hub/roms/snes (scp) → Games tab shows "Super Nintendo (1)" with box art.
- [ ] A starts it full screen with sound; controller works (Xbox A = SNES B, bottom); full speed.
- [ ] Xbox button quits back to the Games tab; next start continues where you left.
- [ ] View + RB / LB save / load; View + Y menu.
- [ ] PlayStation game (.chd / .cue) speed on the Pi 3.

### Live fix + UX round — 2026-11-28 (D76–D84)
- [ ] Open TV → YouTube lives (SBT, CNN Brasil, Record News…) start in a few seconds, sound in sync, controller works (← → say "Live TV").
- [ ] Audio = Portuguese (Settings → Playback): Play on a movie with a PT release (≥ 3 seeders) starts the PT one.
- [ ] In a TV channel: ↑ / ↓ change channel (banner: name, "Channel 3 of 14", now / next); B back lands on the last channel watched.
- [ ] Player: Menu button = sleep timer (30 / 60 / 90 min / end of video); message shows; it quits on time.
- [ ] Y on a channel: "★ added to Favorites"; Favorites row on the TV tab; Y again removes.
- [ ] Home: "Live TV" row after Continue watching (favorites first).
- [ ] View button: help card for the current screen (Home, TV, Search keyboard, title page, stream list, Now Playing); any button closes.
- [ ] Search with nothing typed: "Popular now" (+ "Recent searches" after you opened a result).
- [ ] Title page: "More like this" → Search page with titles of the same genres.
- [ ] Phone: "Now playing" card with seek bar / ±10 s while a video plays (Live: no bar).
- [ ] Phone: Add games → pick console + files → progress → toast "Added …" → Games tab shows them.
- [ ] Settings → Screen → Text size: Normal / Large / Extra large, applies at once.

### Faster open / close — 2026-11-28 (D89–D91)
- [ ] Rest ~1 s on a YouTube or live TV card, then A: picture in ~5–6 s (was ~12 s); first time on a card without resting is slower (link lookup 3–5 s).
- [ ] Leaving the player: the device-name card shows right away, then the menu (~4 s).
- [ ] Movies / series still play (player wrapper is now `rust-hub --player`), resume works, subtitles / audio language as set.

### Games browsing — 2026-11-28 (D92)
- [ ] Games → Retro consoles → Super Nintendo: A–Z rows; ↑ ↓ letters, LT / RT 4 letters; B back to consoles.
- [ ] Search "mario": a "Games" row first with every match.
- [ ] Quit a game: back on the same console page and game (no Home flash).
- [ ] "Recently played" row on the Games tab.

### Security, screen, saves — 2026-11-29 (D93–D98)
- [ ] Settings → Screen → Screen resolution shows "1920x1080 · A to read the TV again"; A: "Reading the TV again…", the menu comes back in the same place.
- [ ] Start the box with the TV off, then turn the TV on: the menu is the right size (it asks the TV again at start); otherwise the row above fixes it.
- [ ] AirPlay tile: the card shows "PIN for a new device: NNNN"; the iPhone asks for it once, mirrors; a second time it doesn't ask.
- [ ] Bluetooth → Pair a phone: the row and a message show "Code NNN NNN"; the phone asks for that code; music plays. (If the phone never asks, tell: it fell back to "Just Works".)
- [ ] Retro game start card: "Menu: hold View + Y · Quit: Xbox button"; View + Y opens the menu (no "Close content").
- [ ] Quit a game: saves reach the server (`journalctl -u hub-retro-backup`: "saved" or "unchanged").
- [ ] Movies / torrents still play (stremio-server now behind the gate; hub-server allow-list).

### Hardware (owner)
- **USB Bluetooth adapter** (e.g. TP-Link UB500, Realtek RTL8761B; firmware in Pi OS `firmware-realtek`).
  Measured 2026-11-27: the Pi 3's built-in Bluetooth talks to the CPU over a serial line that
  overruns (`oe` in `/proc/tty/driver/ttyAMA`, kernel "Frame reassembly failed" / "Unexpected start
  frame") as soon as phone audio and the controller are busy together — music skips, presses
  arrive late in bursts, the controller drops when the phone (re)connects. Locking the CPU at
  1200 MHz didn't help. With the adapter: `dtoverlay=disable-bt` (boot change, owner home),
  re-pair phone + controller once. ~0 MB.
- Power: the Pi is powered from the TV's USB port (owner's choice, 2026-11-29); undervoltage
  warnings are expected. If crashes come back, a 5 V 2.5 A supply is the fix.
- Quality SD card + spare; heatsinks; DHCP reservation for the Pi.
