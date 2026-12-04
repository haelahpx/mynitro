#!/usr/bin/env bash
set -euo pipefail

if command -v gnome-extensions >/dev/null 2>&1; then
  gnome-extensions disable mynitro@haelahpx 2>/dev/null || true
fi
if command -v systemctl >/dev/null 2>&1; then
  systemctl --user disable --now mynitro-daemon.service 2>/dev/null || true
fi

rm -rf "${HOME}/.local/share/gnome-shell/extensions/mynitro@haelahpx"
rm -f "${HOME}/.config/systemd/user/mynitro-daemon.service"
rm -f "${HOME}/.local/bin/mynitro"
rm -f "${HOME}/.local/share/applications/mynitro.desktop"
rm -f "${HOME}/.local/share/icons/hicolor/scalable/apps/mynitro.svg"
rm -f "${HOME}/.local/share/icons/hicolor/128x128/apps/mynitro.png"

gtk-update-icon-cache -f -t "${HOME}/.local/share/icons/hicolor" 2>/dev/null || true
update-desktop-database "${HOME}/.local/share/applications" 2>/dev/null || true

echo "[MyNitro] Uninstalled successfully."
