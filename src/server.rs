use crate::ai_usage::{collect_ai_usage, AiUsageSummary};
use crate::config::{
    clear_island_pid, is_island_running, list_monitors, load_config, save_config, start_island,
    stop_island, IslandConfig, MonitorInfo,
};
use crate::media::{MediaState, MediaTracker};
use crate::system::{
    kill_process, read_fan_setting, read_profile, set_fan_speed, set_profile, TelemetryCollector,
    TelemetrySnapshot, MIN_MANUAL,
};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const INDEX_HTML: &str = include_str!("../web/index.html");
const ISLAND_HTML: &str = include_str!("../web/island.html");
const LOGO_SVG: &str = include_str!("../assets/mynitro.svg");

#[derive(Deserialize)]
struct FanRequest {
    cpu: u8,
    gpu: u8,
}

#[derive(Deserialize)]
struct ProfileRequest {
    profile: String,
}

#[derive(Deserialize)]
struct KillRequest {
    pid: u32,
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
struct MediaActionRequest {
    action: String,
}

#[derive(Clone, Serialize)]
struct FullPayload {
    #[serde(flatten)]
    telemetry: TelemetrySnapshot,
    ai: AiUsageSummary,
    media: MediaState,
    island_running: bool,
    island_config: IslandConfig,
    monitors: Vec<MonitorInfo>,
}

#[derive(Clone, Serialize)]
struct IslandPayload {
    ai: AiUsageSummary,
    media: MediaState,
    config: IslandConfig,
    cpu_temp: Option<u32>,
    gpu_temp: Option<u32>,
    fan_mode: String,
}

struct AppShared {
    telemetry: TelemetrySnapshot,
    ai: AiUsageSummary,
    media: MediaState,
    media_tracker: Arc<MediaTracker>,
}

pub fn start_server(island_only: bool) -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("failed to bind localhost port");
    let port = listener.local_addr().unwrap().port();

    let media_tracker = Arc::new(MediaTracker::new());
    let mut collector = TelemetryCollector::new();
    let initial_tel = collector.collect();
    let initial_cfg = load_config();
    let initial_ai = collect_ai_usage(&initial_cfg);
    let initial_media = media_tracker.poll();

    let shared = Arc::new(Mutex::new(AppShared {
        telemetry: initial_tel,
        ai: initial_ai,
        media: initial_media,
        media_tracker: Arc::clone(&media_tracker),
    }));

    let media_state = Arc::clone(&shared);
    let tracker_bg = Arc::clone(&media_tracker);
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(500));
        let m = tracker_bg.poll();
        if let Ok(mut guard) = media_state.lock() {
            guard.media = m;
        }
    });

    let tel_state = Arc::clone(&shared);
    thread::spawn(move || {
        let mut tick: u64 = 1;
        loop {
            thread::sleep(Duration::from_secs(if island_only { 2 } else { 1 }));
            let snap = collector.collect();
            let ai_opt = if tick % 10 == 0 {
                let cfg = load_config();
                Some(collect_ai_usage(&cfg))
            } else {
                None
            };
            if let Ok(mut guard) = tel_state.lock() {
                guard.telemetry = snap;
                if let Some(ai) = ai_opt {
                    guard.ai = ai;
                }
            }
            tick = tick.wrapping_add(1);
        }
    });

    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let state = Arc::clone(&shared);
            thread::spawn(move || handle_connection(stream, state));
        }
    });

    port
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, String)> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut raw = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];

    // 1. Read until end of HTTP headers (\r\n\r\n)
    let header_end = loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        raw.extend_from_slice(&chunk[..n]);
        if let Some(pos) = raw.windows(4).position(|w| w == b"\r\n\r\n") {
            break pos;
        }
        if raw.len() > 65536 {
            return None;
        }
    };

    let header_str = String::from_utf8_lossy(&raw[..header_end]).to_string();
    let mut content_length: usize = 0;
    for line in header_str.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse().unwrap_or(0);
            }
        }
    }

    // 2. Read remaining body bytes if WebKit split headers & body across TCP packets
    let body_start = header_end + 4;
    let target_len = body_start.saturating_add(content_length.min(1_048_576));
    while raw.len() < target_len {
        match stream.read(&mut chunk) {
            Ok(0) => break,
            Ok(n) => raw.extend_from_slice(&chunk[..n]),
            Err(_) => break,
        }
    }

    let first = header_str.lines().next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let path = parts.next().unwrap_or("/").to_string();
    let body_end = target_len.min(raw.len());
    let body = String::from_utf8_lossy(&raw[body_start..body_end])
        .trim()
        .to_string();

    Some((method, path, body))
}

