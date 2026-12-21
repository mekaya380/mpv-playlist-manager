# mpv-playlist-manager

A fast, keyboard- and mouse-friendly desktop playlist manager GUI for [`mpv`](https://mpv.io) built with **Rust** and **Slint** (`1.19+`).

---
<p align="left"><img src="screenshots/mpv-playlist-manager.png" alt="Video Playing"/></p> 

---
## Features

  - **Live `mpv` IPC Sync:** Connects to mpv over a Unix socket on Linux/macOS or a Windows named pipe to sync playback state, current track, elapsed/total duration, loop modes, and shuffle.
  - **Reuse the running mpv session:** Opening a media file with mpv forwards it to the existing managed player and keeps the manager's playlist in sync.
  - **Drag-and-Drop Reordering & File Loading:**  Drag and drop local media files, folders, or `.m3u` / `.m3u8` playlists onto the window to replace or append to the playlist queue. Toggle **Reorder Mode** to rearrange tracks and persist the updated `.m3u` playlist automatically.
  - **Stream URL Support & Live Titles:** Paste or add HTTP(S) stream URLs (`Ctrl+V` or the Add URL modal) with automatic live `media-title` updates from `mpv`.
  - **Hybrid Frame-Accurate Seeking:** **Single taps** perform frame-accurate (`relative+exact`) jumps. **Press+Hold** switches smoothly to keyframe (`relative`) scrubbing. Configurable seek amount for left/right klick and arrow keys.
  - **Instant Playlist Search:** Press `Ctrl+F` to filter tracks in real time without losing playback position.  
  - **Non-Destructive Shuffle and 3State-Loop Modes:** No reordering of the playlist like mpv's buildin shuffle/unshuffle mode. Loop toggles `Off -> Loop File -> Loop Playlist --> Off`
  - **Supported formats (when opening with mpv-playlist-manager):**
    + **Video:**  mp4, mkv, avi, webm, mov, flv, wmv, m4v, ts, mts, m2ts, vob, ogv
    + **Audio:**  mp3, flac, ogg, opus, m4a, wav, aac, wma, alac, aiff, ape, mka
    + **Playlist:** m3u, m3u8
    + **anything else:**  Open with mpv..., playlist manager will catch it  

---   

## Requirements

- **[`mpv`](https://mpv.io)**  
- **[`mpv-playlist-manager.lua`](https://github.com/mekaya380/mpv-playlist-manager/blob/ee8fd99f41b153666f0468f92e7542debec5dd10/lua_scripts/mpv-playlist-manager.lua)**


---


## Grab a Build from [Releases](https://github.com/mekaya380/mpv-playlist-manager/releases/latest) or Build from source 

```bash
git clone https://github.com/mekaya380/mpv-playlist-manager.git
cd mpv-playlist-manager
cargo build --release
```
---

## Installation

1. **Disable Stock OSC**

   - Add `osc=no` in your `mpv.conf`
   - (OPTIONAL) Add `title-bar=no` in your `mpv.conf` for a clean look without the native window top bar

2. **Copy Files**

   - Place `modernz.lua` in your mpv `scripts` directory
   - Place `modernz-icons.ttf` in your mpv `fonts` directory
   - (OPTIONAL) Place `modernz-locale.json` in your mpv `script-opts` directory
   - (OPTIONAL) Place `thumbfast.lua` in your mpv `scripts` directory

3. **Locations for the Lua Scripts**

```
Linux:   ~/.config/mpv/
Flatpak: ~/.var/app/io.mpv.Mpv/config/mpv
Windows: C:/Users/%username%/AppData/Roaming/mpv/
macOS:   ~/Library/Application Support/mpv/
```

4. **Folder Structure** [[mpv manual](https://mpv.io/manual/master/#files)]

```
📁 mpv/
├── 📁 fonts/
│   └── 📄 modernz-icons.ttf
├── 📁 script-opts/
│   ├── 📄 modernz.conf   (recommended)
│   ├── 📄 thumbfast.conf (optional)
│   ├── 📄 jumpskip.conf  (optional)
│   └── 📄 (optional)
└── 📁 scripts/
    ├── 📄 mpv-playlist-manager.lua (mandatory)
    ├── 📄 modernz.lua    (recommended)
    ├── 📄 thumbfast.lua  (optional)
    └── 📄 jumpskip.lua   (optional)
```


### Flatpak `mpv` (`io.mpv.Mpv`) Setup

If you use the Flatpak version of `mpv` instead of a native package:

1. **Allow Flatpak `mpv` to share `/tmp` IPC sockets with the host:**
   ```bash
   flatpak override --user --talk-name=org.freedesktop.Flatpak io.mpv.Mpv
   ```

2. **Create an `mpv` wrapper on your `PATH`** (e.g., `~/.local/bin/mpv`) so `mpv-playlist-manager` can launch Flatpak `mpv`:
   ```bash
   mkdir -p ~/.local/bin
   cat << 'EOF' > ~/.local/bin/mpv
   #!/usr/bin/env bash
   exec flatpak run io.mpv.Mpv "\$@"
   EOF
   chmod +x ~/.local/bin/mpv
   ```
   *(Make sure `~/.local/bin` is in your `PATH`, and place `mpv-playlist-manager.lua` inside `~/.var/app/io.mpv.Mpv/config/mpv/scripts/`.)*

```bash
sudo tee /usr/local/bin/mpv > /dev/null << 'EOF'
#!/usr/bin/env bash
exec flatpak run io.mpv.Mpv "$@"
EOF
sudo chmod +x /usr/local/bin/mpv
```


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




## License

MIT

