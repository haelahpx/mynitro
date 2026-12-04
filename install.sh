#!/usr/bin/env bash
set -euo pipefail

# MyNitro Universal Linux Installer
# Supports Fedora/RHEL, Ubuntu/Debian, Arch/Manjaro, and openSUSE.

REPO_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
ICON_SCALABLE="${HOME}/.local/share/icons/hicolor/scalable/apps"
ICON_PNG="${HOME}/.local/share/icons/hicolor/128x128/apps"

info() { printf "\033[1;34m[MyNitro]\033[0m %s\n" "$*"; }
warn() { printf "\033[1;33m[MyNitro]\033[0m %s\n" "$*"; }
err()  { printf "\033[1;31m[MyNitro]\033[0m %s\n" "$*" >&2; }

has_lib() {
  local lib="$1"
  if PATH="/usr/sbin:/sbin:${PATH}" ldconfig -p 2>/dev/null | grep -q "$lib"; then
    return 0
  fi
  for d in /usr/lib64 /usr/lib /usr/lib/x86_64-linux-gnu /usr/lib/aarch64-linux-gnu; do
    if [[ -e "${d}/${lib}" ]]; then
      return 0
    fi
  done
  return 1
}

check_runtime_libs() {
  if has_lib "libwebkit2gtk-4.1.so.0" && has_lib "libgtk-3.so.0"; then
    return 0
  fi
  warn "Missing WebKitGTK 4.1 or GTK3 runtime libraries. Attempting to install via system package manager..."
  if command -v dnf >/dev/null 2>&1; then
    sudo dnf install -y webkit2gtk4.1 gtk3
  elif command -v apt-get >/dev/null 2>&1; then
    sudo apt-get update && sudo apt-get install -y libwebkit2gtk-4.1-0 libgtk-3-0
  elif command -v pacman >/dev/null 2>&1; then
    sudo pacman -S --needed --noconfirm webkit2gtk-4.1 gtk3
  elif command -v zypper >/dev/null 2>&1; then
    sudo zypper install -y libwebkit2gtk-4_1-0 libgtk-3-0
  else
    err "Unsupported package manager. Please install webkit2gtk-4.1 and gtk3 manually."
    exit 1
  fi
}

check_rust() {
  if ! command -v cargo >/dev/null 2>&1; then
    err "Rust toolchain (cargo) is required to build MyNitro."
    err "Install it with: curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh"
    exit 1
  fi
}

info "Checking runtime dependencies..."
check_runtime_libs
check_rust

info "Building release binary..."
cd "$REPO_DIR"
cargo build --release

info "Installing binary to ${BIN_DIR}/mynitro..."
install -Dm755 "${REPO_DIR}/target/release/mynitro" "${BIN_DIR}/mynitro"

info "Installing application icons & desktop entry..."
install -Dm644 "${REPO_DIR}/assets/mynitro.svg" "${ICON_SCALABLE}/mynitro.svg"
if [[ -f "${REPO_DIR}/assets/mynitro-128.png" ]]; then
  install -Dm644 "${REPO_DIR}/assets/mynitro-128.png" "${ICON_PNG}/mynitro.png"
fi

mkdir -p "$APP_DIR"
sed "s|Exec=.*|Exec=${BIN_DIR}/mynitro|" "${REPO_DIR}/scripts/mynitro.desktop" > "${APP_DIR}/mynitro.desktop"

gtk-update-icon-cache -f -t "${HOME}/.local/share/icons/hicolor" 2>/dev/null || true
update-desktop-database "$APP_DIR" 2>/dev/null || true

# Install background daemon systemd user service
SYSTEMD_USER_DIR="${HOME}/.config/systemd/user"
info "Installing background daemon service..."
install -Dm644 "${REPO_DIR}/scripts/mynitro-daemon.service" "${SYSTEMD_USER_DIR}/mynitro-daemon.service"
if command -v systemctl >/dev/null 2>&1; then
  systemctl --user daemon-reload 2>/dev/null || true
  systemctl --user enable --now mynitro-daemon.service 2>/dev/null || true
fi

# Install native GNOME Shell Top Bar extension when GNOME is detected
if command -v gnome-shell >/dev/null 2>&1; then
  EXT_UUID="mynitro@haelahpx"
  EXT_DIR="${HOME}/.local/share/gnome-shell/extensions/${EXT_UUID}"
  info "Installing native GNOME Shell Top Bar extension (${EXT_UUID})..."
  mkdir -p "$EXT_DIR"
  cp -r "${REPO_DIR}/gnome-extension/${EXT_UUID}/"* "$EXT_DIR/"
  if command -v gnome-extensions >/dev/null 2>&1; then
    gnome-extensions enable "$EXT_UUID" 2>/dev/null || warn "Log out and back in once for GNOME Shell to discover ${EXT_UUID}, then enable it in MyNitro."
  fi
fi

if [[ -d "/sys/module/linuwu_sense" ]] && [[ ! -x "/usr/local/bin/kipas-nitro-helper" ]]; then
  warn "Acer WMI (linuwu_sense) detected. To enable passwordless manual fan control, run:"
  echo "  sudo ${REPO_DIR}/scripts/setup.sh"
fi

info "Installation complete! Launch 'MyNitro' from your application menu or run: ${BIN_DIR}/mynitro"
