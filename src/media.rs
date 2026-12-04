use serde::Serialize;
use serde_json::Value;
use std::collections::HashMap;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone, Debug, Default, Serialize)]
pub struct LyricLine {
    pub time: f64,
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct MediaState {
    pub active: bool,
    pub status: String, // "Playing" | "Paused" | "Stopped"
    pub player: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub position_sec: f64,
    pub length_sec: f64,
    pub current_lyric: String,
    pub next_lyric: String,
    pub has_lyrics: bool,
    pub lyrics_loading: bool,
    pub is_synced: bool,
    pub current_line_index: Option<usize>,
    pub lyrics_lines: Vec<LyricLine>,
}

#[derive(Clone, Debug)]
struct LyricsCacheEntry {
    synced: Vec<(f64, String)>,
    plain: Vec<String>,
    loading: bool,
}

pub struct MediaTracker {
    cache: Arc<Mutex<HashMap<String, LyricsCacheEntry>>>,
    active_bus_name: Arc<Mutex<Option<String>>>,
}

impl MediaTracker {
    pub fn new() -> Self {
        Self {
            cache: Arc::new(Mutex::new(HashMap::new())),
            active_bus_name: Arc::new(Mutex::new(None)),
        }
    }

    pub fn poll(&self) -> MediaState {
        let players = list_mpris_players();
        if players.is_empty() {
            if let Ok(mut b) = self.active_bus_name.lock() {
                *b = None;
            }
            return MediaState::default();
        }

        // Prefer Playing, then Paused with non-empty title
        let mut best: Option<(String, MediaState)> = None;
        for bus_name in players {
            if let Some(st) = query_player(&bus_name) {
                let is_playing = st.status == "Playing";
                let has_title = !st.title.is_empty();
                if is_playing && has_title {
                    best = Some((bus_name, st));
                    break;
                }
                if best.is_none() && has_title {
                    best = Some((bus_name, st));
                }
            }
        }

        let Some((bus_name, mut state)) = best else {
            return MediaState::default();
        };

        if let Ok(mut b) = self.active_bus_name.lock() {
            *b = Some(bus_name);
        }

        state.active = state.status == "Playing" || state.status == "Paused";

        // Match or trigger lyrics fetch
        if !state.title.is_empty() {
            let key = format!("{}||{}", state.artist.to_lowercase(), state.title.to_lowercase());
            let mut need_fetch = false;

            if let Ok(mut map) = self.cache.lock() {
                if let Some(entry) = map.get(&key) {
                    state.lyrics_loading = entry.loading;
                    if !entry.synced.is_empty() {
                        state.has_lyrics = true;
                        state.is_synced = true;
                        let (idx_opt, cur, nxt) = pick_synced_line(&entry.synced, state.position_sec);
                        state.current_line_index = idx_opt;
                        state.current_lyric = cur;
                        state.next_lyric = nxt;
                        state.lyrics_lines = entry
                            .synced
                            .iter()
                            .map(|(t, s)| LyricLine {
                                time: *t,
                                text: s.clone(),
                            })
                            .collect();
                    } else if !entry.plain.is_empty() {
                        state.has_lyrics = true;
                        state.is_synced = false;
                        let idx = if state.length_sec > 1.0 {
                            ((state.position_sec / state.length_sec) * entry.plain.len() as f64)
                                .floor() as usize
                        } else {
                            0
                        };
                        let i = idx.min(entry.plain.len().saturating_sub(1));
                        state.current_line_index = Some(i);
                        state.current_lyric = entry.plain[i].clone();
                        state.next_lyric = entry.plain.get(i + 1).cloned().unwrap_or_default();
                        state.lyrics_lines = entry
                            .plain
                            .iter()
                            .enumerate()
                            .map(|(k, s)| LyricLine {
                                time: k as f64,
                                text: s.clone(),
                            })
                            .collect();
                    }
                } else {
                    map.insert(
                        key.clone(),
                        LyricsCacheEntry {
                            synced: Vec::new(),
                            plain: Vec::new(),
                            loading: true,
                        },
                    );
                    state.lyrics_loading = true;
                    need_fetch = true;
                }
            }

            if need_fetch {
                let cache = Arc::clone(&self.cache);
                let title = state.title.clone();
                let artist = state.artist.clone();
                let duration = state.length_sec.round() as u64;
                thread::spawn(move || {
                    let fetched = fetch_lrclib(&title, &artist, duration);
                    if let Ok(mut map) = cache.lock() {
                        // Keep lyrics cache bounded to 6 recent tracks to minimize RAM
                        if map.len() >= 6 {
                            map.clear();
                        }
                        map.insert(key, fetched);
                    }
                });
            }
        }

        state
    }

