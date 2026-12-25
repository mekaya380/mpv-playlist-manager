-- Set to false to only open mpv-playlist-manager toggle manually via hotkey / ModernZ button
local AUTO_OPEN = true

local IS_WINDOWS = mp.get_property("platform") == "windows"
local SOCKET_PATH = IS_WINDOWS and [[\\.\pipe\mpv-launcher]] or "/tmp/mpv-launcher.sock"
local PLAYLIST_MANAGER_BIN = os.getenv("MPV_PLAYLIST_MANAGER_BIN") or (function()
    if IS_WINDOWS then
        return "mpv-playlist-manager.exe"
    end

    local home = os.getenv("HOME")
    local candidates = {
        "/usr/local/bin/mpv-playlist-manager",
        "/opt/homebrew/bin/mpv-playlist-manager",
    }

    if home then
        table.insert(candidates, 2, home .. "/.local/bin/mpv-playlist-manager")
    end

    for _, candidate in ipairs(candidates) do
        local f = io.open(candidate, "r")
        if f then
            f:close()
            return candidate
        end
    end
    return "mpv-playlist-manager"
end)()


local IS_FLATPAK = (not IS_WINDOWS) and (function()
    local f = io.open("/.flatpak-info", "r")
    if f then
        f:close()
        return true
    end
    return false
end)()

local function manager_args(...)
    if IS_FLATPAK then
        return { "flatpak-spawn", "--host", PLAYLIST_MANAGER_BIN, ... }
    end
    return { PLAYLIST_MANAGER_BIN, ... }
end

local function run_manager_async(...)
    mp.command_native_async({
        name = "subprocess",
        args = manager_args(...),
        playback_only = false,
    }, function() end)
end

local utils = require("mp.utils")
local is_primary_mpv = ((mp.get_property("input-ipc-server") or "") == SOCKET_PATH)

local function sleep_ms(ms)
    if IS_WINDOWS then
        mp.command_native({
            name = "subprocess",
            args = { "powershell", "-NoProfile", "-Command", "Start-Sleep -Milliseconds " .. ms },
            playback_only = false,
        })
    else
        os.execute(string.format("sleep %.3f", ms / 1000))
    end
end

-- Reuse an existing managed mpv session for files opened externally.
mp.add_hook("on_load", 50, function()
    if is_primary_mpv then
        return
    end

    local cwd = mp.get_property("working-directory") or ""
    local function resolve_path(p)
        if not p or p == "" then
            return ""
        end
        local is_windows_absolute = p:match("^%a:[/\\]") or p:match("^\\\\")
        if not p:match("://") and not p:match("^/") and not is_windows_absolute then
            return utils.join_path(cwd, p)
        end
        return p
    end

    local files = {}
    local pl = mp.get_property_native("playlist") or {}
    if #pl > 0 then
        for _, entry in ipairs(pl) do
            local resolved = resolve_path(entry.filename)
            if resolved ~= "" then
                table.insert(files, resolved)
            end
        end
    else
        local single = resolve_path(mp.get_property("stream-open-filename") or "")
        if single ~= "" then
            table.insert(files, single)
        end
    end

    -- Atomic lockfile election so simultaneous Windows Explorer spawns don't race
    local tmp_dir = os.getenv("TEMP") or os.getenv("TMP") or "/tmp"
    local lock_path = utils.join_path(tmp_dir, "mpv-launcher-election.lock")
    local lock_file = io.open(lock_path, "wx")

    if not lock_file then
        -- Another mpv instance won the election: wait for it to bind the IPC pipe, then forward & quit
        if #files > 0 then
            for _ = 1, 20 do
                local res = mp.command_native({
                    name = "subprocess",
                    args = manager_args("--forward-file", unpack(files)),
                    playback_only = false,
                })
                if res and res.status == 0 then
                    mp.command("quit")
                    return
                end
                sleep_ms(80)
            end
        end
    end

    -- We won the election (or no other mpv is active): become the single primary mpv instance
    mp.set_property("input-ipc-server", SOCKET_PATH)
    is_primary_mpv = true

    if lock_file then
        lock_file:close()
        mp.add_timeout(2.0, function()
            os.remove(lock_path)
        end)
    end
end)


-- Auto-open a fresh mpv-playlist-manager synced to this mpv session (when AUTO_OPEN = true)
if AUTO_OPEN then
    local launched = false
    mp.register_event("start-file", function()
        if launched then
            return
        end
        launched = true
        mp.add_timeout(0.35, function()
            run_manager_async("--from-mpv")
        end)
    end)
end

-- Manual toggle (via input.conf hotkey or ModernZ button): `script-message toggle-playlist-manager`
mp.register_script_message("toggle-playlist-manager", function()
    run_manager_async("--toggle")
end)

-- Cycle all three loop states: `script-message cycle-loop-3state`
mp.register_script_message("cycle-loop-3state", function()
    local loop_file = mp.get_property("loop-file") or "no"
    local loop_list = mp.get_property("loop-playlist") or "no"

    if loop_file == "inf" or loop_file == "yes" then
        mp.set_property("loop-file", "no")
        mp.set_property("loop-playlist", "inf")
        mp.osd_message("Loop: Playlist")
    elseif loop_list == "inf" or loop_list == "yes" then
        mp.set_property("loop-file", "no")
        mp.set_property("loop-playlist", "no")
        mp.osd_message("Loop: Off")
    else
        mp.set_property("loop-file", "inf")
        mp.set_property("loop-playlist", "no")
        mp.osd_message("Loop: Current File")
    end
end)

