# mpv-playlist-manager <img align="left" width="50" height="50" src="screenshots/logo.png" alt="Logo">
A fast, keyboard- and mouse-friendly desktop playlist manager GUI for [`mpv`](https://mpv.io) built with **Rust** and **Slint** (`1.19+`).
<br clear="left"/>


<p align="left"><img src="screenshots/mpv-playlist-manager.png" alt="Video Playing"/></p>

---

> [!NOTE]
  
> ${\color{green}\textsf{NOTE!}}$  
> ${\color{green}\textsf{Middle clicking performs the same function as `Shift+left mouse button`, allowing for one-handed
  use Middle clicking performs the same function as `Shift+left mouse button`, allowing for one-handed use}}$  
> Middle clicking performs the same function as `Shift+left mouse button`, allowing for one-handed use
$${\color{#0969DA}\textsf{Custom\ GitHub\ Blue\ Heading}}$$
Build status: ${\color{green}\textsf{PASSING}}$ and ${\color{red}\textsf{2\ ERRORS}}$.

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

- **[`mpv`](https://mpv.io)** (tested with v0.42) 
- **[`mpv-playlist-manager.lua`](https://github.com/mekaya380/mpv-playlist-manager/blob/ee8fd99f41b153666f0468f92e7542debec5dd10/lua_scripts/mpv-playlist-manager.lua)** (installation see below)

---

## Build from source 

```bash
git clone https://github.com/mekaya380/mpv-playlist-manager.git
cd mpv-playlist-manager
cargo build --release
```
---

## Installation

* ### Linux

  + Download Latest Linux Version from [Releases](https://github.com/mekaya380/mpv-playlist-manager/releases/latest).
  + If you use a **mpv native package**, run inside your extracted folder: 
  ```bash
   chmod +x install.sh
   ./install.sh
  ```
  + If you use the **mpv Flatpak Version**, run this command inside your extracted folder. This ensures that io.mpv.Mpv and mpv-playlist-manager can cammunicate with each other.
  ```bash
   chmod +x install-flatpak.sh
   ./install-flatpak.sh
  ```
  + To **uninstall** mpv-playlist-manager, run inside your extracted folder:  
  ```bash
   chmod +x uninstall.sh
   ./uninstall.sh
  ```
* ### macOS
  + Download your latest MacOS Version from [Releases](https://github.com/mekaya380/mpv-playlist-manager/releases/latest), extract and install.
  + I have never used MacOS before nor do i have access to it, according to Google you have to run this command to clear the browser download quarantine flag once in the terminal. **Please give me feedback, if this step is necesarry on MacOS!** No further steps needed the lua script covers all needed **PATH's**.
    ```bash
    xattr -dr com.apple.quarantine mpv-playlist-manager
    sudo mv mpv-playlist-manager /usr/local/bin/
    ```
  
* ### Windows
  * Download Latest Windows Version from [Releases](https://github.com/mekaya380/mpv-playlist-manager/releases/latest).
  * Extract and copy the mpv-playlist-manager folder to your desired location and run `install_mpv-playlist-manager.bat`  If you move the Folder to another location, repeat this step.
  * Uninstall anytime via Settings -> Apps -> Installed Apps or run `uninstall_mpv-playlist-manager.bat` which will be created when you run the install script.
  * You must also ensure that mpv's PATH is in your environment variables. Copy `mpv_add_PATH.bat` and `mpv_remove_PATH.bat` where your `mpv.exe` is located and run them to add/remove PATH.  

### Lua Scripts
* **If you are going to use ModernZ put `osc=no` in your `mpv.conf`**
1. **Downloads**
- **[`mpv-playlist-manager.lua`](https://github.com/mekaya380/mpv-playlist-manager/blob/ee8fd99f41b153666f0468f92e7542debec5dd10/lua_scripts/mpv-playlist-manager.lua)** **(mandatory)**, is **required** for seamless integration between `mpv` and the playlist manager (handling `set-shuffle` `3Stage-loop` script messages, launching/toggling the window from `mpv`, and keeping IPC state synchronized). Set `local AUTO_OPEN = false` if you want to toggle it manually.
- **[`ModernZ updated`](https://github.com/mekaya380/mpv-playlist-manager/tree/4fb445b2f8ee6df9aad206765493904f9af35341/lua_scripts/ModernZ_v0.3.3_updated)** **(recommended)**,  Original Credit: [Samillion/ModernZ](https://github.com/Samillion/ModernZ)
  - it has several bug fixes, like upper OSC fade background works now properly  
  - window control buttons can be resized and change with the scale factor 
  - the new Shuffle and 3Stage Loop functions with color change when active are implemented
  - all necessary modifications for the `jumpskip` script to work are also included
- **[`thumbfast`](https://github.com/po5/thumbfast)** (optional), video thumbnail previews
- **[`jumpskip`](https://github.com/JumpSkip/mpv-jumpskip)** (optional), detects and skips media segments (intros, recaps, outros/credits, and previews) 
2. **Locations for the Lua Scripts**

```
Linux:   ~/.config/mpv/
Flatpak: ~/.var/app/io.mpv.Mpv/config/mpv
Windows: C:/Users/%username%/AppData/Roaming/mpv/
macOS:   ~/Library/Application Support/mpv/
```
3. **Folder Structure** 

```
📁 mpv/
├── 📁 fonts/
│   └── 📄 modernz-icons.ttf
├── 📁 script-opts/
│   ├── 📄 modernz.conf   (recommended)
│   ├── 📄 thumbfast.conf (optional)
│   └── 📄 jumpskip.conf  (optional)
└── 📁 scripts/
    ├── 📄 mpv-playlist-manager.lua (mandatory)
    ├── 📄 modernz.lua    (recommended)
    ├── 📄 thumbfast.lua  (optional)
    └── 📄 jumpskip.lua   (optional)
```

4. **Keybinds**

New keybind options for `input.conf` / `modernz.conf` or `osc.conf` if you use stock mpv osc.

```
New in modernz.lua:
#   script-message cycle-layout               # Cycle layout [default, compact, mini, seekbar]

New from mpv-playlist-manager-lua:
#   script-message toggle-playlist-manager    # Toggle playlist-manager on/off
#   script-message cycle-loop-3state          # Cycle Loop Off,File,Playlist
#   script-message toggle-shuffle             # Toggle Shuffle on/off
#   script-message shuffle-prev               # prev in new Shuffle mode
#   script-message shuffle-next               # next in new Shuffle mode
```





## License

MIT

