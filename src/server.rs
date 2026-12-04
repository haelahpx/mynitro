use crate::ai_usage::{collect_ai_usage, AiUsageSummary};
use crate::config::{
    check_extension_status, load_config, save_config, set_extension_enabled, ExtensionStatus,
    TopBarConfig, DAEMON_PORT,
};
use crate::media::{MediaState, MediaTracker};
use crate::system::{
    kill_process, read_fan_setting, read_profile, set_fan_speed, set_profile, TelemetryCollector,
    TelemetrySnapshot, MIN_MANUAL,
};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

const INDEX_HTML: &str = include_str!("../web/index.html");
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

#[derive(Deserialize)]
struct ExtToggleRequest {
    enable: bool,
}

#[derive(Clone, Serialize)]
struct FullPayload {
    #[serde(flatten)]
    telemetry: TelemetrySnapshot,
    ai: AiUsageSummary,
    media: MediaState,
    topbar_config: TopBarConfig,
    extension_status: ExtensionStatus,
}

#[derive(Clone, Serialize)]
struct TopBarPayload {
    ai: AiUsageSummary,
    media: MediaState,
    config: TopBarConfig,
    cpu_temp: Option<u32>,
    gpu_temp: Option<u32>,
    disk_free_bytes: u64,
    disk_used_pct: f32,
    fan_mode: String,
}

struct AppShared {
    telemetry: TelemetrySnapshot,
    ai: AiUsageSummary,
    media: MediaState,
    media_tracker: Arc<MediaTracker>,
}

fn spawn_pollers(daemon_mode: bool) -> Arc<Mutex<AppShared>> {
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

    // Fast 500ms media + synced lyrics poller
    let media_state = Arc::clone(&shared);
    let tracker_bg = Arc::clone(&media_tracker);
    thread::spawn(move || loop {
        thread::sleep(Duration::from_millis(500));
        let m = tracker_bg.poll();
        if let Ok(mut guard) = media_state.lock() {
            guard.media = m;
        }
    });

    // System telemetry + 10s AI usage poller
    let tel_state = Arc::clone(&shared);
    thread::spawn(move || {
        let mut tick: u64 = 1;
        let interval = Duration::from_secs(if daemon_mode { 2 } else { 1 });
        loop {
            thread::sleep(interval);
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

    shared
}

pub fn start_gui_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("failed to bind localhost port");
    let port = listener.local_addr().unwrap().port();
    let shared = spawn_pollers(false);

    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let state = Arc::clone(&shared);
            thread::spawn(move || handle_connection(stream, state));
        }
    });

    port
}

pub fn run_daemon_blocking() {
    let addr = format!("127.0.0.1:{DAEMON_PORT}");
    let listener = TcpListener::bind(&addr).unwrap_or_else(|e| {
        eprintln!("MyNitro daemon could not bind {addr}: {e}");
        std::process::exit(1);
    });
    let shared = spawn_pollers(true);

    for stream in listener.incoming().flatten() {
        let state = Arc::clone(&shared);
        thread::spawn(move || handle_connection(stream, state));
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, String)> {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut raw = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];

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
                        topbar_config: load_config(),
                        extension_status: check_extension_status(),
                    };
                    serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())
                }
                Err(_) => "{}".to_string(),
            };
            respond(&mut stream, "200 OK", "application/json", json.as_bytes());
        }
        ("GET", "/api/topbar") => {
            let json = match state.lock() {
                Ok(g) => {
                    let fan_mode = match g.telemetry.fans.manual {
                        Some([c, gp]) => format!("Manual {c}%/{gp}%"),
                        None => "Auto".to_string(),
                    };
                    let root = g
                        .telemetry
                        .disks
                        .iter()
                        .find(|d| d.mount == "/")
                        .or_else(|| g.telemetry.disks.first());
                    let payload = TopBarPayload {
                        ai: g.ai.clone(),
                        media: g.media.clone(),
                        config: load_config(),
                        cpu_temp: g.telemetry.cpu.temp_c,
                        gpu_temp: g.telemetry.gpu.temp_c,
                        disk_free_bytes: root.map_or(0, |d| d.avail_bytes),
                        disk_used_pct: root.map_or(0.0, |d| d.used_pct),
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
            let res = match serde_json::from_str::<TopBarConfig>(&body) {
                Ok(raw) => {
                    let cfg = raw.sanitized();
                    match save_config(&cfg) {
                        Ok(()) => {
                            let fresh_ai = collect_ai_usage(&cfg);
                            if let Ok(mut g) = state.lock() {
                                g.ai = fresh_ai;
                            }
                            serde_json::json!({ "ok": true, "config": cfg }).to_string()
                        }
                        Err(e) => serde_json::json!({ "ok": false, "error": e }).to_string(),
                    }
                }
                Err(e) => serde_json::json!({ "ok": false, "error": format!("Invalid config: {e}") })
                    .to_string(),
            };
            respond(&mut stream, "200 OK", "application/json", res.as_bytes());
        }
        ("POST", "/api/extension/toggle") => {
            let res = match serde_json::from_str::<ExtToggleRequest>(&body) {
                Ok(req) => match set_extension_enabled(req.enable) {
                    Ok(()) => serde_json::json!({ "ok": true, "enabled": req.enable }).to_string(),
                    Err(e) => serde_json::json!({ "ok": false, "error": e }).to_string(),
                },
                Err(e) => serde_json::json!({ "ok": false, "error": format!("Invalid request: {e}") })
                    .to_string(),
            };
            respond(&mut stream, "200 OK", "application/json", res.as_bytes());
        }
        ("POST", "/api/app/open") => {
            let exe = std::env::current_exe().unwrap_or_else(|_| "mynitro".into());
            let res = match Command::new(exe).spawn() {
                Ok(_) => serde_json::json!({ "ok": true }).to_string(),
                Err(e) => serde_json::json!({ "ok": false, "error": format!("Failed to open MyNitro: {e}") }).to_string(),
            };
            respond(&mut stream, "200 OK", "application/json", res.as_bytes());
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
