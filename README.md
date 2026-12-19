# mpv-playlist-manager

A fast, keyboard- and mouse-friendly desktop playlist manager for [`mpv`](https://mpv.io) built with **Rust** and **Slint** (`1.19+`).

## Features

- **Live `mpv` IPC Sync:** Connects to mpv over a Unix socket on Linux/macOS or a Windows named pipe to sync playback state, current track, elapsed/total duration, loop modes, and shuffle.
- **Reuse the running mpv session:** Opening a media file with mpv forwards it to the existing managed player and keeps the manager's playlist in sync.
- **Unified Mouse & Keyboard Navigation:**
  - Single-click, `Ctrl`+click, `Shift`+click, or use `Up` / `Down` / `PageUp` / `PageDown` to select items with a unified `#FF8232` accent highlight.
  - Double-click or press `Enter` to play the selected track (duplicate-safe for repeated local files and stream URLs).
  - Press `Delete` or use the adaptive right-click context menu to remove selected items.
- **Drag-and-Drop Reordering & File Loading:**
  - Drag and drop local media files, folders, or `.m3u` / `.m3u8` playlists onto the window to replace or append to the queue.
  - Toggle **Reorder Mode** to rearrange tracks and persist the updated `.m3u` playlist automatically.
- **Stream URL Support & Live Titles:** Paste or add HTTP(S) stream URLs (`Ctrl+V` or the Add URL modal) with automatic live `media-title` updates from `mpv`.
- **Hybrid Frame-Accurate Seeking:**
  - Single taps on Left/Right arrow keys or Rewind/Forward buttons perform frame-accurate (`relative+exact`) jumps.
  - Holding down arrow keys or seek buttons switches smoothly to keyframe (`relative`) scrubbing.
  - Configurable seek intervals (Left-click, Right-click, and Arrow seek) persisted across sessions.
- **Instant Playlist Search:** Press `Ctrl+F` to filter tracks in real time without losing playback position.

### Screenshot
<br>
<br>

<p>
  <img src="screenshots/mpv-playlist-manager.png" alt="Video Playing" height="749" align="left" />
  <img src="screenshots/mpv_with_modernz.png" alt="Video Playing" height="749" align="right" /> 
</p>
<br clear="all" />




<!-- <p align="left"><img src="screenshots/mpv-playlist-manager.png" alt="Video Playing" width="300"/></p> 
<p align="center"><img src="screenshots/mpv_with_modernz.png" alt="Video Playing"/></p> -->


## Requirements

- **Linux** (Wayland or X11), or **Windows 10/11**
- **[`mpv`](https://mpv.io)** and Python 3 on `PATH` when using the Lua integration
- **Rust toolchain** (`cargo` / `rustc`) to build from source

## Build & Install

### Linux

```bash
git clone https://github.com/mekaya380/mpv-playlist-manager.git
cd mpv-playlist-manager
cargo build --release
sudo install -m 755 target/release/mpv-playlist-manager /usr/local/bin/mpv-playlist-manager
```

### Windows

Install [mpv](https://mpv.io/installation/) and Python 3, then build from PowerShell:

```powershell
git clone https://github.com/mekaya380/mpv-playlist-manager.git
cd mpv-playlist-manager
cargo build --release
```

The executable is `target\release\mpv-playlist-manager.exe`. Add its containing directory to `PATH`, or set the user environment variable `MPV_PLAYLIST_MANAGER_BIN` to the executable's full path. The Lua integration uses Windows named pipes for mpv and manager IPC.

## `mpv` Scripts Setup

### Required: `mpv-playlist-manager.lua`
`mpv/scripts/mpv-playlist-manager.lua` is **required** for seamless integration between `mpv` and the playlist manager (handling `set-shuffle` script messages, launching/toggling the window from `mpv`, and keeping IPC state synchronized).

```bash
mkdir -p ~/.config/mpv/scripts
cp lua_scripts/mpv-playlist-manager.lua ~/.config/mpv/scripts/
```

On Windows, copy the script into mpv's scripts directory from PowerShell:

```powershell
New-Item -ItemType Directory -Force "$env:APPDATA\mpv\scripts" | Out-Null
Copy-Item lua_scripts\mpv-playlist-manager.lua "$env:APPDATA\mpv\scripts\"
```

Make sure Python 3 and the manager executable are available to mpv via `PATH` or `MPV_PLAYLIST_MANAGER_BIN`.

### Optional: ModernZ OSC (`modernz.lua` & `modernz.conf`)
If you want the matching ModernZ on-screen controller layout and custom button integration, copy the optional ModernZ files as well:

```bash
mkdir -p ~/.config/mpv/scripts ~/.config/mpv/script-opts
cp lua_scripts/ModernZ_v0.3.3_updated/modernz.lua ~/.config/mpv/scripts/
cp lua_scripts/ModernZ_v0.3.3_updated/modernz.conf ~/.config/mpv/script-opts/
```

## Windows and Linux release builds

Pull requests targeting `main` automatically run Linux and Windows tests and builds. After this workflow is merged to the default branch, it can also be started from the Actions tab: select **Build Draft Linux and Windows Bundles**, provide the tag of an existing draft release, and it will attach both platform archives and SHA-256 checksums to that draft.


## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Up` / `Down` / `PageUp` / `PageDown` | Move playlist selection |
| `Enter` | Play selected item |
| `Double-Click` | Play clicked item |
| `Delete` | Remove selected item(s) |
| `Esc` | Clear selection / close search or modal |
| `Space` | Toggle Play / Pause |
| `Left` / `Right` | Seek backward / forward (tap: frame-accurate, hold: smooth scrub) |
| `Ctrl+F` | Toggle playlist search |
| `Ctrl+V` | Open Paste URL prompt (when clipboard contains a URL) |


## License

MIT

