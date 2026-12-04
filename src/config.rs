use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandConfig {
    /// "top-center" | "top-left" | "top-right" | "bottom-center" | "bottom-left" | "bottom-right"
    pub position: String,
    /// Distance in px from the top or bottom edge
    pub offset_y: i32,
    /// Horizontal margin in px (used for left/right positions)
    pub offset_x: i32,
    /// Pill width in px (420..760)
    pub width: i32,
    /// Background opacity percentage (65..100)
    pub opacity: u8,
    /// "auto" | "lyrics" | "ai"
    pub mode: String,
    /// Dim/hide pill when no music is playing and no AI tool is active
    pub auto_hide_idle: bool,
    pub show_controls: bool,
    pub show_claude: bool,
    pub show_gemini: bool,
    pub show_gpt: bool,
}

impl Default for IslandConfig {
    fn default() -> Self {
        Self {
            position: "top-center".to_string(),
            offset_y: 38,
            offset_x: 18,
            width: 540,
            opacity: 94,
            mode: "auto".to_string(),
            auto_hide_idle: false,
            show_controls: true,
            show_claude: true,
            show_gemini: true,
            show_gpt: true,
        }
    }
}

impl IslandConfig {
    pub fn sanitized(mut self) -> Self {
        let valid_pos = [
            "top-center",
            "top-left",
            "top-right",
            "bottom-center",
            "bottom-left",
            "bottom-right",
        ];
        if !valid_pos.contains(&self.position.as_str()) {
            self.position = "top-center".to_string();
        }
        if !["auto", "lyrics", "ai"].contains(&self.mode.as_str()) {
            self.mode = "auto".to_string();
        }
        self.offset_y = self.offset_y.clamp(0, 240);
        self.offset_x = self.offset_x.clamp(0, 240);
        self.width = self.width.clamp(420, 760);
        self.opacity = self.opacity.clamp(65, 100);
        self
    }
}

fn config_path() -> Option<PathBuf> {
    let base = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("mynitro").join("config.json"))
}

fn pid_path() -> Option<PathBuf> {
    let base = env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))?;
    Some(base.join("mynitro").join("island.pid"))
}

pub fn load_config() -> IslandConfig {
    let Some(path) = config_path() else {
        return IslandConfig::default();
    };
    let Ok(text) = fs::read_to_string(path) else {
        return IslandConfig::default();
    };
    serde_json::from_str::<IslandConfig>(&text)
        .map(IslandConfig::sanitized)
        .unwrap_or_default()
}

pub fn save_config(cfg: &IslandConfig) -> Result<(), String> {
    let path = config_path().ok_or_else(|| "Unable to determine config directory".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let json =
        serde_json::to_string_pretty(cfg).map_err(|e| format!("Serialization error: {e}"))?;
    fs::write(path, json).map_err(|e| format!("Failed to write config: {e}"))
}

pub fn write_island_pid(pid: u32) {
    if let Some(path) = pid_path() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let _ = fs::write(path, pid.to_string());
    }
}

pub fn clear_island_pid() {
    if let Some(path) = pid_path() {
        let _ = fs::remove_file(path);
    }
}

fn read_live_island_pid() -> Option<u32> {
    let path = pid_path()?;
    let pid: u32 = fs::read_to_string(path).ok()?.trim().parse().ok()?;
    let cmdline = fs::read_to_string(format!("/proc/{pid}/cmdline")).ok()?;
    if cmdline.contains("--island") {
        Some(pid)
    } else {
        None
    }
}

pub fn is_island_running() -> bool {
    read_live_island_pid().is_some()
}

pub fn stop_island() -> bool {
    if let Some(pid) = read_live_island_pid() {
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
        clear_island_pid();
        true
    } else {
        clear_island_pid();
        false
    }
}

pub fn start_island() -> Result<(), String> {
    let _ = stop_island();
    let exe = env::current_exe().unwrap_or_else(|_| PathBuf::from("mynitro"));
    let mut cmd = Command::new(exe);
    cmd.arg("--island");
    if env::var_os("DISPLAY").is_some() {
        cmd.env("GDK_BACKEND", "x11");
    }
    cmd.spawn()
        .map_err(|e| format!("Failed to launch Dynamic Island: {e}"))?;
    Ok(())
}
