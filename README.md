<p align="center">
  <img src="assets/mynitro.svg" width="96" height="96" alt="MyNitro Logo" />
</p>

<h1 align="center">MyNitro</h1>

<p align="center">
  <strong>Lightweight native Linux system monitor, Docker manager, task manager, power profile switcher, and fan controller built in Rust.</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/github/actions/workflow/status/haelahpx/mynitro/ci.yml?style=flat-square&label=CI" alt="CI" />
  <img src="https://img.shields.io/badge/Rust-Native-000000?style=flat-square&logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/Platform-Linux-FCC624?style=flat-square&logo=linux&logoColor=black" alt="Linux" />
  <img src="https://img.shields.io/badge/Binary-~800KB-30D158?style=flat-square" alt="Binary Size" />
  <img src="https://img.shields.io/badge/License-MIT-0A84FF?style=flat-square" alt="MIT License" />
</p>

<p align="center">
  <a href="https://haelahpx.github.io/mynitro/"><strong>Website &amp; Screenshots</strong></a> ·
  <a href="#quick-install-all-linux-distributions">Quick Install</a> ·
  <a href="#panel-integration-for-every-linux-desktop">Top Bar Setup</a>
</p>

<p align="center">
  <img src="docs/screenshots/overview.png" width="100%" alt="MyNitro Overview" />
</p>

---

## Overview

**MyNitro** is a fast, minimal desktop utility designed to work out of the box on **any Linux laptop or desktop**. Written in Rust with a native WebKitGTK interface (~800 KB stripped binary, zero Electron/Node.js runtime), it combines real-time hardware telemetry, a full Docker & Compose Monitor/Manager, a Task Manager with process termination, disk & network diagnostics, power profile management, and hardware fan control into a clean full-window dashboard.

## Key Features

- **Universal Linux Hardware Support:**
  - **CPU:** Temperature (`coretemp`, `k10temp`, `zenpower`, `acpitz`), live utilization, clock frequency, thread count, and load average.
  - **GPU:** Automatic detection for **NVIDIA** (`nvidia-smi`), **AMD** (`amdgpu` sysfs), and **Intel** (`drm` sysfs) — reporting temperature, utilization, VRAM, and power draw.
  - **Memory & Swap:** Real-time RAM usage, available memory, cache, and swap readout.
  - **Storage & Partitions:** Primary `/` free space monitor, all mounted physical disks via `statvfs`, and NVMe/SATA drive temperature.
  - **Battery & Power / Desktop Info:** Battery percentage, AC state, health percentage, and cycle count on laptops; host, kernel, thread, and process summary on desktops.
  - **Network Activity:** Real-time download/upload throughput and cumulative session traffic.
- **Native GNOME Top Bar Extension (`mynitro@haelahpx`):**
  - Integrates directly into GNOME Shell's top bar (GNOME 45–49) with zero floating window overlap, 100% native Wayland support, and live position switching (`Left`, `Center`, `Right`).
  - **Live Synced Lyrics:** Automatically detects background playback via MPRIS D-Bus (Spotify, YouTube Music, Chrome, Firefox, VLC, etc.), fetches timestamped LRC lyrics via LRCLIB, and displays the current lyric line directly in the top bar with inline media controls in the dropdown popover.
  - **AI CLI 5-Hour & Weekly Quota Tracker:** Tracks rolling 5-hour and 7-day token quotas with reset countdowns from local logs for **Claude Code** (`~/.claude`), **Gemini CLI** (`~/.gemini`), and **GPT / Codex** (`~/.codex`), displayed as circular gauges in the dashboard and compact progress bars in the top bar popover.
- **Built-in Docker & Compose Monitor / Manager:**
  - Real-time overview of all Docker containers grouped by **Compose Stack** (plus **Standalone**), live CPU & RAM utilization (`docker stats`), health status badges, and **clickable published port links** that open directly in your default browser.
  - **Compose Stacks Management:** Automatically discovers Docker Compose projects (`docker compose ls`) with monochrome icon controls for **Up** (`up -d`), **Rebuild** (`up -d --build`), **Restart**, and **Down** (`compose down`, even for orphaned projects).
  - **Per-Container Controls:** **Start**, **Stop**, **Restart**, **Resume**, **Rebuild**, **One-Click Shell** (`docker exec -it` in your system terminal), **Inspect Modal** (Overview, Networks/IP, Environment with secret masking, Volumes), **Live Logs Viewer** (100/250/500 lines + 2s auto-refresh), and **Remove**.
  - **Docker Storage & Build Cache Cleaner:** Inspects `docker system df` usage across Images, Containers, Local Volumes, and Build Cache with one-click cleanup.
  - **Crash & Unhealthy Alerts:** Automatically triggers in-app toast and native desktop notifications (`notify-send`) when a running container crashes or becomes `unhealthy`.
