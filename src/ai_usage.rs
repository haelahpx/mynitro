use serde::Serialize;
use serde_json::Value;
use std::env;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Debug, Default, Serialize)]
pub struct AiToolUsage {
    pub id: &'static str,
    pub name: &'static str,
    /// True only when real server-side subscription/quota data is available
    pub enabled: bool,
    /// e.g. "Active", "Pro", "No Subscription", "Session Expired"
    pub status_label: String,
    /// Remaining percentage (0..100) for the 5-hour rolling window
    pub window_5h_remaining_pct: f32,
    pub window_5h_reset_secs: u64,
    /// Remaining percentage (0..100) for the weekly rolling window
    pub weekly_remaining_pct: f32,
    pub weekly_reset_secs: u64,
    pub plan: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct AiUsageSummary {
    pub claude: AiToolUsage,
    pub gemini: AiToolUsage,
    pub gpt: AiToolUsage,
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Parses ISO-8601 UTC timestamp like "2026-12-10T12:13:33Z" into seconds remaining from now.
fn iso_to_reset_secs(iso: &str) -> u64 {
    let trimmed = iso.trim();
    if trimmed.is_empty() || trimmed.starts_with("1970-01-01") {
        return 0;
    }
    // Parse YYYY-MM-DDTHH:MM:SS
    let clean = trimmed.trim_end_matches('Z');
    let Some((date_s, time_s)) = clean.split_once('T') else {
        return 0;
    };
    let d: Vec<i64> = date_s.split('-').filter_map(|p| p.parse().ok()).collect();
    let time_no_frac = time_s.split('.').next().unwrap_or(time_s);
    let time_no_tz = time_no_frac
        .split('+')
        .next()
        .unwrap_or(time_no_frac)
        .split('-')
        .next()
        .unwrap_or(time_no_frac);
    let t: Vec<i64> = time_no_tz.split(':').filter_map(|p| p.parse().ok()).collect();
    if d.len() != 3 || t.len() < 2 {
        return 0;
    }
    let epoch = ymd_hms_to_unix(d[0], d[1], d[2], t[0], t[1], *t.get(2).unwrap_or(&0));
    let diff = epoch - now_unix_secs();
    if diff > 0 { diff as u64 } else { 0 }
}

/// Howard Hinnant civil-from-days inverse: converts UTC Y-M-D H:M:S to Unix timestamp.
fn ymd_hms_to_unix(y: i64, m: i64, d: i64, hh: i64, mm: i64, ss: i64) -> i64 {
    let y_adj = if m <= 2 { y - 1 } else { y };
    let era = if y_adj >= 0 { y_adj } else { y_adj - 399 } / 400;
    let yoe = y_adj - era * 400;
    let mp = if m > 2 { m - 3 } else { m + 9 };
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146097 + doe - 719468;
    days * 86400 + hh * 3600 + mm * 60 + ss
}

fn find_agy_bin(home: &Path) -> Option<PathBuf> {
    let local = home.join(".local/bin/agy");
    if local.exists() {
        return Some(local);
    }
    let gemini_bin = home.join(".gemini/bin/agy");
    if gemini_bin.exists() {
        return Some(gemini_bin);
    }
    if Command::new("agy").arg("--help").output().is_ok() {
        return Some(PathBuf::from("agy"));
    }
    None
}

fn fetch_gemini_agy(home: &Path) -> AiToolUsage {
    let mut usage = AiToolUsage {
        id: "gemini",
        name: "Gemini",
        enabled: false,
        status_label: "No Subscription".to_string(),
        ..Default::default()
    };

    let Some(agy_bin) = find_agy_bin(home) else {
        return usage;
    };

    let Ok(out) = Command::new(agy_bin).args(["usage", "--json"]).output() else {
        return usage;
    };
    if !out.status.success() {
        usage.status_label = "Not Signed In".to_string();
        return usage;
    }

    let Ok(val) = serde_json::from_slice::<Value>(&out.stdout) else {
        return usage;
    };
    let Some(groups) = val
        .pointer("/command/data/groups")
        .and_then(|v| v.as_array())
    else {
        return usage;
    };

    for group in groups {
        let gname = group.get("name").and_then(|v| v.as_str()).unwrap_or("");
        if !gname.to_lowercase().contains("gemini") {
            continue;
        }
        if let Some(buckets) = group.get("buckets").and_then(|v| v.as_array()) {
            let mut found_any = false;
            for b in buckets {
                let win = b.get("window").and_then(|v| v.as_str()).unwrap_or("");
                let rem = b
                    .get("remaining_fraction")
                    .and_then(|v| v.as_f64())
                    .map(|f| (f * 100.0).clamp(0.0, 100.0) as f32);
                let reset_secs = b
                    .get("reset_time")
                    .and_then(|v| v.as_str())
                    .map(iso_to_reset_secs)
                    .unwrap_or(0);

                if let Some(pct) = rem {
                    found_any = true;
                    if win == "5h" {
                        usage.window_5h_remaining_pct = pct;
                        usage.window_5h_reset_secs = reset_secs;
                    } else if win == "weekly" {
                        usage.weekly_remaining_pct = pct;
                        usage.weekly_reset_secs = reset_secs;
                    }
                }
            }
            if found_any {
                usage.enabled = true;
                usage.status_label = "Active".to_string();
                usage.plan = "Antigravity".to_string();
                return usage;
            }
        }
    }

    usage
}

fn fetch_claude_oauth(home: &Path) -> AiToolUsage {
    let mut usage = AiToolUsage {
        id: "claude",
        name: "Claude Code",
        enabled: false,
        status_label: "No Subscription".to_string(),
        ..Default::default()
    };

    let creds_path = home.join(".claude").join(".credentials.json");
    let Ok(text) = fs::read_to_string(&creds_path) else {
        return usage;
    };
    let Ok(creds) = serde_json::from_str::<Value>(&text) else {
        return usage;
    };
    let Some(oauth) = creds.get("claudeAiOauth") else {
        return usage;
    };
    let Some(token) = oauth.get("accessToken").and_then(|v| v.as_str()) else {
        return usage;
    };
    let sub_type = oauth
        .get("subscriptionType")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let Ok(out) = Command::new("curl")
        .args([
            "-s",
            "--max-time",
            "5",
            "-w",
            "\n%{http_code}",
            "-H",
            &format!("Authorization: Bearer {token}"),
            "-H",
            "anthropic-beta: oauth-2025-04-20",
            "-H",
            "User-Agent: claude-code/2.0",
            "https://api.anthropic.com/api/oauth/usage",
        ])
        .output()
    else {
        return usage;
    };

    let full = String::from_utf8_lossy(&out.stdout);
    let (body, code_str) = full.rsplit_once('\n').unwrap_or((&full, "0"));
    let status_code: u16 = code_str.trim().parse().unwrap_or(0);

    if status_code == 401 || status_code == 403 {
        usage.status_label = if sub_type.is_empty() {
            "Session Expired".to_string()
        } else {
            format!("{} · token expired, open Claude Code to refresh", sub_type.to_uppercase())
        };
        usage.plan = sub_type;
        return usage;
    }
    if status_code != 200 {
        usage.status_label = "Unavailable".to_string();
        return usage;
    }

    let Ok(val) = serde_json::from_str::<Value>(body) else {
        return usage;
    };

    let five_h = val.get("five_hour");
    let seven_d = val.get("seven_day");
    if five_h.is_none() && seven_d.is_none() {
        return usage;
    }

    if let Some(fh) = five_h {
        let used = fh.get("utilization").and_then(|v| v.as_f64()).unwrap_or(0.0);
        usage.window_5h_remaining_pct = (100.0 - used).clamp(0.0, 100.0) as f32;
        usage.window_5h_reset_secs = fh
            .get("resets_at")
            .and_then(|v| v.as_str())
            .map(iso_to_reset_secs)
            .unwrap_or(0);
    }
    if let Some(sd) = seven_d {
        let used = sd.get("utilization").and_then(|v| v.as_f64()).unwrap_or(0.0);
        usage.weekly_remaining_pct = (100.0 - used).clamp(0.0, 100.0) as f32;
        usage.weekly_reset_secs = sd
            .get("resets_at")
            .and_then(|v| v.as_str())
            .map(iso_to_reset_secs)
            .unwrap_or(0);
    }

    usage.enabled = true;
    usage.status_label = if sub_type.is_empty() {
        "Active".to_string()
    } else {
        sub_type.to_uppercase()
    };
    usage.plan = sub_type;
    usage
}

fn collect_files(dir: &Path, ext: &str, max_depth: usize, out: &mut Vec<PathBuf>) {
    if max_depth == 0 {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_files(&p, ext, max_depth - 1, out);
        } else if p.extension().and_then(|s| s.to_str()) == Some(ext) {
            out.push(p);
        }
    }
}

fn fetch_gpt_codex(home: &Path) -> AiToolUsage {
    let mut usage = AiToolUsage {
        id: "gpt",
        name: "GPT / Codex",
        enabled: false,
        status_label: "No Subscription".to_string(),
        ..Default::default()
    };

    let root = home.join(".codex").join("sessions");
    if !root.exists() {
        return usage;
    }

    let mut files = Vec::new();
    collect_files(&root, "jsonl", 5, &mut files);
    files.sort_by_key(|p| {
        fs::metadata(p)
            .and_then(|m| m.modified())
            .unwrap_or(UNIX_EPOCH)
    });

    // Inspect newest session file for real server-returned rate_limits
    let Some(newest) = files.last() else {
        return usage;
    };
    let Ok(file) = File::open(newest) else {
        return usage;
    };

    let mut latest_rl: Option<Value> = None;
    for line in BufReader::new(file).lines().map_while(Result::ok) {
        if !line.contains("\"rate_limits\"") {
            continue;
        }
        if let Ok(val) = serde_json::from_str::<Value>(&line) {
            if let Some(rl) = val.pointer("/payload/rate_limits") {
                if !rl.is_null() {
                    latest_rl = Some(rl.clone());
                }
            }
        }
    }

    let Some(rl) = latest_rl else {
        return usage;
    };

    let plan = rl
        .get("plan_type")
        .and_then(|v| v.as_str())
        .unwrap_or("free")
        .to_string();

    let primary = rl.get("primary").filter(|v| !v.is_null());
    let secondary = rl.get("secondary").filter(|v| !v.is_null());

    if plan.eq_ignore_ascii_case("free") || (primary.is_none() && secondary.is_none()) {
        usage.status_label = "No Subscription".to_string();
        usage.plan = plan;
        return usage;
    }

    let now = now_unix_secs();
    if let Some(p) = primary {
        let used = p.get("used_percent").and_then(|v| v.as_f64()).unwrap_or(0.0);
        usage.window_5h_remaining_pct = (100.0 - used).clamp(0.0, 100.0) as f32;
        let resets_at = p.get("resets_at").and_then(|v| v.as_i64()).unwrap_or(0);
        usage.window_5h_reset_secs = if resets_at > now {
            (resets_at - now) as u64
        } else {
            0
        };
    }
    if let Some(s) = secondary {
        let used = s.get("used_percent").and_then(|v| v.as_f64()).unwrap_or(0.0);
        usage.weekly_remaining_pct = (100.0 - used).clamp(0.0, 100.0) as f32;
        let resets_at = s.get("resets_at").and_then(|v| v.as_i64()).unwrap_or(0);
        usage.weekly_reset_secs = if resets_at > now {
            (resets_at - now) as u64
        } else {
            0
        };
    }

    usage.enabled = true;
    usage.status_label = plan.to_uppercase();
    usage.plan = plan;
    usage
}

pub fn collect_ai_usage() -> AiUsageSummary {
    let Some(home) = home_dir() else {
        return AiUsageSummary::default();
    };
    AiUsageSummary {
        claude: fetch_claude_oauth(&home),
        gemini: fetch_gemini_agy(&home),
        gpt: fetch_gpt_codex(&home),
    }
}
