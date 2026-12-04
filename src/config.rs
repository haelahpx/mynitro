use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

pub const DAEMON_PORT: u16 = 48765;
pub const GNOME_EXT_UUID: &str = "mynitro@haelahpx";

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct TopBarConfig {
    /// "left" | "center" | "right"
    pub bar_position: String,
    pub show_lyrics: bool,
    pub show_ai: bool,
    pub show_temp: bool,
    pub max_lyric_chars: usize,
    pub show_claude: bool,
    pub show_gemini: bool,
    pub show_gpt: bool,
    /// Configurable 5-hour & weekly token budgets (in millions of tokens)
    pub claude_5h_budget_m: f64,
    pub claude_weekly_budget_m: f64,
    pub gemini_5h_budget_m: f64,
    pub gemini_weekly_budget_m: f64,
    pub gpt_5h_budget_m: f64,
    pub gpt_weekly_budget_m: f64,
}

impl Default for TopBarConfig {
    fn default() -> Self {
        Self {
            bar_position: "center".to_string(),
            show_lyrics: true,
            show_ai: true,
            show_temp: true,
            max_lyric_chars: 52,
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

impl TopBarConfig {
    pub fn sanitized(mut self) -> Self {
        if !["left", "center", "right"].contains(&self.bar_position.as_str()) {
            self.bar_position = "center".to_string();
        }
        self.max_lyric_chars = self.max_lyric_chars.clamp(24, 90);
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

pub fn load_config() -> TopBarConfig {
    let Some(path) = config_path() else {
        return TopBarConfig::default();
    };
    let Ok(text) = fs::read_to_string(path) else {
        return TopBarConfig::default();
    };
    serde_json::from_str::<TopBarConfig>(&text)
        .map(TopBarConfig::sanitized)
        .unwrap_or_default()
}

pub fn save_config(cfg: &TopBarConfig) -> Result<(), String> {
    let path = config_path().ok_or_else(|| "Unable to determine config directory".to_string())?;
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| format!("Failed to create config dir: {e}"))?;
    }
    let json =
        serde_json::to_string_pretty(cfg).map_err(|e| format!("Serialization error: {e}"))?;
    fs::write(path, json).map_err(|e| format!("Failed to write config: {e}"))
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct ExtensionStatus {
    pub installed: bool,
    pub enabled: bool,
    pub daemon_active: bool,
}

pub fn check_extension_status() -> ExtensionStatus {
    let installed = env::var_os("HOME")
        .map(|h| {
            PathBuf::from(h)
                .join(".local/share/gnome-shell/extensions")
                .join(GNOME_EXT_UUID)
                .join("extension.js")
                .exists()
        })
        .unwrap_or(false);

    let enabled = Command::new("gnome-extensions")
        .args(["info", GNOME_EXT_UUID])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| {
            let s = String::from_utf8_lossy(&o.stdout);
            s.contains("State: ACTIVE") || s.contains("State: ENABLED") || s.contains("Enabled: Yes")
        })
        .unwrap_or(false);

    let daemon_active = std::net::TcpStream::connect(("127.0.0.1", DAEMON_PORT)).is_ok();

    ExtensionStatus {
        installed,
        enabled,
        daemon_active,
    }
}

pub fn set_extension_enabled(enable: bool) -> Result<(), String> {
    let action = if enable { "enable" } else { "disable" };
    let out = Command::new("gnome-extensions")
        .args([action, GNOME_EXT_UUID])
        .output()
        .map_err(|e| format!("gnome-extensions failed: {e}"))?;
    if out.status.success() {
        if enable {
            let _ = Command::new("systemctl")
                .args(["--user", "start", "mynitro-daemon.service"])
                .output();
        }
        Ok(())
    } else {
        let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
        Err(if err.is_empty() {
            format!("Failed to {action} GNOME extension (log out/in once if freshly installed).")
        } else {
            err
        })
    }
}
