<p align="center">
  <img src="assets/mynitro.svg" width="96" height="96" alt="MyNitro Logo" />
</p>

<h1 align="center">MyNitro</h1>

<p align="center">
  <strong>Lightweight native Linux system monitor, task manager, power profile switcher, and fan controller built in Rust.</strong>
</p>

<p align="center">
  <img src="https://img.shields.io/badge/Rust-Native-000000?style=flat-square&logo=rust" alt="Rust" />
  <img src="https://img.shields.io/badge/Platform-Linux-FCC624?style=flat-square&logo=linux&logoColor=black" alt="Linux" />
  <img src="https://img.shields.io/badge/Binary-~600KB-30D158?style=flat-square" alt="Binary Size" />
  <img src="https://img.shields.io/badge/License-MIT-0A84FF?style=flat-square" alt="MIT License" />
</p>

---

## Overview

**MyNitro** is a fast, minimal desktop utility designed to work out of the box on **any Linux laptop or desktop**. Written in Rust with a native WebKitGTK interface (~600 KB stripped binary, zero Electron/Node.js runtime), it combines real-time hardware telemetry, a full Task Manager with process termination, disk & network diagnostics, power profile management, and hardware fan control into a clean full-window dashboard.

## Key Features

- **Universal Linux Hardware Support:**
  - **CPU:** Temperature (`coretemp`, `k10temp`, `zenpower`, `acpitz`), live utilization, clock frequency, thread count, and load average.
  - **GPU:** Automatic detection for **NVIDIA** (`nvidia-smi`), **AMD** (`amdgpu` sysfs), and **Intel** (`drm` sysfs) — reporting temperature, utilization, VRAM, and power draw.
  - **Memory & Swap:** Real-time RAM usage, available memory, cache, and swap readout.
  - **Storage & Partitions:** Primary `/` free space monitor, all mounted physical disks via `statvfs`, and NVMe/SATA drive temperature.
  - **Battery & Power / Desktop Info:** Battery percentage, AC state, health percentage, and cycle count on laptops; host, kernel, thread, and process summary on desktops.
  - **Network Activity:** Real-time download/upload throughput and cumulative session traffic.
- **Floating Dynamic Island Overlay (`mynitro --island`):**
  - Always-on-top, borderless floating pill at the top of your desktop (launchable from the top bar or via `mynitro --island`).
  - **Live Synced Lyrics:** Automatically detects background playback via MPRIS D-Bus (Spotify, YouTube Music, Chrome, Firefox, VLC, etc.), fetches timestamped LRC lyrics via LRCLIB, and glides the current lyric line live across the top pill with inline media controls.
  - **AI CLI Usage Tracker:** Displays real-time token & session usage directly from local logs for **Claude Code** (`~/.claude`), **Gemini CLI** (`~/.gemini`), and **GPT / Codex** (`~/.codex`) with active-session indicators.
- **Built-in Task Manager:**
  - Live searchable & sortable process table (sort by CPU, Memory, or Name).
  - **End Task (`SIGTERM`)** and **Force Kill (`SIGKILL`)** controls with confirmation dialog and safety protection for PID 1 and MyNitro itself.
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
| `src/server.rs` | Zero-dependency localhost HTTP/JSON API (`127.0.0.1` ephemeral port) with 1s background polling. |
| `src/ai_usage.rs` | Local log parser for Claude Code, Gemini CLI, and GPT/Codex token & session usage. |
| `src/media.rs` | MPRIS2 D-Bus media player monitor, playback controller, and LRCLIB synced lyrics engine. |
| `src/webview.rs` | Native GTK3 + WebKitGTK 4.1 window host supporting both maximized dashboard and transparent floating Island overlay. |
| `web/index.html` & `web/island.html` | Embedded single-file HTML5/CSS3/SVG frontends compiled directly into the binary. |

## License

MIT — see [Cargo.toml](Cargo.toml).
