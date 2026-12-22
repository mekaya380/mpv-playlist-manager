#!/bin/bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [ -d "${SCRIPT_DIR}/mpv-playlist-manager" ]; then
    SRC_DIR="${SCRIPT_DIR}/mpv-playlist-manager"
else
    SRC_DIR="${SCRIPT_DIR}"
fi

echo "==> Installing mpv-playlist-manager (Standard mpv)..."

# Install binary, Icon, and .desktop launcher
sudo install -Dm 755 "${SRC_DIR}/mpv-playlist-manager" /usr/local/bin/mpv-playlist-manager
sudo install -Dm 644 "${SRC_DIR}/mpv-playlist-manager.svg" /usr/local/share/icons/hicolor/scalable/apps/mpv-playlist-manager.svg
install -Dm 644 "${SRC_DIR}/mpv-playlist-manager.desktop" "${HOME}/.local/share/applications/mpv-playlist-manager.desktop"

sudo gtk-update-icon-cache -f -t /usr/local/share/icons/hicolor 2>/dev/null || true
update-desktop-database "${HOME}/.local/share/applications" 2>/dev/null || true

echo "==> Done! Launch 'mpv-playlist-manager' from your app menu or run: mpv-playlist-manager"

