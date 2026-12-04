use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct MonitorInfo {
    pub index: usize,
    pub name: String,
    pub width: i32,
    pub height: i32,
    pub primary: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct IslandConfig {
    /// "top-center" | "top-left" | "top-right" | "bottom-center" | "bottom-left" | "bottom-right"
    pub position: String,
    /// "primary" | "all" | "0" | "1" | ...
    pub monitor: String,
    /// Vertical offset in px from top/bottom edge (0 = flush at very top edge)
    pub offset_y: i32,
    /// Horizontal offset in px (can be negative or positive for fine manual positioning)
    pub offset_x: i32,
    /// Pill width in px (420..760)
    pub width: i32,
    /// Background opacity percentage (65..100)
    pub opacity: u8,
    /// "auto" | "lyrics" | "ai"
    pub mode: String,
    pub auto_hide_idle: bool,
    pub show_controls: bool,
    pub show_claude: bool,
    pub show_gemini: bool,
    pub show_gpt: bool,
    /// Configurable 5-hour & weekly token budgets (in millions of tokens) for ring percentages
    pub claude_5h_budget_m: f64,
    pub claude_weekly_budget_m: f64,
    pub gemini_5h_budget_m: f64,
    pub gemini_weekly_budget_m: f64,
    pub gpt_5h_budget_m: f64,
    pub gpt_weekly_budget_m: f64,
}

impl Default for IslandConfig {
    fn default() -> Self {
        Self {
            position: "top-center".to_string(),
            monitor: "primary".to_string(),
            offset_y: 2,
            offset_x: 0,
            width: 540,
            opacity: 94,
            mode: "auto".to_string(),
            auto_hide_idle: false,
            show_controls: true,
            show_claude: true,
            show_gemini: true,
            show_gpt: true,
            claude_5h_budget_m: 15.0,
            claude_weekly_budget_m: 100.0,
            gemini_5h_budget_m: 15.0,
            gemini_weekly_budget_m: 100.0,
            gpt_5h_budget_m: 15.0,
            gpt_weekly_budget_m: 100.0,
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
        if self.monitor != "primary" && self.monitor != "all" && self.monitor.parse::<usize>().is_err() {
            self.monitor = "primary".to_string();
        }
        if !["auto", "lyrics", "ai"].contains(&self.mode.as_str()) {
            self.mode = "auto".to_string();
        }
        self.offset_y = self.offset_y.clamp(-20, 1200);
        self.offset_x = self.offset_x.clamp(-1600, 1600);
        self.width = self.width.clamp(420, 760);
        self.opacity = self.opacity.clamp(65, 100);
        self.claude_5h_budget_m = self.claude_5h_budget_m.clamp(0.5, 500.0);
        self.claude_weekly_budget_m = self.claude_weekly_budget_m.clamp(1.0, 2000.0);
        self.gemini_5h_budget_m = self.gemini_5h_budget_m.clamp(0.5, 500.0);
        self.gemini_weekly_budget_m = self.gemini_weekly_budget_m.clamp(1.0, 2000.0);
        self.gpt_5h_budget_m = self.gpt_5h_budget_m.clamp(0.5, 500.0);
        self.gpt_weekly_budget_m = self.gpt_weekly_budget_m.clamp(1.0, 2000.0);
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

pub fn list_monitors() -> Vec<MonitorInfo> {
    let mut out_list = Vec::new();
    if let Ok(out) = Command::new("xrandr").arg("--listmonitors").output() {
        if out.status.success() {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines().skip(1) {
                let parts: Vec<&str> = line.split_whitespace().collect();
                if parts.len() < 4 {
                    continue;
                }
                let index = parts[0].trim_end_matches(':').parse::<usize>().unwrap_or(out_list.len());
                let primary = parts[1].contains('*');
                let name = parts[3].to_string();
                // Parse W/mmxH/mm+X+Y
                let geom = parts[2];
                let (w, h) = geom
                    .split_once('x')
                    .map(|(ws, rest)| {
                        let w = ws.split('/').next().and_then(|s| s.parse().ok()).unwrap_or(1920);
                        let h = rest.split('/').next().and_then(|s| s.parse().ok()).unwrap_or(1080);
                        (w, h)
                    })
                    .unwrap_or((1920, 1080));
                out_list.push(MonitorInfo {
                    index,
                    name,
                    width: w,
                    height: h,
                    primary,
                });
            }
        }
    }
    if out_list.is_empty() {
        out_list.push(MonitorInfo {
            index: 0,
            name: "Primary".to_string(),
            width: 1920,
            height: 1080,
            primary: true,
        });
    }
    out_list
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
