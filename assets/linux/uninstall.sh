#!/bin/bash
set -euo pipefail

echo "==> Uninstalling mpv-playlist-manager..."

# 1. Remove binary, icon, and .desktop launcher
sudo rm -f /usr/local/bin/mpv-playlist-manager
sudo rm -f /usr/local/share/icons/hicolor/scalable/apps/mpv-playlist-manager.svg
sudo rm -f "${HOME}/.local/share/applications/mpv-playlist-manager.desktop"

# 2. Ask before removing the Flatpak mpv wrapper if detected
if [ -f /usr/local/bin/mpv ] && grep -q "flatpak run io.mpv.Mpv" /usr/local/bin/mpv 2>/dev/null; then
    read -r -p "Remove Flatpak mpv wrapper (/usr/local/bin/mpv)? [y/N] " reply
    if [[ "$reply" =~ ^[Yy]$ ]]; then
        sudo rm -f /usr/local/bin/mpv
        echo "  [OK] Removed /usr/local/bin/mpv"
    fi
fi

# 3. Refresh icon and desktop caches
sudo gtk-update-icon-cache -f -t /usr/local/share/icons/hicolor 2>/dev/null || true
update-desktop-database "${HOME}/.local/share/applications" 2>/dev/null || true

# 4. Reset Flatpak overrides if Flatpak is present
if command -v flatpak >/dev/null 2>&1; then
    flatpak override --user --reset io.mpv.Mpv 2>/dev/null || true
fi

# 5. Ask before deleting saved playlists and settings
if [ -d "${HOME}/.config/mpv-playlist-manager" ]; then
    read -r -p "Remove saved playlists and config (${HOME}/.config/mpv-playlist-manager)? [y/N] " reply
    if [[ "$reply" =~ ^[Yy]$ ]]; then
        rm -rf "${HOME}/.config/mpv-playlist-manager"
        echo "  [OK] Removed ${HOME}/.config/mpv-playlist-manager"
    fi
fi

echo "==> Done!"

