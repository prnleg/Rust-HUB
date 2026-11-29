-- Rust-HUB player overlay for mpv 0.35 (ASS drawing; nothing extra in Rust-HUB's RAM).
--
-- * "Loading <title>…" until the first frame.
-- * Bottom panel (title, seek bar with buffered part, times, button hints) for 4 s after any
--   button and always while paused.
-- * X / Y open subtitle / audio menus with language names; D-pad moves, A picks, B closes.
-- * Subtitles listed in /tmp/hub-play.json are added here (with their language) and pt-BR is
--   selected unless the audio is already Portuguese.
-- * Every action here is a script binding: they never auto-repeat (except D-pad seek/menu moves).

local assdraw = require("mp.assdraw")
local utils = require("mp.utils")

local W, H = 1920, 1080
local ov = mp.create_osd_overlay("ass-events")
ov.res_x, ov.res_y = W, H

local title = mp.get_property("force-media-title") or ""

-- The play request (written by Rust-HUB, completed by hub-player).
local function read_request()
    local f = io.open("/tmp/hub-play.json", "r")
    if not f then return {} end
    local req = utils.parse_json(f:read("*a") or "") or {}
    f:close()
    return req
end
local request = read_request()
-- Live TV: the list the channel came from ({channels = {{id, name, meta}}, index = 1-based}).
local tv = request.tv and request.tv.channels and #request.tv.channels > 0 and request.tv or nil
if tv then tv.meta = (tv.channels[tv.index] or {}).meta end
-- Sleep timer: quit at this mp.get_time() (or at the end of the video: sleep_eof).
local sleep_at, sleep_eof = nil, false
-- hub-server wants its key; only its own links get it (never add-on / Pluto / YouTube hosts).
mp.add_hook("on_load", 50, function()
    local path = mp.get_property("path") or ""
    local srv = request.server or ""
    local own = srv ~= "" and path:sub(1, #srv + 1) == srv .. "/"
    mp.set_property("file-local-options/http-header-fields", own and ("x-hub-key: " .. (mp.get_opt("hub-key") or "")) or "")
end)

local function sleep_label()
    if sleep_eof then return "Sleep: at the end of this video" end
    return string.format("Sleep in %d min", math.ceil((sleep_at - mp.get_time()) / 60))
end

-- YouTube queue (hub-remote): a JSON list of {id, title, channel, thumb}; {} if none.
local function read_queue()
    local f = io.open("/run/hub-remote/queue.json", "r")
    if not f then return {} end
    local t = f:read("*a")
    f:close()
    return utils.parse_json(t or "") or {}
end

-- Shared secret for hub-server (progress reports).
-- (hub-player passes it: --script-opts=hub-key=...)
local server_key = mp.get_opt("hub-key") or ""
local sub_pref = (request.prefs or {}).sub_lang or "pob"

-- Transcoded stream (hub-server ffmpeg): it can't seek by itself, so a seek reopens it at
-- &t=<seconds>. `offset` = where the current stream started in the movie.
local tc = {
    on = request.transcode == true,
    base = request.url or "",
    session = request.session or "",
    duration = tonumber(request.duration) or 0,
    offset = tonumber(request.start) or 0,  -- resumed streams start at &t=start
    pending = nil,   -- target while the user is still pressing (debounced)
    timer = nil,
    keep_sub = nil,  -- subtitle language to re-select after reopening ("no" = off)
    keep_aid = nil,
}
local show_until = 0
local open_menu -- defined below (used by the file-loaded handler)
local menu = nil -- { kind = "sub"|"audio", items = {{id=, label=}}, sel = n }

-- Theme: the active skin's colours from the request ("#RRGGBB"), else the default skin's.
-- ASS colours are &HBBGGRR&.
local function ass_color(hex, fallback)
    local r, g, b = (hex or ""):match("^#(%x%x)(%x%x)(%x%x)")
    if not r then return fallback end
    return string.format("&H%s%s%s&", b:upper(), g:upper(), r:upper())
end
local theme = request.theme or {}
local TEXT = ass_color(theme.text, "&HF5F3F2&")
local DIM = ass_color(theme.dim, "&HB0A7A3&")
local ACCENT = ass_color(theme.accent, "&HFF8D4C&")
local FONT = "Inter"

local LANG = {
    pob = "Português (BR)", ["pt-br"] = "Português (BR)", ptbr = "Português (BR)",
    por = "Português", pt = "Português",
    eng = "English", en = "English",
    spa = "Español", es = "Español", spl = "Español (LatAm)",
    fre = "Français", fra = "Français", fr = "Français",
    ger = "Deutsch", deu = "Deutsch", de = "Deutsch",
    ita = "Italiano", it = "Italiano",
    jpn = "日本語", ja = "Japanese",
    rus = "Русский", ru = "Russian",
    hin = "Hindi", hi = "Hindi",
}

local function lang_name(lang, fallback)
    if lang and lang ~= "" then
        return LANG[lang:lower()] or lang:upper()
    end
    return fallback or "Unknown"
end

local function clean(s)
    return (s or ""):gsub("[{}\\]", "")
end

local function fmt(t)
    if not t or t < 0 then return "--:--" end
    local h, m, s = math.floor(t / 3600), math.floor(t % 3600 / 60), math.floor(t % 60)
    if h > 0 then return string.format("%d:%02d:%02d", h, m, s) end
    return string.format("%d:%02d", m, s)
end

-- ---------- animation ----------
-- The overlay is redrawn every 0.25 s; while something moves it is redrawn at 30 fps for a
-- moment (short bursts only: each redraw costs a little CPU on the Pi).
local FADE = 1 -- opacity multiplier for what is being drawn (0..1)
local anim = { timer = nil, till = 0 }
local render -- defined below

local function ease(t)
    t = math.max(0, math.min(1, t))
    return 1 - (1 - t) ^ 3
end

local function animate(seconds)
    anim.till = math.max(anim.till, mp.get_time() + seconds)
    if anim.timer then return end
    anim.timer = mp.add_periodic_timer(1 / 30, function()
        render()
        if mp.get_time() > anim.till then
            anim.timer:kill()
            anim.timer = nil
            render()
        end
    end)
end

local function fa(alpha) -- ASS alpha (0 = solid) faded by FADE
    return math.floor(255 - (255 - alpha) * FADE + 0.5)
end

local function rect(a, x0, y0, x1, y1, color, alpha)
    a:new_event()
    a:pos(0, 0)
    a:append(string.format("{\\an7\\bord0\\shad0\\1c%s\\1a&H%02X&}", color, fa(alpha)))
    a:draw_start()
    a:rect_cw(x0, y0, x1, y1)
    a:draw_stop()
end

local function text(a, x, y, align, size, color, s, bold)
    a:new_event()
    a:pos(x, y)
    a:append(string.format("{\\an%d\\fn%s\\fs%d\\b%d\\bord0\\shad0\\1c%s\\alpha&H%02X&}",
        align, FONT, size, bold and 1 or 0, color, fa(0)))
    a:append(clean(s))
end

-- Panel: fades in when it appears and out when it hides.
local panel = { on = false, t = 0 }
local PANEL_IN, PANEL_OUT = 0.18, 0.25
-- Menu: slides in from the right; `closing` keeps the old one sliding out.
local MENU_IN, MENU_OUT, MENU_W, ROWS, ROW_H = 0.22, 0.16, 620, 8, 72
local closing = nil
-- "Stop watching?" box (B while playing): { sel = 1 keep / 2 exit, t0 = open time }
local confirm = nil
-- Up next (end of an episode, request.next set): { t0 = start of the countdown }
local upnext = nil
local UPNEXT_SECS = 10

local function draw_upnext(a, now)
    local left = math.max(0, math.ceil(UPNEXT_SECS - (now - upnext.t0)))
    local nx = request.next or {}
    FADE = ease((now - upnext.t0) / 0.3)
    rect(a, 0, 0, W, H, "&H000000&", 0x00)
    text(a, 160, 380, 7, 32, DIM, "Up next", true)
    text(a, 160, 430, 7, 60, TEXT, nx.label or "", true)
    text(a, 160, 510, 7, 40, TEXT, nx.title or "")
    -- countdown bar
    local x0, x1, y = 160, 960, 600
    rect(a, x0, y, x1, y + 8, "&HFFFFFF&", 0xC8)
    rect(a, x0, y, x0 + (x1 - x0) * math.min(1, (now - upnext.t0) / UPNEXT_SECS), y + 8, ACCENT, 0)
    text(a, 160, 630, 7, 30, DIM, string.format("Starting in %d s", left))
    text(a, 160, 760, 7, 28, DIM, "A  play now        B  back to the menu")
    FADE = 1
end
local CONFIRM_IN = 0.16

local function draw_confirm(a, now)
    FADE = ease((now - confirm.t0) / CONFIRM_IN)
    local bw, bh = 760, 300
    local x0, y0 = (W - bw) / 2, (H - bh) / 2 - 60
    rect(a, 0, 0, W, H, "&H000000&", 0x70)
    rect(a, x0, y0, x0 + bw, y0 + bh, "&H181412&", 0x08)
    text(a, W / 2, y0 + 56, 8, 44, TEXT, "Stop watching?", true)
    text(a, W / 2, y0 + 118, 8, 30, DIM, title)
    local labels = { "Keep watching", "Exit" }
    for i, l in ipairs(labels) do
        local bx = x0 + 60 + (i - 1) * 340
        local on = confirm.sel == i
        if on then rect(a, bx, y0 + 190, bx + 300, y0 + 260, "&HFFFFFF&", 0x00) end
        text(a, bx + 150, y0 + 225, 5, 32, on and "&H12100E&" or TEXT, l, on)
    end
    FADE = 1
end

local function draw_menu(a, m, now)
    local f, dx
    if m.closed_at then
        local k = ease((now - m.closed_at) / MENU_OUT)
        f, dx = 1 - k, k * MENU_W
    else
        local k = m.instant and 1 or ease((now - m.t0) / MENU_IN)
        f, dx = k, (1 - k) * MENU_W
    end
    if f <= 0.01 then return end
    FADE = f
    local top, x = 180, W - MENU_W + dx
    rect(a, x, 0, W + dx, 780, "&H181412&", 0x10)
    text(a, x + 60, top - 90, 7, 40, TEXT, m.kind == "sub" and "Subtitles" or "Audio", true)
    -- the highlight glides between rows
    local k = ease((now - m.sel_t) / 0.12)
    local hy = m.from_y + (m.sel - m.scroll - 1 - m.from_y) * k
    rect(a, x + 40, top + hy * ROW_H - 8, x + MENU_W - 40, top + hy * ROW_H + 56, "&HFFFFFF&", 0xD8)
    for row = 1, math.min(ROWS, #m.items - m.scroll) do
        local i = m.scroll + row
        local it = m.items[i]
        local yy = top + (row - 1) * ROW_H
        text(a, x + 70, yy, 7, 34, i == m.sel and TEXT or DIM, (it.current and "●  " or "    ") .. it.label, i == m.sel)
    end
    if m.scroll > 0 then text(a, x + MENU_W / 2, top - 30, 5, 26, DIM, "▲") end
    if m.scroll + ROWS < #m.items then text(a, x + MENU_W / 2, top + ROWS * ROW_H, 5, 26, DIM, "▼") end
    FADE = 1
end

render = function()
    local now = mp.get_time()
    local paused = mp.get_property_native("pause")
    local want = (menu or confirm or upnext or paused or now < show_until) and true or false
    if want ~= panel.on then
        panel.on, panel.t = want, now
        animate(want and PANEL_IN or PANEL_OUT)
    end
    if closing and now - closing.closed_at > MENU_OUT then closing = nil end
    local pf = want and ease((now - panel.t) / PANEL_IN) or (1 - ease((now - panel.t) / PANEL_OUT))
    if pf <= 0.01 and not closing then
        if ov.data ~= "" then
            ov.data = ""
            ov:update()
        end
        return
    end
    local a = assdraw.ass_new()
    if upnext then
        draw_upnext(a, now)
        ov.data = a.text
        ov:update()
        return
    end
    FADE = pf
    local pos = mp.get_property_number("time-pos", 0)
    local dur = mp.get_property_number("duration", 0)
    local cache = mp.get_property_number("demuxer-cache-time", pos)
    if tc.on then
        cache = tc.offset + cache
        pos = tc.pending or (tc.offset + pos)
        dur = tc.duration > 0 and tc.duration or 0
    end

    -- bottom panel
    rect(a, 0, 780, W, H, "&H000000&", 0x40)
    text(a, 96, 820, 7, 46, TEXT, title, true)
    local x0, x1, y = 96, W - 96, 930
    rect(a, x0, y, x1, y + 8, "&HFFFFFF&", 0xC8)
    if dur > 0 then
        local px = function(t) return x0 + (x1 - x0) * math.max(0, math.min(1, t / dur)) end
        rect(a, x0, y, px(cache), y + 8, "&HFFFFFF&", 0x90)
        rect(a, x0, y - 2, px(pos), y + 10, ACCENT, 0)
    end
    text(a, x0, 960, 7, 34, TEXT, fmt(pos))
    text(a, x1, 960, 9, 34, DIM, (dur > pos) and ("-" .. fmt(dur - pos)) or "")
    if paused then
        text(a, W / 2, 960, 8, 34, TEXT, "Paused", true)
    end
    if tv then
        text(a, x1, 820, 9, 30, DIM, string.format("Channel %d of %d", tv.index, #tv.channels))
        if tv.meta and tv.meta ~= "" then text(a, x0, 880, 7, 30, DIM, tv.meta) end
    end
    if sleep_at then
        text(a, W / 2, 1000, 5, 26, ACCENT, sleep_label())
    end
    text(a, W / 2, 1040, 5, 26, DIM, tv
        and "A  Pause      ↑ ↓  Channel      Menu  Sleep timer      X  Subtitles      Y  Audio      B  Back"
        or "A  Pause      ← →  10 s      LB RB  30 s      LT RT  5 min      Menu  Sleep      X  Subtitles      Y  Audio      B  Back")

    FADE = 1

    -- track menus (right side)
    if closing then draw_menu(a, closing, now) end
    if menu then draw_menu(a, menu, now) end
    if confirm then draw_confirm(a, now) end
    ov.data = a.text
    ov:update()
    -- Debug (HUB_OSD_DUMP=file): save the drawing so it can be rendered offline with ffmpeg/libass.
    local dump = os.getenv("HUB_OSD_DUMP")
    if dump then
        local f = io.open(dump, "w")
        if f then f:write(a.text) f:close() end
    end
end

local function poke(seconds)
    show_until = mp.get_time() + (seconds or 4)
    render()
end

mp.add_periodic_timer(0.25, function()
    -- A drawing error must not stop the script (it also handles every button).
    local ok, err = pcall(render)
    if not ok then mp.msg.error("render: " .. tostring(err)) end
end)

-- ---------- loading: live torrent status, automatic backup sources ----------
-- Add-on seeder counts are often stale (a "398 seeders" pack can have 1 real peer). While the
-- first frame hasn't come: show peers/speed from stremio-server; after 30 s (15 s with no peers)
-- switch to the next backup source at the same start time; when none is left, go back to
-- Rust-HUB with a message (/tmp/hub-play-error).
local backups = request.backups or {}
local src = { url = request.url or "", idx = 0, t0 = mp.get_time(), started = false }
local SLOW_AFTER, NO_PEERS_AFTER = 30, 15

-- Only plain web links are handed to mpv (sources and subtitles come from add-ons).
local function web_url(u)
    return type(u) == "string" and (u:sub(1, 7) == "http://" or u:sub(1, 8) == "https://")
        and not u:find("[%s]")
end

-- Torrent status: stremio-server (http://h:11470/<hash>/<idx>) or hub-server's built-in engine
-- (http://h:7070/engine/<hash>/<idx>?sig=...). Both answer <file>/stats.json.
local function stats_url(u)
    u = u or ""
    if u:find("/api/", 1, true) then return nil end -- transcoder link
    local base, query = u:match("^(https?://.-/%x+/%d+)(%??[^/]*)$")
    return base and (base .. "/stats.json" .. query) or nil
end

local function loading_text()
    local s = "Loading " .. title .. "…"
    if src.peers then
        s = s .. string.format("\n%d peer%s · %.1f MB/s", src.peers, src.peers == 1 and "" or "s",
            (src.speed or 0) / 1e6)
    end
    if src.idx > 0 then
        s = s .. string.format("\nTrying source %d of %d", src.idx + 1, #backups + 1)
    end
    return s
end

local function fail(msg)
    local f = io.open("/tmp/hub-play-error", "w")
    if f then
        f:write(msg)
        f:close()
    end
    mp.command("quit")
end

local function next_source()
    if src.idx >= #backups then
        local why = src.peers and string.format(" (%d peer%s)", src.peers, src.peers == 1 and "" or "s") or ""
        fail("Couldn't start: sources too slow" .. why .. ". Try another source.")
        return
    end
    src.idx = src.idx + 1
    src.url = backups[src.idx].url
    if not web_url(src.url) then
        next_source()
        return
    end
    src.t0, src.peers, src.speed = mp.get_time(), nil, nil
    mp.set_property("osd-msg1", loading_text())
    local start = tonumber(request.start) or 0
    local cmd = { "loadfile", src.url, "replace" }
    if start > 0 then table.insert(cmd, string.format("start=%.1f", start)) end
    mp.command_native(cmd)
end

mp.set_property("osd-msg1", loading_text())
local watchdog
if not tc.on then
    watchdog = mp.add_periodic_timer(2, function()
        if src.started then return end
        local su = stats_url(src.url)
        if su then
            mp.command_native_async({
                name = "subprocess", playback_only = false, capture_stdout = true,
                args = { "curl", "-s", "-m", "2", su },
            }, function(ok, r)
                if ok and r and r.status == 0 and not src.started then
                    local d = utils.parse_json(r.stdout or "")
                    if d then
                        src.peers, src.speed = tonumber(d.peers), tonumber(d.downloadSpeed)
                        mp.set_property("osd-msg1", loading_text())
                    end
                end
            end)
        end
        local waited = mp.get_time() - src.t0
        if waited > SLOW_AFTER or (waited > NO_PEERS_AFTER and src.peers == 0) then next_source() end
    end)
end

mp.register_event("playback-restart", function()
    mp.set_property("osd-msg1", "")
    if not src.started then
        src.started = true
        if watchdog then watchdog:kill() end
    end
end)

-- ---------- subtitles from the play request ----------
local function audio_is_portuguese()
    for _, t in ipairs(mp.get_property_native("track-list") or {}) do
        if t.type == "audio" and t.selected then
            local l = (t.lang or ""):lower()
            return l == "por" or l == "pt" or l == "pob" or l == "pt-br"
        end
    end
    return false
end

mp.register_event("file-loaded", function()
    for _, s in ipairs(request.subs or {}) do
        if web_url(s.url) then
            mp.commandv("sub-add", s.url, "auto", lang_name(s.lang), s.lang or "")
        end
    end
    if tc.on then
        -- Subtitle files are timed from the movie start; this stream starts at `offset`.
        mp.set_property_number("sub-delay", -tc.offset)
    end
    if tc.keep_sub then
        -- Reopened after a seek: same subtitle language and audio track as before.
        local want = tc.keep_sub
        mp.set_property("sid", "no")
        if want ~= "no" then
            for _, t in ipairs(mp.get_property_native("track-list") or {}) do
                if t.type == "sub" and (t.lang or "") == want then
                    mp.set_property_number("sid", t.id)
                    break
                end
            end
        end
        if tc.keep_aid then mp.set_property("aid", tostring(tc.keep_aid)) end
    elseif mp.get_property("sid") == "no" and not audio_is_portuguese() and sub_pref ~= "off" then
        -- Auto-select the preferred subtitles (Settings → Subtitles; Portuguese not when the
        -- audio is already Portuguese).
        local done = false
        local wants = sub_pref == "eng" and { "eng", "en" } or { "pob", "por", "pt" }
        for _, want in ipairs(wants) do
            for _, t in ipairs(mp.get_property_native("track-list") or {}) do
                if not done and t.type == "sub" and (t.lang or ""):lower() == want then
                    mp.set_property_number("sid", t.id)
                    done = true
                end
            end
        end
    end
    poke(4)
    -- Debug: HUB_OSD_TEST=sub|audio opens that menu (for offline renders).
    local t = os.getenv("HUB_OSD_TEST")
    if t == "sub" or t == "audio" then open_menu(t) end
end)

-- ---------- progress reports (Continue watching / Resume on hub-server) ----------
local function movie_pos()
    local p = mp.get_property_number("time-pos")
    if not p then return nil end
    return tc.on and (tc.offset + p) or p
end

local function movie_dur()
    if tc.on then return tc.duration end
    return mp.get_property_number("duration", 0)
end

local function report(position, sync)
    local server, p = request.server, request.progress
    if not server or server == "" or not p or not position then return end
    p.position = position
    p.duration = movie_dur()
    local cmd = {
        name = "subprocess", playback_only = false, capture_stdout = true,
        args = { "curl", "-s", "-m", sync and "2" or "5", "-X", "POST", server .. "/api/progress",
                 "-H", "x-hub-key: " .. server_key,
                 "-H", "content-type: application/json", "-d", utils.format_json(p) },
    }
    if sync then mp.command_native(cmd) else mp.command_native_async(cmd, function() end) end
end

mp.add_periodic_timer(15, function()
    if not mp.get_property_native("pause") and not tc.pending then report(movie_pos()) end
end)
mp.observe_property("pause", "bool", function(_, paused)
    if paused then report(movie_pos()) end
end)
-- Up next: countdown on black after the last frame; A / timeout = play it (Rust-HUB reads
-- /tmp/hub-next when it comes back), B = back to the menu.
local function start_upnext(kind)
    local function go()
        local f = io.open("/tmp/hub-next", "w")
        if f then
            f:write(kind or "1")
            f:close()
        end
        mp.command("quit")
    end
    upnext = { t0 = mp.get_time() }
    for _, k in ipairs({ "left", "right", "ok", "b", "x", "y" }) do
        mp.remove_key_binding("hub-confirm-" .. k)
    end
    confirm = nil
    mp.add_forced_key_binding("GAMEPAD_ACTION_DOWN", "hub-next-ok", go)
    mp.add_forced_key_binding("GAMEPAD_ACTION_RIGHT", "hub-next-b", function() mp.command("quit") end)
    mp.add_periodic_timer(0.25, function()
        if mp.get_time() - upnext.t0 >= UPNEXT_SECS then go() else render() end
    end)
    animate(0.3)
end

-- The phone added a video to the queue while this one plays.
mp.register_script_message("hub-queued", function(title, n)
    local count = tonumber(n) or 1
    mp.osd_message(string.format("Added to the queue: %s   ·   %d in the queue", title or "YouTube video", count), 5)
end)

-- mpv runs with --idle=yes (so a failed source doesn't end the player): quit ourselves.
mp.register_event("end-file", function(e)
    if e.reason == "eof" then
        report(movie_dur(), true)
        if request.next and request.next.label then
            start_upnext()
            return
        end
        -- YouTube queue from the phone remote (hub-remote mirrors it here).
        local q = sleep_eof and {} or read_queue()
        if q[1] then
            local more = #q - 1
            request.next = { label = q[1].title or "YouTube video",
                title = more > 0 and string.format("From the queue · %d more after this", more) or "From the queue" }
            start_upnext("queue")
            return
        end
        mp.command("quit")
    elseif e.reason == "error" then
        if not src.started and not tc.on then
            next_source()
        elseif src.started then
            report(movie_pos(), true)
            fail("Playback stopped: the stream was lost.")
        else
            fail("Couldn't start the stream.")
        end
    end
end)
mp.register_event("shutdown", function()
    report(movie_pos(), true)
end)

-- "Resuming at 23:10" once, on the first start.
local resumed_msg = (tonumber(request.start) or 0) > 0
mp.register_event("playback-restart", function()
    if resumed_msg then
        resumed_msg = false
        mp.osd_message("Resuming at " .. fmt(tonumber(request.start)) .. "   ·   LT: back 5 min", 4)
    end
end)

-- ---------- track menus ----------
local function close_menu(instant)
    if menu and not instant then
        menu.closed_at = mp.get_time()
        closing = menu
        animate(MENU_OUT)
    end
    menu = nil
    for _, k in ipairs({ "up", "down", "ok", "back", "back2", "x", "y" }) do
        mp.remove_key_binding("hub-menu-" .. k)
    end
    poke(2)
end

open_menu = function(kind, instant)
    local items = {}
    if kind == "sub" then
        table.insert(items, { id = "no", label = "Off", current = mp.get_property("sid") == "no" })
    end
    for _, t in ipairs(mp.get_property_native("track-list") or {}) do
        if t.type == kind then
            local label = lang_name(t.lang, t.title)
            if not t.external and t.title and t.title ~= "" and t.title ~= label then
                label = label .. " · " .. t.title
            end
            table.insert(items, { id = t.id, label = label, current = t.selected })
        end
    end
    if #items == 0 then
        mp.osd_message(kind == "sub" and "No subtitles" or "No other audio", 2)
        return
    end
    local sel = 1
    for i, it in ipairs(items) do
        if it.current then sel = i end
    end
    local scroll = math.max(0, math.min(sel - 1, #items - ROWS))
    menu = { kind = kind, items = items, sel = sel, scroll = scroll, t0 = mp.get_time(),
             instant = instant, sel_t = 0, from_y = sel - scroll - 1 }
    if not instant then animate(MENU_IN) end
    local function move(d)
        local m = menu
        local k = ease((mp.get_time() - m.sel_t) / 0.12)
        local drawn = m.from_y + (m.sel - m.scroll - 1 - m.from_y) * k
        local new = math.max(1, math.min(#m.items, m.sel + d))
        if new == m.sel then return end
        m.sel = new
        local sc = m.scroll
        if new > sc + ROWS then sc = new - ROWS end
        if new <= sc then sc = new - 1 end
        m.from_y = drawn - (sc - m.scroll) -- keep the glide continuous when the list scrolls
        m.scroll = sc
        m.sel_t = mp.get_time()
        animate(0.12)
    end
    local function pick()
        local it = menu.items[menu.sel]
        mp.set_property(kind == "sub" and "sid" or "aid", tostring(it.id))
        close_menu()
    end
    mp.add_forced_key_binding("GAMEPAD_DPAD_UP", "hub-menu-up", function() move(-1) end, { repeatable = true })
    mp.add_forced_key_binding("GAMEPAD_DPAD_DOWN", "hub-menu-down", function() move(1) end, { repeatable = true })
    mp.add_forced_key_binding("GAMEPAD_ACTION_DOWN", "hub-menu-ok", pick)
    mp.add_forced_key_binding("GAMEPAD_ACTION_RIGHT", "hub-menu-back", function() close_menu() end)
    mp.add_forced_key_binding("GAMEPAD_MENU", "hub-menu-back2", function() close_menu() end)
    -- X / Y toggle their menu closed (or switch to the other one)
    mp.add_forced_key_binding("GAMEPAD_ACTION_LEFT", "hub-menu-x", function()
        local k = menu.kind
        close_menu(k ~= "sub")
        if k ~= "sub" then open_menu("sub", true) end
    end)
    mp.add_forced_key_binding("GAMEPAD_ACTION_UP", "hub-menu-y", function()
        local k = menu.kind
        close_menu(k ~= "audio")
        if k ~= "audio" then open_menu("audio", true) end
    end)
    render()
end

-- ---------- controller actions (input.conf: script-binding hub/<name>) ----------
local function current_sub_lang()
    for _, t in ipairs(mp.get_property_native("track-list") or {}) do
        if t.type == "sub" and t.selected then return t.lang or "" end
    end
    return "no"
end

local function reopen()
    tc.timer = nil
    local target = tc.pending
    if not target then return end
    tc.keep_sub = current_sub_lang()
    tc.keep_aid = mp.get_property("aid")
    tc.offset = target
    tc.pending = nil
    mp.set_property("osd-msg1", "Seeking…")
    mp.commandv("loadfile", string.format("%s&s=%s&t=%.1f", tc.base, tc.session, target), "replace")
end

local function seek(n)
    if tv then
        mp.osd_message("Live TV", 1)
        return
    end
    if tc.on then
        -- Collect presses for 0.6 s, then reopen the stream once at the final time.
        local now = tc.pending or (tc.offset + mp.get_property_number("time-pos", 0))
        local max = tc.duration > 10 and (tc.duration - 10) or math.huge
        tc.pending = math.max(0, math.min(max, now + n))
        if tc.timer then tc.timer:kill() end
        tc.timer = mp.add_timeout(0.6, reopen)
        poke()
        return
    end
    mp.commandv("seek", tostring(n), "relative")
    poke()
end

mp.add_key_binding(nil, "pause", function()
    mp.set_property_native("pause", not mp.get_property_native("pause"))
    poke()
end)
mp.add_key_binding(nil, "back10", function() seek(-10) end, { repeatable = true })
mp.add_key_binding(nil, "fwd10", function() seek(10) end, { repeatable = true })
mp.add_key_binding(nil, "back30", function() seek(-30) end)
mp.add_key_binding(nil, "fwd30", function() seek(30) end)
mp.add_key_binding(nil, "back300", function() seek(-300) end)
mp.add_key_binding(nil, "fwd300", function() seek(300) end)
mp.add_key_binding(nil, "show", function() poke() end)

-- Phone remote: seek to a position (seconds), through the same path as the buttons.
mp.register_script_message("hub-seek-to", function(t)
    local target = tonumber(t)
    if not target then return end
    seek(target - movie_pos())
end)

-- Phone remote "Now playing": real position (transcoded streams count from their offset).
-- Plain finite numbers only (JSON has no NaN / infinity: format_json returns nil on them).
local function num(x)
    x = tonumber(x)
    if not x or x ~= x or x == math.huge or x == -math.huge then return 0 end
    return x
end
mp.add_periodic_timer(1, function()
    -- Never let this kill the script (every button goes through it): errors are just skipped.
    pcall(function()
        local json = utils.format_json({
            title = tostring(title or ""),
            pos = num(movie_pos()),
            dur = num(movie_dur()),
            paused = mp.get_property_native("pause") == true,
            live = tv ~= nil,
        })
        if not json then return end
        local f = io.open("/tmp/hub-now.json.tmp", "w")
        if not f then return end
        f:write(json)
        f:close()
        os.rename("/tmp/hub-now.json.tmp", "/tmp/hub-now.json")
    end)
end)
mp.register_event("shutdown", function() os.remove("/tmp/hub-now.json") end)

-- Live TV: change channel. Asks hub-server for a fresh link and loads it in place.
local zap_seq = 0
local function zap(step)
    local n = #tv.channels
    tv.index = ((tv.index - 1 + step) % n) + 1
    local ch = tv.channels[tv.index]
    tv.meta = ch.meta
    title = ch.name or "TV"
    zap_seq = zap_seq + 1
    local my = zap_seq
    poke(6)
    local f = io.open("/tmp/hub-tv-index", "w")
    if f then f:write(tostring(tv.index - 1)) f:close() end
    mp.command_native_async({
        name = "subprocess", playback_only = false, capture_stdout = true,
        args = { "curl", "-s", "-m", "30", "-H", "x-hub-key: " .. server_key,
                 (request.server or "") .. "/api/tv/play/" .. ch.id },
    }, function(_, res)
        if my ~= zap_seq then return end   -- pressed again meanwhile
        local p = res and res.stdout and utils.parse_json(res.stdout) or nil
        local web = function(u) return type(u) == "string" and u:match("^https?://") and not u:match("%s") end
        if not p or type(p.url) ~= "string" then
            mp.osd_message("Can't open " .. (ch.name or "this channel") .. " right now", 3)
            return
        end
        local url = p.url
        if p.transcode and type(url) == "string" and url:sub(1, 1) == "/" then
            -- hub-server joins a live's video + audio; same session id = the previous one stops.
            url = (request.server or "") .. url .. "&s=" .. (request.session or "tv") .. "&t=0.0"
        end
        if not web(url) then
            mp.osd_message("Can't open " .. (ch.name or "this channel") .. " right now", 3)
            return
        end
        mp.set_property_native("options/audio-files", web(p.audio) and { p.audio } or {})
        mp.set_property("force-media-title", ch.name or "TV")
        mp.commandv("loadfile", url, "replace")
    end)
end
mp.add_key_binding(nil, "up", function() if tv and not menu and not confirm then zap(-1) else poke() end end)
mp.add_key_binding(nil, "down", function() if tv and not menu and not confirm then zap(1) else poke() end end)

-- Menu button: sleep timer Off -> 30 -> 60 -> 90 min -> end of this video (not for live TV).
local sleep_timer = nil
mp.add_key_binding(nil, "sleep", function()
    local steps = { 30, 60, 90 }
    local cur = sleep_at and math.floor((sleep_at - mp.get_time()) / 60 + 0.5) or nil
    local nxt
    if sleep_eof then nxt = nil
    elseif not sleep_at then nxt = 30
    elseif cur and cur < 45 then nxt = 60
    elseif cur and cur < 75 then nxt = 90
    else nxt = (not tv and (mp.get_property_number("duration", 0) or 0) > 0) and "eof" or nil end
    if sleep_timer then sleep_timer:kill() sleep_timer = nil end
    sleep_at, sleep_eof = nil, false
    if nxt == "eof" then
        sleep_eof = true
        request.next = nil            -- no Up next / queue after this one
        mp.osd_message("Sleep: at the end of this video", 3)
    elseif nxt then
        sleep_at = mp.get_time() + nxt * 60
        sleep_timer = mp.add_timeout(nxt * 60, function()
            report(movie_pos(), true)
            mp.command("quit")
        end)
        mp.osd_message(string.format("Sleep in %d min", nxt), 3)
    else
        mp.osd_message("Sleep timer off", 2)
    end
    poke(4)
end)
mp.add_key_binding(nil, "sub", function() open_menu("sub") end)

-- B: ask before leaving. Inside the box: Left/Right choose, A confirms, B again = Exit.
local function close_confirm()
    confirm = nil
    for _, k in ipairs({ "left", "right", "ok", "b", "x", "y" }) do
        mp.remove_key_binding("hub-confirm-" .. k)
    end
    poke(2)
end

mp.add_key_binding(nil, "stop", function()
    if menu or confirm then return end
    confirm = { sel = 1, t0 = mp.get_time() }
    animate(CONFIRM_IN)
    local function choose(i)
        confirm.sel = i
        render()
    end
    local function exit()
        mp.command("quit")
    end
    mp.add_forced_key_binding("GAMEPAD_DPAD_LEFT", "hub-confirm-left", function() choose(1) end)
    mp.add_forced_key_binding("GAMEPAD_DPAD_RIGHT", "hub-confirm-right", function() choose(2) end)
    mp.add_forced_key_binding("GAMEPAD_ACTION_DOWN", "hub-confirm-ok", function()
        if confirm.sel == 2 then exit() else close_confirm() end
    end)
    mp.add_forced_key_binding("GAMEPAD_ACTION_RIGHT", "hub-confirm-b", exit)
    -- X / Y would open a menu under the box: swallow them
    mp.add_forced_key_binding("GAMEPAD_ACTION_LEFT", "hub-confirm-x", function() end)
    mp.add_forced_key_binding("GAMEPAD_ACTION_UP", "hub-confirm-y", function() end)
    render()
end)
mp.add_key_binding(nil, "audio", function() open_menu("audio") end)
