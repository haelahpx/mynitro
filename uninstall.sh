#!/usr/bin/env bash
set -euo pipefail

rm -f "${HOME}/.local/bin/mynitro"
rm -f "${HOME}/.local/share/applications/mynitro.desktop"
rm -f "${HOME}/.local/share/icons/hicolor/scalable/apps/mynitro.svg"
rm -f "${HOME}/.local/share/icons/hicolor/128x128/apps/mynitro.png"

gtk-update-icon-cache -f -t "${HOME}/.local/share/icons/hicolor" 2>/dev/null || true
update-desktop-database "${HOME}/.local/share/applications" 2>/dev/null || true

echo "[MyNitro] Uninstalled successfully."