    pub fn control(&self, action: &str) -> Result<(), String> {
        let method = match action {
            "play_pause" => "PlayPause",
            "next" => "Next",
            "previous" => "Previous",
            _ => return Err("Unsupported media action".to_string()),
        };
        let bus = self
            .active_bus_name
            .lock()
            .ok()
            .and_then(|g| g.clone())
            .ok_or_else(|| "No active media player".to_string())?;

        let out = Command::new("busctl")
            .args([
                "--user",
                "call",
                &bus,
                "/org/mpris/MediaPlayer2",
                "org.mpris.MediaPlayer2.Player",
                method,
            ])
            .output()
            .map_err(|e| format!("busctl failed: {e}"))?;

        if out.status.success() {
            Ok(())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }
}

fn list_mpris_players() -> Vec<String> {
    let Ok(out) = Command::new("busctl")
        .args(["--user", "list", "--no-legend"])
        .output()
    else {
        return Vec::new();
    };
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let name = line.split_whitespace().next()?;
            if name.starts_with("org.mpris.MediaPlayer2.") {
                Some(name.to_string())
            } else {
                None
            }
        })
        .collect()
}

fn busctl_prop_json(bus: &str, prop: &str) -> Option<Value> {
    let out = Command::new("busctl")
        .args([
            "--user",
            "--json=short",
            "get-property",
            bus,
            "/org/mpris/MediaPlayer2",
            "org.mpris.MediaPlayer2.Player",
            prop,
        ])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let val: Value = serde_json::from_slice(&out.stdout).ok()?;
    val.get("data").cloned()
}

