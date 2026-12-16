-- Set to false to only open mpv-playlist-manager manually via hotkey / ModernZ button
local AUTO_OPEN = true


local SOCKET_PATH = "/tmp/mpv-launcher.sock"
local CTL_SOCKET = "/tmp/mpv-playlist-manager-ctl.sock"
local LOCK_FILE = "/tmp/mpv-open.lock"
local PLAYLIST_MANAGER_BIN = "/usr/local/bin/mpv-playlist-manager"

local IS_FLATPAK = (function()
    local f = io.open("/.flatpak-info", "r")
    if f then
        f:close()
        return true
    end
    return false
end)()

local function host_args(...)
    if IS_FLATPAK then
        return { "flatpak-spawn", "--host", ... }
    end
    return { ... }
end

local utils = require("mp.utils")
local is_primary_mpv = ((mp.get_property("input-ipc-server") or "") == SOCKET_PATH)




-- Runs BEFORE playback starts:
-- 1. First mpv in a Nemo (or any File-Manager) launch closes any old session, writes LOCK_FILE, and claims SOCKET_PATH.
-- 2. Sibling mpv processes from multi-file selection see the fresh LOCK_FILE (< 0.7s old),
--    append their file to the primary mpv's SOCKET_PATH, and quit.
mp.add_hook("on_load", 50, function()
    if is_primary_mpv then
        return
    end

    local file = mp.get_property("stream-open-filename") or ""
    if file ~= "" and not file:match("://") and not file:match("^/") then
        file = utils.join_path(mp.get_property("working-directory") or "", file)
    end

    local py_script = [[
			import json, os, socket, subprocess, sys, time
			sock, ctl, lock, fpath, bin_path = sys.argv[1:6]
			try:
				if time.time() - os.stat(lock).st_mtime < 0.7:
					for _ in range(25):
						try:
							s = socket.socket(socket.AF_UNIX)
							s.settimeout(0.2)
							s.connect(sock)
							if fpath:
								s.sendall((json.dumps({"command": ["loadfile", fpath, "append-play"]}) + "\n").encode())
							s.close()
							sys.exit(0)
						except Exception:
							time.sleep(0.03)
					sys.exit(0)
			except FileNotFoundError:
				pass

			open(lock, "w").close()
			try:
				s = socket.socket(socket.AF_UNIX)
				s.settimeout(0.2)
				s.connect(sock)
				s.sendall(b'{"command":["quit"]}\n')
				s.close()
			except Exception:
				pass

			subprocess.run(["pkill", "-9", "-f", bin_path], stderr=subprocess.DEVNULL)
			for p in (sock, ctl):
				try:
					os.remove(p)
				except FileNotFoundError:
					pass
			sys.exit(1)
			]]

    local res = mp.command_native({
        name = "subprocess",
        args = host_args("python3", "-c", py_script, SOCKET_PATH, CTL_SOCKET, LOCK_FILE, file, PLAYLIST_MANAGER_BIN),
        capture_stdout = true,
        capture_stderr = true,
        playback_only = false,
    })

    if res and res.status == 0 then
        mp.command("quit")
        return
    end

    mp.set_property("input-ipc-server", SOCKET_PATH)
    is_primary_mpv = true
end)


local function run_python_host(py_code, arg1)
    local wrapper = "import sys, textwrap; exec(textwrap.dedent(sys.argv[1]))"
    mp.command_native_async({
        name = "subprocess",
        args = host_args("python3", "-c", wrapper, py_code, PLAYLIST_MANAGER_BIN, CTL_SOCKET, arg1 or ""),
        capture_stdout = true,
        capture_stderr = true,
        playback_only = false,
    }, function(success, res)
        if not success or (res and res.status ~= 0) then
            mp.msg.error(
                "Launcher error: status="
                .. tostring(res and res.status)
                .. " stderr="
                .. tostring(res and res.stderr)
            )
        end
    end)
end


-- Auto-open a fresh mpv-playlist-manager synced to this mpv session (when AUTO_OPEN = true)
if AUTO_OPEN then
    local launched = false
    mp.register_event("start-file", function()
        if launched then
            return
        end
        launched = true
        mp.add_timeout(0.15, function()
            run_python_host([[
				import os, socket, subprocess, sys
				bin_path, ctl_sock = sys.argv[2], sys.argv[3]
				if os.path.exists(ctl_sock):
					try:
						s = socket.socket(socket.AF_UNIX)
						s.settimeout(0.2)
						s.connect(ctl_sock)
						s.close()
						sys.exit(0)
					except Exception:
						pass
				subprocess.Popen([bin_path, "--from-mpv"], start_new_session=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
			]])
        end)
    end)
end

-- Manual toggle (via input.conf hotkey or ModernZ button): `script-message toggle-playlist-manager`
mp.register_script_message("toggle-playlist-manager", function()
    run_python_host([[
		import socket, subprocess, sys
		bin_path, ctl_sock = sys.argv[2], sys.argv[3]
		try:
			s = socket.socket(socket.AF_UNIX)
			s.settimeout(0.2)
			s.connect(ctl_sock)
			s.sendall(b"toggle\n")
			s.close()
		except Exception:
			subprocess.Popen([bin_path, "--from-mpv"], start_new_session=True, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
	]])
end)




-- Cycle all three loop States, manual toggle via input.conf hotkey or ModernZ button: `script-message cycle-loop-3state`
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
local shuffle_bag = {}     -- Remaining unplayed playlist indices in the current cycle
local shuffle_history = {} -- Stack of already-played indices (for shuffle-prev)
local last_count = -1      -- Tracks playlist size to detect added/removed items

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
    local flag = enabled and "1" or "0"
    run_python_host([[
		import socket, sys
		ctl_sock, flag = sys.argv[3], sys.argv[4]
		try:
			s = socket.socket(socket.AF_UNIX)
			s.settimeout(0.2)
			s.connect(ctl_sock)
			s.sendall(f"shuffle:{flag}\n".encode())
			s.close()
		except Exception:
			pass
	]], flag)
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

-- Non-destructive shuffle Next / Prev (bind in input.conf or called on EOF)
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

-- Intercept natural end-of-file so auto-advance picks a random unplayed track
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
