#!/bin/bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
if [ -d "${SCRIPT_DIR}/mpv-playlist-manager" ]; then
    SRC_DIR="${SCRIPT_DIR}/mpv-playlist-manager"
else
    SRC_DIR="${SCRIPT_DIR}"
fi

echo "==> Installing mpv-playlist-manager (Flatpak io.mpv.Mpv)..."

# 1. Install binary, Icon, and .desktop file
sudo install -Dm 755 "${SRC_DIR}/mpv-playlist-manager" /usr/local/bin/mpv-playlist-manager
sudo install -Dm 644 "${SRC_DIR}/mpv-playlist-manager.svg" /usr/local/share/icons/hicolor/scalable/apps/mpv-playlist-manager.svg
install -Dm 644 "${SRC_DIR}/mpv-playlist-manager.desktop" "${HOME}/.local/share/applications/mpv-playlist-manager.desktop"

sudo gtk-update-icon-cache -f -t /usr/local/share/icons/hicolor 2>/dev/null || true
update-desktop-database "${HOME}/.local/share/applications" 2>/dev/null || true
echo "  [OK] Installed binary, Icon and .desktop file"

# 2. Apply Flatpak overrides so io.mpv.Mpv can share /tmp sockets and launch host binary
flatpak override --user --talk-name=org.freedesktop.Flatpak --filesystem=/tmp io.mpv.Mpv
echo "  [OK] Applied Flatpak overrides for io.mpv.Mpv"

# 3. Create /usr/local/bin/mpv wrapper if native mpv is not installed
if ! command -v mpv >/dev/null 2>&1; then
    sudo tee /usr/local/bin/mpv > /dev/null << 'EOF'
#!/bin/sh
exec flatpak run io.mpv.Mpv "$@"
EOF
    sudo chmod 755 /usr/local/bin/mpv
    echo "  [OK] Created /usr/local/bin/mpv wrapper for Flatpak mpv"
fi

echo "==> Done! Launch 'mpv-playlist-manager' from your app menu or run: mpv-playlist-manager"