- **Built-in Task Manager & Listening Ports Manager:**
  - Live searchable & sortable process table (sort by CPU, Memory, or Name) with **End Task (`SIGTERM`)** and **Force Kill (`SIGKILL`)** controls.
  - **Listening Ports tab:** Lists all active local TCP ports (`ss -tlnp`) with process command line, PID, clickable `localhost:<port>` browser links, and one-click **End / Kill** controls.
- **Live 60-Second Telemetry Graph:** Smooth real-time SVG curve tracking CPU temperature, GPU temperature, and CPU load.
- **Power Profiles & Fan Control:**
  - System-wide power profile switching via `power-profiles-daemon` (`powerprofilesctl`) and ACPI `platform_profile`.
  - Hardware fan RPM monitoring via `hwmon`, plus manual CPU/GPU fan curve sliders, **Link Fans**, and quick presets (`Auto`, `Quiet 45%`, `Cool 70%`, `Max`) on Acer WMI (`linuwu_sense`) devices.
- **Toast Notifications:** Non-intrusive floating alerts for errors, low disk space warnings (≥90%), high thermal alerts, and action confirmations.

## Quick Install (All Linux Distributions)

```bash
git clone https://github.com/haelahpx/mynitro.git
cd mynitro
chmod +x install.sh
./install.sh
```

The installer automatically detects your package manager (`dnf`, `apt`, `pacman`, or `zypper`), verifies `webkit2gtk-4.1` and `gtk3` runtime libraries, compiles the optimized Rust binary, and installs the desktop launcher and SVG icon.

### Panel Integration for Every Linux Desktop

MyNitro's background daemon (`mynitro-daemon.service`) powers native top-bar integration across **all Linux desktop environments**:

- **GNOME (45–49):** Installed automatically by `./install.sh` as `~/.local/share/gnome-shell/extensions/mynitro@haelahpx`. Log out and back in once so GNOME Shell discovers the new extension, then toggle it on inside MyNitro (or run `gnome-extensions enable mynitro@haelahpx`).
- **Waybar (Hyprland, Sway, Niri, River):**
  ```jsonc
  "custom/mynitro": {
    "exec": "mynitro --waybar",
    "return-type": "json",
    "interval": 1,
    "on-click": "mynitro"
  }
  ```
- **Polybar / KDE Plasma (Command Output) / XFCE (GenMon) / tmux:**
  ```bash
  mynitro --status
  ```

### Optional: Passwordless Fan Control (Acer Nitro / Predator)

If your laptop uses the `linuwu_sense` (`acer-wmi`) kernel driver, run the one-time polkit helper setup:

```bash
sudo ./scripts/setup.sh
```

### Uninstall

```bash
./uninstall.sh
```

## Architecture

| Component | Description |
| :--- | :--- |
| `src/system.rs` | Direct `/proc`, `/sys`, `statvfs`, `hwmon`, `drm`, `nvidia-smi`, and `libc::kill` telemetry & control engine. |
| `src/docker.rs` | Native Docker Engine & Docker Compose monitor, live stats collector, log reader, and lifecycle controller (`start`, `stop`, `restart`, `rebuild`, `up`, `down`, `remove`, `prune`). |
| `src/server.rs` | Zero-dependency localhost HTTP/JSON API (`127.0.0.1` ephemeral port) with 1s background polling. |
| `src/ai_usage.rs` | Local log parser for Claude Code, Gemini CLI, and GPT/Codex token & session usage. |
| `src/media.rs` | MPRIS2 D-Bus media player monitor, playback controller, and LRCLIB synced lyrics engine. |
| `src/webview.rs` | Native GTK3 + WebKitGTK 4.1 maximized dashboard window loader via `libloading`. |
| `gnome-extension/mynitro@haelahpx/` | Native GNOME Shell 45–49 top bar extension communicating with `mynitro --daemon`. |
| `web/index.html` | Embedded single-file HTML5/CSS3/SVG frontend compiled directly into the binary. |

## License

MIT — see [Cargo.toml](Cargo.toml).
