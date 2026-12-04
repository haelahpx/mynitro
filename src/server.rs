use crate::system::{
    kill_process, read_fan_setting, read_profile, set_fan_speed, set_profile, TelemetryCollector,
    TelemetrySnapshot, MIN_MANUAL,
};
use serde::Deserialize;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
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

pub fn start_server() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("failed to bind localhost port");
    let port = listener.local_addr().unwrap().port();

    let mut collector = TelemetryCollector::new();
    let initial = collector.collect();
    let shared = Arc::new(Mutex::new(initial));

    let poller_state = Arc::clone(&shared);
    thread::spawn(move || loop {
        thread::sleep(Duration::from_secs(1));
        let snap = collector.collect();
        if let Ok(mut guard) = poller_state.lock() {
            *guard = snap;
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

fn handle_connection(mut stream: TcpStream, state: Arc<Mutex<TelemetrySnapshot>>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut buf = vec![0u8; 16384];
    let n = match stream.read(&mut buf) {
        Ok(n) if n > 0 => n,
        _ => return,
    };

    let req = String::from_utf8_lossy(&buf[..n]);
    let first = req.lines().next().unwrap_or("");
    let mut parts = first.split_whitespace();
    let method = parts.next().unwrap_or("GET");
    let path = parts.next().unwrap_or("/");

    let body = req
        .split_once("\r\n\r\n")
        .map(|(_, b)| b.trim())
        .unwrap_or("");

    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => {
            respond(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                INDEX_HTML.as_bytes(),
            );
        }
        ("GET", "/logo.svg") => {
            respond(&mut stream, "200 OK", "image/svg+xml", LOGO_SVG.as_bytes());
        }
        ("GET", "/api/telemetry") => {
            let json = match state.lock() {
                Ok(guard) => serde_json::to_string(&*guard).unwrap_or_else(|_| "{}".to_string()),
                Err(_) => "{}".to_string(),
            };
            respond(&mut stream, "200 OK", "application/json", json.as_bytes());
        }
        ("POST", "/api/fan") => {
            let res = match serde_json::from_str::<FanRequest>(body) {
                Ok(req) => {
                    let (c, g) = if req.cpu == 0 && req.gpu == 0 {
                        (0, 0)
                    } else {
                        (
                            req.cpu.clamp(MIN_MANUAL, 100),
                            req.gpu.clamp(MIN_MANUAL, 100),
                        )
                    };
                    match set_fan_speed(c, g) {
                        Ok(()) => {
                            if let Ok(mut guard) = state.lock() {
                                guard.fans.manual = read_fan_setting().map(|(x, y)| [x, y]);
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
            let res = match serde_json::from_str::<ProfileRequest>(body) {
                Ok(req) => match set_profile(&req.profile) {
                    Ok(()) => {
                        if let Ok(mut guard) = state.lock() {
                            let prof = read_profile();
                            guard.active_profile = if prof.is_empty() {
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
            let res = match serde_json::from_str::<KillRequest>(body) {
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
