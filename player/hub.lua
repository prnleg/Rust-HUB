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

-- Theme (ASS colours are &HBBGGRR&)
local TEXT = "&HF5F3F2&"
local DIM = "&HB0A7A3&"
local ACCENT = "&HFF8D4C&"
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

local function rect(a, x0, y0, x1, y1, color, alpha)
    a:new_event()
    a:pos(0, 0)
    a:append(string.format("{\\an7\\bord0\\shad0\\1c%s\\1a&H%02X&}", color, alpha))
    a:draw_start()
    a:rect_cw(x0, y0, x1, y1)
    a:draw_stop()
end

local function text(a, x, y, align, size, color, s, bold)
    a:new_event()
    a:pos(x, y)
    a:append(string.format("{\\an%d\\fn%s\\fs%d\\b%d\\bord0\\shad0\\1c%s}", align, FONT, size, bold and 1 or 0, color))
    a:append(clean(s))
end

local function render()
    local paused = mp.get_property_native("pause")
    if not (menu or paused or mp.get_time() < show_until) then
        if ov.data ~= "" then
            ov.data = ""
            ov:update()
        end
        return
    end
    local a = assdraw.ass_new()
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
    text(a, W / 2, 1040, 5, 26, DIM,
        "A  Pause      ← →  10 s      LB RB  30 s      LT RT  5 min      X  Subtitles      Y  Audio      B  Back")

    -- track menu (right side)
    if menu then
        local n = #menu.items
        local top = 180
        rect(a, W - 620, 0, W, 780, "&H181412&", 0x10)
        text(a, W - 560, top - 90, 7, 40, TEXT, menu.kind == "sub" and "Subtitles" or "Audio", true)
        for i, it in ipairs(menu.items) do
            local yy = top + (i - 1) * 72
            if i == menu.sel then
                rect(a, W - 580, yy - 8, W - 40, yy + 56, "&HFFFFFF&", 0xD8)
            end
            text(a, W - 550, yy, 7, 34, i == menu.sel and TEXT or DIM, (it.current and "●  " or "    ") .. it.label, i == menu.sel)
            if i >= 8 and n > 8 then break end
        end
    end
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

mp.add_periodic_timer(0.25, render)

-- ---------- loading message ----------
mp.set_property("osd-msg1", "Loading " .. title .. "…")
mp.register_event("playback-restart", function()
    mp.set_property("osd-msg1", "")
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
        if s.url and s.url ~= "" then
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
    elseif mp.get_property("sid") == "no" and not audio_is_portuguese() then
        -- Auto-select pt-BR / pt (only when the audio isn't Portuguese).
        local done = false
        for _, want in ipairs({ "pob", "por", "pt" }) do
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
mp.register_event("end-file", function(e)
    if e.reason == "eof" then report(movie_dur(), true) end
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
local function close_menu()
    menu = nil
    for _, k in ipairs({ "up", "down", "ok", "back", "back2", "x", "y" }) do
        mp.remove_key_binding("hub-menu-" .. k)
    end
    poke(2)
end

open_menu = function(kind)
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
    menu = { kind = kind, items = items, sel = sel }
    local function move(d)
        menu.sel = math.max(1, math.min(#menu.items, menu.sel + d))
        render()
    end
    local function pick()
        local it = menu.items[menu.sel]
        mp.set_property(kind == "sub" and "sid" or "aid", tostring(it.id))
        close_menu()
    end
    mp.add_forced_key_binding("GAMEPAD_DPAD_UP", "hub-menu-up", function() move(-1) end, { repeatable = true })
    mp.add_forced_key_binding("GAMEPAD_DPAD_DOWN", "hub-menu-down", function() move(1) end, { repeatable = true })
    mp.add_forced_key_binding("GAMEPAD_ACTION_DOWN", "hub-menu-ok", pick)
    mp.add_forced_key_binding("GAMEPAD_ACTION_RIGHT", "hub-menu-back", close_menu)
    mp.add_forced_key_binding("GAMEPAD_MENU", "hub-menu-back2", close_menu)
    -- X / Y toggle their menu closed (or switch to the other one)
    mp.add_forced_key_binding("GAMEPAD_ACTION_LEFT", "hub-menu-x", function()
        local k = menu.kind
        close_menu()
        if k ~= "sub" then open_menu("sub") end
    end)
    mp.add_forced_key_binding("GAMEPAD_ACTION_UP", "hub-menu-y", function()
        local k = menu.kind
        close_menu()
        if k ~= "audio" then open_menu("audio") end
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
mp.add_key_binding(nil, "sub", function() open_menu("sub") end)
mp.add_key_binding(nil, "audio", function() open_menu("audio") end)