-- State variables for non-destructive shuffle:
-- Instead of reordering mpv's playlist, we keep a "bag" of unplayed 0-based indices
-- and a stack of previously played indices so "Previous" walks back accurately.
local shuffle_state = false
local shuffle_bag = {}
local shuffle_history = {}
local last_count = -1

-- Seed Lua's PRNG once at script load so each mpv session gets a different order
math.randomseed(os.time())

-- Builds a randomized list of all playlist indices (0 .. count-1),
-- skipping `exclude_pos` (usually the currently playing track) so it won't repeat immediately.
local function rebuild_shuffle_bag(exclude_pos)
    shuffle_bag = {}
    local count = mp.get_property_number("playlist-count", 0)
    last_count = count
    -- 1. Fill the bag with every valid 0-based index except the current track
    for i = 0, count - 1 do
        if i ~= exclude_pos then
            table.insert(shuffle_bag, i)
        end
    end

    -- 2. Fisher-Yates shuffle: walk backward and swap each item with a random earlier item.
    --    Guarantees every permutation is equally likely in O(n) time.
    for i = #shuffle_bag, 2, -1 do
        local j = math.random(i)
        shuffle_bag[i], shuffle_bag[j] = shuffle_bag[j], shuffle_bag[i]
    end
end



-- Draws and removes the next unplayed index from `shuffle_bag`.
-- Automatically deals a fresh bag if the playlist length changed or all tracks were played.
local function pop_next_shuffled()
    local count = mp.get_property_number("playlist-count", 0)
    local curr = mp.get_property_number("playlist-pos", -1)
    if count <= 1 then
        return curr
    end
    if count ~= last_count or #shuffle_bag == 0 then
        rebuild_shuffle_bag(curr)
    end
    return table.remove(shuffle_bag)
end

local function notify_launcher_shuffle(enabled)
    run_manager_async("--shuffle", enabled and "1" or "0")
end

-- Forward shuffle state changes to mpv-playlist-manager's control socket
mp.register_script_message("set-shuffle", function(state_str)
    local next_state = (tostring(state_str) == "1" or tostring(state_str) == "true")
    if next_state ~= shuffle_state then
        shuffle_state = next_state
        shuffle_history = {}
        if shuffle_state then
            rebuild_shuffle_bag(mp.get_property_number("playlist-pos", -1))
        else
            shuffle_bag = {}
        end
    end
    notify_launcher_shuffle(shuffle_state)
end)

-- Optional hotkey support in mpv's input.conf hotkey or ModernZ button: `script-message toggle-shuffle`
-- script-message toggle-shuffle                <--toggle shuffle
-- script-message toggle-shuffle-next           <--next button (mpv default >)
-- script-message toggle-shuffle-prev           <--preious button (mpv default <)
mp.register_script_message("toggle-shuffle", function()
    local next_state = not shuffle_state
    mp.commandv("script-message", "set-shuffle", next_state and "1" or "0")
    mp.osd_message(next_state and "Shuffle: On" or "Shuffle: Off")
end)

mp.register_script_message("shuffle-next", function()
    local count = mp.get_property_number("playlist-count", 0)
    local curr = mp.get_property_number("playlist-pos", -1)
    if not shuffle_state or count <= 1 then
        mp.command("playlist-next")
        return
    end
    if curr >= 0 then
        table.insert(shuffle_history, curr)
    end
    local next_idx = pop_next_shuffled()
    if next_idx and next_idx >= 0 then
        mp.set_property_number("playlist-pos", next_idx)
    end
end)

mp.register_script_message("shuffle-prev", function()
    local count = mp.get_property_number("playlist-count", 0)
    if not shuffle_state or count <= 1 or #shuffle_history == 0 then
        mp.command("playlist-prev")
        return
    end
    local prev_idx = table.remove(shuffle_history)
    if prev_idx and prev_idx >= 0 and prev_idx < count then
        mp.set_property_number("playlist-pos", prev_idx)
    end
end)

mp.register_event("end-file", function(ev)
    if not shuffle_state or ev.reason ~= "eof" then
        return
    end
    local loop_file = mp.get_property("loop-file") or "no"
    if loop_file == "inf" or loop_file == "yes" then
        return
    end
    local count = mp.get_property_number("playlist-count", 0)
    if count <= 1 then
        return
    end
    local loop_list = mp.get_property("loop-playlist") or "no"
    if #shuffle_bag == 0 and loop_list ~= "inf" and loop_list ~= "yes" then
        return
    end
    local curr = mp.get_property_number("playlist-pos", -1)
    if curr >= 0 then
        table.insert(shuffle_history, curr)
    end
    local next_idx = pop_next_shuffled()
    if next_idx and next_idx >= 0 then
        mp.add_timeout(0.01, function()
            mp.set_property_number("playlist-pos", next_idx)
        end)
    end
end)
