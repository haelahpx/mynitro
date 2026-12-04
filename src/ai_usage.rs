use serde::Serialize;
use std::env;
use std::fs::{self, File};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

#[derive(Clone, Debug, Default, Serialize)]
pub struct AiToolUsage {
    pub id: &'static str,
    pub name: &'static str,
    pub detected: bool,
    pub active_now: bool,
    pub today_tokens: u64,
    pub total_tokens: u64,
    pub today_sessions: u32,
    pub total_sessions: u32,
    pub last_model: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct AiUsageSummary {
    pub claude: AiToolUsage,
    pub gemini: AiToolUsage,
    pub gpt: AiToolUsage,
    pub total_today_tokens: u64,
    pub total_all_tokens: u64,
}

fn home_dir() -> Option<PathBuf> {
    env::var_os("HOME").map(PathBuf::from)
}

fn is_within(meta: &fs::Metadata, dur: Duration) -> bool {
    meta.modified()
        .ok()
        .and_then(|m| SystemTime::now().duration_since(m).ok())
        .is_some_and(|age| age <= dur)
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

fn scan_claude(home: &Path) -> AiToolUsage {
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

    let day = Duration::from_secs(86_400);
    let recent = Duration::from_secs(600);

    for path in files {
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let is_today = is_within(&meta, day);
        if is_today {
            usage.today_sessions += 1;
        }
        if is_within(&meta, recent) {
            usage.active_now = true;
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
            if is_today && usage.last_model.is_empty() {
                if let Some(m) = extract_str_after(&line, "\"model\":") {
                    usage.last_model = m;
                }
            }
        }
        usage.total_tokens = usage.total_tokens.saturating_add(session_tokens);
        if is_today {
            usage.today_tokens = usage.today_tokens.saturating_add(session_tokens);
        }
    }
    usage
}

fn scan_gpt(home: &Path) -> AiToolUsage {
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

    let day = Duration::from_secs(86_400);
    let recent = Duration::from_secs(600);

    for path in files {
        let Ok(meta) = fs::metadata(&path) else {
            continue;
        };
        let is_today = is_within(&meta, day);
        if is_today {
            usage.today_sessions += 1;
        }
        if is_within(&meta, recent) {
            usage.active_now = true;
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
            if is_today && usage.last_model.is_empty() && line.contains("\"model\":") {
                if let Some(m) = extract_str_after(&line, "\"model\":") {
                    if m.starts_with("gpt") || m.starts_with("o1") || m.starts_with("o3") || m.starts_with("o4") || m.contains("codex") {
                        usage.last_model = m;
                    }
                }
            }
        }
        usage.total_tokens = usage.total_tokens.saturating_add(max_total);
        if is_today {
            usage.today_tokens = usage.today_tokens.saturating_add(max_total);
        }
    }
    usage
}

fn scan_gemini(home: &Path) -> AiToolUsage {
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

    let day = Duration::from_secs(86_400);
    let recent = Duration::from_secs(600);

    // 1. Standard Gemini CLI chat logs (~/.gemini/tmp/*/chats/*.json)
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
        let is_today = is_within(&meta, day);
        if is_today {
            usage.today_sessions += 1;
        }
        if is_within(&meta, recent) {
            usage.active_now = true;
        }
        if let Ok(text) = fs::read_to_string(path) {
            let mut sum = 0u64;
            for part in text.split("\"total\":") .skip(1) {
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
            if is_today {
                usage.today_tokens = usage.today_tokens.saturating_add(sum);
            }
        }
    }

    // 2. Gemini Antigravity CLI sessions (~/.gemini/antigravity-cli/brain/<id>)
    let brain_dir = gemini_root.join("antigravity-cli").join("brain");
    if let Ok(entries) = fs::read_dir(&brain_dir) {
        for entry in entries.flatten() {
            let p = entry.path();
            if !p.is_dir() {
                continue;
            }
            usage.total_sessions += 1;
            let transcript = p.join(".system_generated").join("logs").join("transcript.jsonl");
            let meta_target = if transcript.exists() { &transcript } else { &p };
            let Ok(meta) = fs::metadata(meta_target) else {
                continue;
            };
            let is_today = is_within(&meta, day);
            if is_today {
                usage.today_sessions += 1;
            }
            if is_within(&meta, recent) {
                usage.active_now = true;
            }
            if transcript.exists() {
                // Estimate tokens (~4 chars per token) from transcript size if explicit token counts aren't logged
                let est = meta.len() / 4;
                usage.total_tokens = usage.total_tokens.saturating_add(est);
                if is_today {
                    usage.today_tokens = usage.today_tokens.saturating_add(est);
                }
            }
        }
    }

    usage
}

pub fn collect_ai_usage() -> AiUsageSummary {
    let Some(home) = home_dir() else {
        return AiUsageSummary::default();
    };
    let claude = scan_claude(&home);
    let gemini = scan_gemini(&home);
    let gpt = scan_gpt(&home);
    let total_today_tokens = claude
        .today_tokens
        .saturating_add(gemini.today_tokens)
        .saturating_add(gpt.today_tokens);
    let total_all_tokens = claude
        .total_tokens
        .saturating_add(gemini.total_tokens)
        .saturating_add(gpt.total_tokens);

    AiUsageSummary {
        claude,
        gemini,
        gpt,
        total_today_tokens,
        total_all_tokens,
    }
}
