#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$SCRIPT_DIR"

echo "==> Installing mpv Playlist Manager (Flatpak io.mpv.Mpv)..."

# 1. Build from source if prebuilt binary isn't next to install-flatpak.sh
if [[ -f "./mpv-playlist-manager" ]]; then
    BIN_PATH="./mpv-playlist-manager"
elif [[ -f "./target/release/mpv-playlist-manager" ]]; then
    BIN_PATH="./target/release/mpv-playlist-manager"
else
    echo "==> Building release binary with cargo..."
    cargo build --release
    BIN_PATH="./target/release/mpv-playlist-manager"
fi

# 2. Install binary and .desktop launcher
sudo install -m 755 "$BIN_PATH" /usr/local/bin/mpv-playlist-manager
sudo install -Dm 644 "./mpv-playlist-manager.desktop" /usr/local/share/applications/mpv-playlist-manager.desktop
update-desktop-database /usr/local/share/applications 2>/dev/null || true

# 3. Apply Flatpak overrides so io.mpv.Mpv can share /tmp/mpvsocket and launch host binary
flatpak override --user --talk-name=org.freedesktop.Flatpak io.mpv.Mpv
flatpak override --user --talk-name=org.freedesktop.Flatpak --filesystem=/tmp io.mpv.Mpv
echo "  [OK] Applied Flatpak overrides for io.mpv.Mpv"

# 4. Install required mpv Lua script into Flatpak mpv config directory
MPV_DIR="${HOME}/.var/app/io.mpv.Mpv/config/mpv"
mkdir -p "${MPV_DIR}/scripts"
cp -f "./mpv/scripts/mpv-playlist-manager.lua" "${MPV_DIR}/scripts/"
echo "  [OK] Installed mpv-playlist-manager.lua -> ${MPV_DIR}/scripts/"

# 5. Ensure input-ipc-server=/tmp/mpvsocket is enabled in Flatpak mpv.conf
MPV_CONF="${MPV_DIR}/mpv.conf"
touch "$MPV_CONF"
if ! grep -Eq '^\s*input-ipc-server\s*=' "$MPV_CONF"; then
    printf '\n# Required by mpv-playlist-manager\ninput-ipc-server=/tmp/mpvsocket\n' >> "$MPV_CONF"
    echo "  [OK] Added input-ipc-server=/tmp/mpvsocket to ${MPV_CONF}"
else
    echo "  [INFO] input-ipc-server already configured in ${MPV_CONF}"
fi

# 6. Optional ModernZ OSC install
if [[ -f "./mpv/modernz.tar.gz" ]]; then
    read -r -p "Install optional ModernZ OSC (modernz.lua + modernz.conf)? [y/N]: " ans
    if [[ "${ans,,}" == "y" || "${ans,,}" == "yes" ]]; then
        tar -xzf "./mpv/modernz.tar.gz" -C "${MPV_DIR}"
        echo "  [OK] Installed ModernZ into ${MPV_DIR}"
    fi
fi

echo "==> Done! Launch 'mpv Playlist Manager' from your app menu or run: mpv-playlist-manager"

