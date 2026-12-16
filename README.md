# mpv Playlist Manager

A fast, keyboard- and mouse-friendly desktop playlist manager for [`mpv`](https://mpv.io) built with **Rust** and **Slint** (`1.19+`).

## Features

- **Live `mpv` IPC Sync:** Connects directly to `mpv`'s JSON IPC socket (`/tmp/mpvsocket`) to sync playback state, current track, elapsed/total duration, loop modes, and shuffle.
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

## Requirements

- **Linux** (Wayland or X11)
- **[`mpv`](https://mpv.io)** configured with IPC enabled (`input-ipc-server=/tmp/mpvsocket` in `mpv.conf`)
- **Rust toolchain** (`cargo` / `rustc`) and system GUI dependencies required by Slint (`winit` / `fontconfig` / `libxkbcommon`)

## Build & Install

```bash
git clone https://github.com/mekaya380/mpv-playlist-manager.git
cd mpv-playlist-manager
cargo build --release
sudo install -m 755 target/release/mpv-playlist-manager /usr/local/bin/mpv-playlist-manager
```

## `mpv` Scripts Setup

### Required: `mpv-playlist-manager.lua`
`mpv/scripts/mpv-playlist-manager.lua` is **required** for seamless integration between `mpv` and the playlist manager (handling `set-shuffle` script messages, launching/toggling the window from `mpv`, and keeping IPC state synchronized).

```bash
mkdir -p ~/.config/mpv/scripts
cp mpv/scripts/mpv-playlist-manager.lua ~/.config/mpv/scripts/
```

### Optional: ModernZ OSC (`modernz.lua` & `modernz.conf`)
If you want the matching ModernZ on-screen controller layout and custom button integration, copy the optional ModernZ files as well:

```bash
mkdir -p ~/.config/mpv/scripts ~/.config/mpv/script-opts
cp mpv/scripts/modernz.lua ~/.config/mpv/scripts/
cp mpv/script-opts/modernz.conf ~/.config/mpv/script-opts/
```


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


## testing one two ..

## License

MIT