fn handle_connection(mut stream: TcpStream, state: Arc<Mutex<AppShared>>) {
    let Some((method, path, body)) = read_http_request(&mut stream) else {
        return;
    };

    match (method.as_str(), path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            respond(&mut stream, "200 OK", "text/html; charset=utf-8", INDEX_HTML.as_bytes());
        }
        ("GET", "/island") => {
            respond(&mut stream, "200 OK", "text/html; charset=utf-8", ISLAND_HTML.as_bytes());
        }
        ("GET", "/logo.svg") => {
            respond(&mut stream, "200 OK", "image/svg+xml", LOGO_SVG.as_bytes());
        }
        ("GET", "/api/telemetry") => {
            let json = match state.lock() {
                Ok(g) => {
                    let payload = FullPayload {
                        telemetry: g.telemetry.clone(),
                        ai: g.ai.clone(),
                        media: g.media.clone(),
                        island_running: is_island_running(),
                        island_config: load_config(),
                        monitors: list_monitors(),
                    };
                    serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())
                }
                Err(_) => "{}".to_string(),
            };
            respond(&mut stream, "200 OK", "application/json", json.as_bytes());
        }
        ("GET", "/api/island") => {
            let json = match state.lock() {
                Ok(g) => {
                    let fan_mode = match g.telemetry.fans.manual {
                        Some([c, gp]) => format!("Manual {c}%/{gp}%"),
                        None => "Auto".to_string(),
                    };
                    let payload = IslandPayload {
                        ai: g.ai.clone(),
                        media: g.media.clone(),
                        config: load_config(),
                        cpu_temp: g.telemetry.cpu.temp_c,
                        gpu_temp: g.telemetry.gpu.temp_c,
                        fan_mode,
                    };
                    serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())
                }
                Err(_) => "{}".to_string(),
            };
            respond(&mut stream, "200 OK", "application/json", json.as_bytes());
        }
        ("GET", "/api/config") => {
            let json = serde_json::to_string(&load_config()).unwrap_or_else(|_| "{}".to_string());
            respond(&mut stream, "200 OK", "application/json", json.as_bytes());
        }
        ("POST", "/api/config") => {
            let prev = load_config();
            let res = match serde_json::from_str::<IslandConfig>(&body) {
                Ok(raw) => {
                    let cfg = raw.sanitized();
                    match save_config(&cfg) {
                        Ok(()) => {
                            if prev.monitor != cfg.monitor && is_island_running() {
                                let _ = start_island();
                            }
                            let fresh_ai = collect_ai_usage(&cfg);
                            if let Ok(mut g) = state.lock() {
                                g.ai = fresh_ai;
                            }
                            serde_json::json!({ "ok": true, "config": cfg }).to_string()
                        }
                        Err(e) => serde_json::json!({ "ok": false, "error": e }).to_string(),
                    }
                }
                Err(e) => {
                    serde_json::json!({ "ok": false, "error": format!("Invalid config: {e}") })
                        .to_string()
                }
            };
            respond(&mut stream, "200 OK", "application/json", res.as_bytes());
        }
        ("POST", "/api/island/toggle") => {
            let res = if is_island_running() {
                stop_island();
                serde_json::json!({ "ok": true, "running": false }).to_string()
            } else {
                match start_island() {
                    Ok(()) => serde_json::json!({ "ok": true, "running": true }).to_string(),
                    Err(e) => serde_json::json!({ "ok": false, "error": e }).to_string(),
                }
            };
            respond(&mut stream, "200 OK", "application/json", res.as_bytes());
        }
        ("POST", "/api/island/launch") => {
            let res = match start_island() {
                Ok(()) => serde_json::json!({ "ok": true, "running": true }).to_string(),
                Err(e) => serde_json::json!({ "ok": false, "error": e }).to_string(),
            };
            respond(&mut stream, "200 OK", "application/json", res.as_bytes());
        }
        ("POST", "/api/island/hide") => {
            stop_island();
            respond(&mut stream, "200 OK", "application/json", b"{\"ok\":true,\"running\":false}");
        }
        ("POST", "/api/island/close") => {
            clear_island_pid();
            respond(&mut stream, "200 OK", "application/json", b"{\"ok\":true}");
            thread::spawn(|| {
                thread::sleep(Duration::from_millis(80));
                std::process::exit(0);
            });
        }
        ("POST", "/api/media") => {
            let res = match serde_json::from_str::<MediaActionRequest>(&body) {
                Ok(req) => {
                    let tracker = state.lock().ok().map(|g| Arc::clone(&g.media_tracker));
                    match tracker.map(|t| t.control(&req.action)) {
                        Some(Ok(())) => serde_json::json!({ "ok": true }).to_string(),
                        Some(Err(e)) => serde_json::json!({ "ok": false, "error": e }).to_string(),
                        None => serde_json::json!({ "ok": false, "error": "Unavailable" }).to_string(),
                    }
                }
                Err(e) => serde_json::json!({ "ok": false, "error": format!("Invalid request: {e}") }).to_string(),
            };
            respond(&mut stream, "200 OK", "application/json", res.as_bytes());
        }
        ("POST", "/api/fan") => {
            let res = match serde_json::from_str::<FanRequest>(&body) {
                Ok(req) => {
                    let (c, g) = if req.cpu == 0 && req.gpu == 0 {
                        (0, 0)
                    } else {
                        (req.cpu.clamp(MIN_MANUAL, 100), req.gpu.clamp(MIN_MANUAL, 100))
                    };
                    match set_fan_speed(c, g) {
                        Ok(()) => {
                            if let Ok(mut guard) = state.lock() {
                                guard.telemetry.fans.manual = read_fan_setting().map(|(x, y)| [x, y]);
                            }
                            serde_json::json!({ "ok": true, "cpu": c, "gpu": g }).to_string()
                        }
                        Err(e) => serde_json::json!({ "ok": false, "error": e }).to_string(),
                    }
                }
                Err(e) => serde_json::json!({ "ok": false, "error": format!("Invalid request: {e}") }).to_string(),
            };
            respond(&mut stream, "200 OK", "application/json", res.as_bytes());
        }
        ("POST", "/api/profile") => {
            let res = match serde_json::from_str::<ProfileRequest>(&body) {
                Ok(req) => match set_profile(&req.profile) {
                    Ok(()) => {
                        if let Ok(mut guard) = state.lock() {
                            let prof = read_profile();
                            guard.telemetry.active_profile = if prof.is_empty() {
                                req.profile.clone()
                            } else {
                                prof
                            };
                        }
                        serde_json::json!({ "ok": true, "profile": req.profile }).to_string()
                    }
                    Err(e) => serde_json::json!({ "ok": false, "error": e }).to_string(),
                },
                Err(e) => serde_json::json!({ "ok": false, "error": format!("Invalid request: {e}") }).to_string(),
            };
            respond(&mut stream, "200 OK", "application/json", res.as_bytes());
        }
        ("POST", "/api/process/kill") => {
            let res = match serde_json::from_str::<KillRequest>(&body) {
                Ok(req) => match kill_process(req.pid, req.force) {
                    Ok(()) => serde_json::json!({ "ok": true, "pid": req.pid, "force": req.force }).to_string(),
                    Err(e) => serde_json::json!({ "ok": false, "error": e }).to_string(),
                },
                Err(e) => serde_json::json!({ "ok": false, "error": format!("Invalid request: {e}") }).to_string(),
            };
            respond(&mut stream, "200 OK", "application/json", res.as_bytes());
        }
        _ => {
            respond(&mut stream, "404 Not Found", "text/plain", b"Not Found");
        }
    }
}

fn respond(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
}
