use crate::config::TopBarConfig;
use serde::Serialize;
use std::env;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

const WINDOW_5H_SECS: u64 = 5 * 3600;
const WINDOW_7D_SECS: u64 = 7 * 86400;

#[derive(Clone, Debug, Default, Serialize)]
pub struct AiToolUsage {
    pub id: &'static str,
    pub name: &'static str,
    pub detected: bool,
    pub active_now: bool,
    pub window_5h_tokens: u64,
    pub window_5h_pct: f32,
    pub window_5h_reset_secs: u64,
    pub weekly_tokens: u64,
    pub weekly_pct: f32,
    pub weekly_reset_secs: u64,
    pub total_tokens: u64,
    pub total_sessions: u32,
    pub last_model: String,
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

fn age_secs(meta: &fs::Metadata) -> Option<u64> {
    meta.modified()
        .ok()
        .and_then(|m| SystemTime::now().duration_since(m).ok())
        .map(|d| d.as_secs())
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

fn extract_u64_after(line: &str, key: &str) -> Option<u64> {
    let idx = line.find(key)?;
    let rest = &line[idx + key.len()..];
    let digits: String = rest
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

fn extract_str_after(line: &str, key: &str) -> Option<String> {
    let idx = line.find(key)?;
    let rest = &line[idx + key.len()..];
    let q1 = rest.find('"')?;
    let after_q1 = &rest[q1 + 1..];
    let q2 = after_q1.find('"')?;
    Some(after_q1[..q2].to_string())
}

fn finalize_quotas(
    usage: &mut AiToolUsage,
    oldest_5h_age: Option<u64>,
    oldest_7d_age: Option<u64>,
    budget_5h_m: f64,
    budget_7d_m: f64,
) {
    let b5 = (budget_5h_m * 1_000_000.0).max(1.0);
    let b7 = (budget_7d_m * 1_000_000.0).max(1.0);
    usage.window_5h_pct = ((usage.window_5h_tokens as f64 / b5) * 100.0).clamp(0.0, 100.0) as f32;
    usage.weekly_pct = ((usage.weekly_tokens as f64 / b7) * 100.0).clamp(0.0, 100.0) as f32;

    usage.window_5h_reset_secs = oldest_5h_age
        .map(|age| WINDOW_5H_SECS.saturating_sub(age))
        .unwrap_or(0);
    usage.weekly_reset_secs = oldest_7d_age
        .map(|age| WINDOW_7D_SECS.saturating_sub(age))
        .unwrap_or(0);
}

fn scan_claude(home: &Path, cfg: &TopBarConfig) -> AiToolUsage {
    let mut usage = AiToolUsage {
        id: "claude",
        name: "Claude Code",
        ..Default::default()
    };
    let root = home.join(".claude").join("projects");
    if !root.exists() {
        return usage;
    }
    usage.detected = true;

    let mut files = Vec::new();
    collect_files(&root, "jsonl", 3, &mut files);
    usage.total_sessions = files.len() as u32;

    let mut oldest_5h: Option<u64> = None;
    let mut oldest_7d: Option<u64> = None;

    for path in files {
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let age = age_secs(&meta).unwrap_or(u64::MAX);
        let in_5h = age <= WINDOW_5H_SECS;
        let in_7d = age <= WINDOW_7D_SECS;
        if age <= 600 {
            usage.active_now = true;
        }
        if in_5h {
            oldest_5h = Some(oldest_5h.map_or(age, |o| o.max(age)));
        }
        if in_7d {
            oldest_7d = Some(oldest_7d.map_or(age, |o| o.max(age)));
        }

        let Ok(file) = File::open(&path) else {
            continue;
        };
        let mut session_tokens = 0u64;
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if !line.contains("\"input_tokens\"") {
                continue;
            }
            let inp = extract_u64_after(&line, "\"input_tokens\":").unwrap_or(0);
            let out = extract_u64_after(&line, "\"output_tokens\":").unwrap_or(0);
            let cache = extract_u64_after(&line, "\"cache_read_input_tokens\":").unwrap_or(0);
            session_tokens = session_tokens.saturating_add(inp + out + cache);
            if in_7d && usage.last_model.is_empty() {
                if let Some(m) = extract_str_after(&line, "\"model\":") {
                    usage.last_model = m;
                }
            }
        }
        usage.total_tokens = usage.total_tokens.saturating_add(session_tokens);
        if in_5h {
            usage.window_5h_tokens = usage.window_5h_tokens.saturating_add(session_tokens);
        }
        if in_7d {
            usage.weekly_tokens = usage.weekly_tokens.saturating_add(session_tokens);
        }
    }

    finalize_quotas(
        &mut usage,
        oldest_5h,
        oldest_7d,
        cfg.claude_5h_budget_m,
        cfg.claude_weekly_budget_m,
    );
    usage
}

fn scan_gpt(home: &Path, cfg: &TopBarConfig) -> AiToolUsage {
    let mut usage = AiToolUsage {
        id: "gpt",
        name: "GPT / Codex",
        ..Default::default()
    };
    let root = home.join(".codex").join("sessions");
    if !root.exists() {
        return usage;
    }
    usage.detected = true;

    let mut files = Vec::new();
    collect_files(&root, "jsonl", 5, &mut files);
    usage.total_sessions = files.len() as u32;

    let mut oldest_5h: Option<u64> = None;
    let mut oldest_7d: Option<u64> = None;

    for path in files {
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let age = age_secs(&meta).unwrap_or(u64::MAX);
        let in_5h = age <= WINDOW_5H_SECS;
        let in_7d = age <= WINDOW_7D_SECS;
        if age <= 600 {
            usage.active_now = true;
        }
        if in_5h {
            oldest_5h = Some(oldest_5h.map_or(age, |o| o.max(age)));
        }
        if in_7d {
            oldest_7d = Some(oldest_7d.map_or(age, |o| o.max(age)));
        }

        let Ok(file) = File::open(&path) else {
            continue;
        };
        let mut max_total = 0u64;
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if line.contains("\"token_count\"") {
                if let Some(tot) = extract_u64_after(&line, "\"total_tokens\":") {
                    if tot > max_total {
                        max_total = tot;
                    }
                }
            }
            if in_7d && usage.last_model.is_empty() && line.contains("\"model\":") {
                if let Some(m) = extract_str_after(&line, "\"model\":") {
                    if m.starts_with("gpt")
                        || m.starts_with("o1")
                        || m.starts_with("o3")
                        || m.starts_with("o4")
                        || m.contains("codex")
                    {
                        usage.last_model = m;
                    }
                }
            }
        }
        usage.total_tokens = usage.total_tokens.saturating_add(max_total);
        if in_5h {
            usage.window_5h_tokens = usage.window_5h_tokens.saturating_add(max_total);
        }
        if in_7d {
            usage.weekly_tokens = usage.weekly_tokens.saturating_add(max_total);
        }
    }

    finalize_quotas(
        &mut usage,
        oldest_5h,
        oldest_7d,
        cfg.gpt_5h_budget_m,
        cfg.gpt_weekly_budget_m,
    );
    usage
}

fn scan_gemini(home: &Path, cfg: &TopBarConfig) -> AiToolUsage {
    let mut usage = AiToolUsage {
        id: "gemini",
        name: "Gemini CLI",
        ..Default::default()
    };
    let gemini_root = home.join(".gemini");
    if !gemini_root.exists() {
        return usage;
    }
    usage.detected = true;

    let mut oldest_5h: Option<u64> = None;
    let mut oldest_7d: Option<u64> = None;

    // 1. Standard Gemini CLI chat logs
    let mut chat_files = Vec::new();
    collect_files(&gemini_root.join("tmp"), "json", 4, &mut chat_files);
    for path in &chat_files {
        if !path.to_string_lossy().contains("chats") {
            continue;
        }
        usage.total_sessions += 1;
        let Ok(meta) = fs::metadata(path) else {
            continue;
        };
        let age = age_secs(&meta).unwrap_or(u64::MAX);
        let in_5h = age <= WINDOW_5H_SECS;
        let in_7d = age <= WINDOW_7D_SECS;
        if age <= 600 {
            usage.active_now = true;
        }
        if in_5h {
            oldest_5h = Some(oldest_5h.map_or(age, |o| o.max(age)));
        }
        if in_7d {
            oldest_7d = Some(oldest_7d.map_or(age, |o| o.max(age)));
        }

        if let Ok(text) = fs::read_to_string(path) {
            let mut sum = 0u64;
            for part in text.split("\"total\":").skip(1) {
                let digits: String = part
                    .chars()
                    .skip_while(|c| !c.is_ascii_digit())
                    .take_while(|c| c.is_ascii_digit())
                    .collect();
                if let Ok(v) = digits.parse::<u64>() {
                    sum = sum.saturating_add(v);
                }
            }
            usage.total_tokens = usage.total_tokens.saturating_add(sum);
            if in_5h {
                usage.window_5h_tokens = usage.window_5h_tokens.saturating_add(sum);
            }
            if in_7d {
                usage.weekly_tokens = usage.weekly_tokens.saturating_add(sum);
            }
        }
    }

    // 2. Gemini Antigravity CLI sessions
    let brain_dir = gemini_root.join("antigravity-cli").join("brain");
    if let Ok(entries) = fs::read_dir(&brain_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            usage.total_sessions += 1;
            let transcript = p
                .join(".system_generated")
                .join("logs")
                .join("transcript.jsonl");
            let meta_target = if transcript.exists() { &transcript } else { &p };
            let Ok(meta) = fs::metadata(meta_target) else {
                continue;
            };
            let age = age_secs(&meta).unwrap_or(u64::MAX);
            let in_5h = age <= WINDOW_5H_SECS;
            let in_7d = age <= WINDOW_7D_SECS;
            if age <= 600 {
                usage.active_now = true;
            }
            if in_5h {
                oldest_5h = Some(oldest_5h.map_or(age, |o| o.max(age)));
            }
            if in_7d {
                oldest_7d = Some(oldest_7d.map_or(age, |o| o.max(age)));
            }
            if transcript.exists() {
                let est = meta.len() / 4;
                usage.total_tokens = usage.total_tokens.saturating_add(est);
                if in_5h {
                    usage.window_5h_tokens = usage.window_5h_tokens.saturating_add(est);
                }
                if in_7d {
                    usage.weekly_tokens = usage.weekly_tokens.saturating_add(est);
                }
            }
        }
    }

    finalize_quotas(
        &mut usage,
        oldest_5h,
        oldest_7d,
        cfg.gemini_5h_budget_m,
        cfg.gemini_weekly_budget_m,
    );
    usage
}

pub fn collect_ai_usage(cfg: &TopBarConfig) -> AiUsageSummary {
    let Some(home) = home_dir() else {
        return AiUsageSummary::default();
    };
    AiUsageSummary {
        claude: scan_claude(&home, cfg),
        gemini: scan_gemini(&home, cfg),
        gpt: scan_gpt(&home, cfg),
    }
}