fn query_player(bus: &str) -> Option<MediaState> {
    let status = busctl_prop_json(bus, "PlaybackStatus")?
        .as_str()?
        .to_string();
    let meta = busctl_prop_json(bus, "Metadata")?;
    let pos_us = busctl_prop_json(bus, "Position")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0);

    let title = meta
        .get("xesam:title")
        .and_then(|v| v.get("data"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    let artist = meta
        .get("xesam:artist")
        .and_then(|v| v.get("data"))
        .and_then(|v| v.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();

    let album = meta
        .get("xesam:album")
        .and_then(|v| v.get("data"))
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();

    let len_us = meta
        .get("mpris:length")
        .and_then(|v| v.get("data"))
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0);

    let short_player = bus
        .strip_prefix("org.mpris.MediaPlayer2.")
        .unwrap_or(bus)
        .split('.')
        .next()
        .unwrap_or("Player")
        .to_string();

    Some(MediaState {
        active: status == "Playing" || status == "Paused",
        status,
        player: short_player,
        title,
        artist,
        album,
        position_sec: pos_us as f64 / 1_000_000.0,
        length_sec: len_us as f64 / 1_000_000.0,
        ..Default::default()
    })
}

fn clean_title(raw: &str) -> String {
    let mut s = raw.to_string();
    for suffix in [
        " (Official Video)",
        " (Official Music Video)",
        " (Official Audio)",
        " [Official Video]",
        " [Official Music Video]",
        " (Lyrics)",
        " [Lyrics]",
        " - Topic",
    ] {
        if let Some(idx) = s.to_lowercase().find(&suffix.to_lowercase()) {
            s.truncate(idx);
        }
    }
    s.trim().to_string()
}

fn fetch_lrclib(title: &str, artist: &str, duration: u64) -> LyricsCacheEntry {
    let cleaned_title = clean_title(title);
    let cleaned_artist = artist.replace(" - Topic", "").trim().to_string();

    // 1. Exact get
    let mut cmd = Command::new("curl");
    cmd.args([
        "-sG",
        "--max-time",
        "6",
        "-H",
        "User-Agent: MyNitro/1.0 (https://github.com/haelahpx/mynitro)",
        "https://lrclib.net/api/get",
        "--data-urlencode",
        &format!("track_name={cleaned_title}"),
    ]);
    if !cleaned_artist.is_empty() {
        cmd.args(["--data-urlencode", &format!("artist_name={cleaned_artist}")]);
    }
    if duration > 0 {
        cmd.args(["--data-urlencode", &format!("duration={duration}")]);
    }

    if let Ok(out) = cmd.output() {
        if out.status.success() {
            if let Ok(val) = serde_json::from_slice::<Value>(&out.stdout) {
                let entry = parse_lrclib_object(&val);
                if !entry.synced.is_empty() || !entry.plain.is_empty() {
                    return entry;
                }
            }
        }
    }

    // 2. Fallback search
    let q = if cleaned_artist.is_empty() {
        cleaned_title
    } else {
        format!("{cleaned_artist} {cleaned_title}")
    };
    if let Ok(out) = Command::new("curl")
        .args([
            "-sG",
            "--max-time",
            "6",
            "-H",
            "User-Agent: MyNitro/1.0 (https://github.com/haelahpx/mynitro)",
            "https://lrclib.net/api/search",
            "--data-urlencode",
            &format!("q={q}"),
        ])
        .output()
    {
        if out.status.success() {
            if let Ok(Value::Array(arr)) = serde_json::from_slice::<Value>(&out.stdout) {
                for item in &arr {
                    let entry = parse_lrclib_object(item);
                    if !entry.synced.is_empty() {
                        return entry;
                    }
                }
                if let Some(first) = arr.first() {
                    return parse_lrclib_object(first);
                }
            }
        }
    }

    LyricsCacheEntry {
        synced: Vec::new(),
        plain: Vec::new(),
        loading: false,
    }
}

fn parse_lrclib_object(val: &Value) -> LyricsCacheEntry {
    let synced = val
        .get("syncedLyrics")
        .and_then(|v| v.as_str())
        .map(parse_lrc)
        .unwrap_or_default();
    let plain = val
        .get("plainLyrics")
        .and_then(|v| v.as_str())
        .map(|s| {
            s.lines()
                .map(|l| l.trim().to_string())
                .filter(|l| !l.is_empty())
                .collect()
        })
        .unwrap_or_default();

    LyricsCacheEntry {
        synced,
        plain,
        loading: false,
    }
}

fn parse_lrc(lrc: &str) -> Vec<(f64, String)> {
    let mut lines = Vec::new();
    for raw in lrc.lines() {
        let mut rest = raw.trim();
        let mut timestamps = Vec::new();
        while rest.starts_with('[') {
            let Some(end) = rest.find(']') else { break };
            let tag = &rest[1..end];
            if let Some((mm, ss)) = tag.split_once(':') {
                if let (Ok(m), Ok(s)) = (mm.parse::<f64>(), ss.parse::<f64>()) {
                    timestamps.push(m * 60.0 + s);
                }
            }
            rest = rest[end + 1..].trim_start();
        }
        let text = rest.trim().to_string();
        if text.is_empty() {
            continue;
        }
        for ts in timestamps {
            lines.push((ts, text.clone()));
        }
    }
    lines.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    lines
}

fn pick_synced_line(synced: &[(f64, String)], pos: f64) -> (Option<usize>, String, String) {
    if synced.is_empty() {
        return (None, String::new(), String::new());
    }
    let mut idx = None;
    for (i, (ts, _)) in synced.iter().enumerate() {
        if *ts <= pos + 0.35 {
            idx = Some(i);
        } else {
            break;
        }
    }
    match idx {
        Some(i) => (
            Some(i),
            synced[i].1.clone(),
            synced.get(i + 1).map(|x| x.1.clone()).unwrap_or_default(),
        ),
        None => (None, String::new(), synced[0].1.clone()),
    }
}
