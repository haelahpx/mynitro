mod ai_usage;
mod config;
mod docker;
mod media;
mod server;
mod system;
mod webview;

use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

fn fetch_daemon_topbar() -> Option<serde_json::Value> {
    let mut stream = TcpStream::connect(("127.0.0.1", config::DAEMON_PORT)).ok()?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    stream
        .write_all(b"GET /api/topbar HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n")
        .ok()?;
    let mut raw = String::new();
    stream.read_to_string(&mut raw).ok()?;
    let body = raw.split_once("\r\n\r\n")?.1;
    serde_json::from_str(body).ok()
}

fn clip(s: &str, max: usize) -> String {
    if s.chars().count() > max {
        let mut out: String = s.chars().take(max.saturating_sub(1)).collect();
        out.push('…');
        out
    } else {
        s.to_string()
    }
}

fn format_cli_status(val: &serde_json::Value) -> (String, String, &'static str) {
    let cfg = &val["config"];
    let max_chars = cfg["max_lyric_chars"].as_u64().unwrap_or(52) as usize;
    let media = &val["media"];
    let ai = &val["ai"];
    let cpu_temp = val["cpu_temp"].as_u64();
    let gpu_temp = val["gpu_temp"].as_u64();
    let fan_mode = val["fan_mode"].as_str().unwrap_or("Auto");

    let is_playing = media["status"].as_str() == Some("Playing")
        && !media["title"].as_str().unwrap_or("").is_empty();

    let text = if is_playing && cfg["show_lyrics"].as_bool().unwrap_or(true) {
        let cur = media["current_lyric"].as_str().unwrap_or("");
        let title = media["title"].as_str().unwrap_or("");
        let artist = media["artist"].as_str().unwrap_or("");
        let line = if !cur.is_empty() {
            format!("♪  {cur}")
        } else if !artist.is_empty() {
            format!("♪  {title} — {artist}")
        } else {
            format!("♪  {title}")
        };
        clip(&line, max_chars)
    } else {
        let mut parts = Vec::new();
        if cfg["show_ai"].as_bool().unwrap_or(true) {
            if cfg["show_claude"].as_bool().unwrap_or(true) && ai["claude"]["enabled"].as_bool().unwrap_or(false) {
                parts.push(format!("Claude {:.0}%", ai["claude"]["window_5h_remaining_pct"].as_f64().unwrap_or(0.0)));
            }
            if cfg["show_gemini"].as_bool().unwrap_or(true) && ai["gemini"]["enabled"].as_bool().unwrap_or(false) {
                parts.push(format!("Gemini {:.0}%", ai["gemini"]["window_5h_remaining_pct"].as_f64().unwrap_or(0.0)));
            }
            if cfg["show_gpt"].as_bool().unwrap_or(true) && ai["gpt"]["enabled"].as_bool().unwrap_or(false) {
                parts.push(format!("GPT {:.0}%", ai["gpt"]["window_5h_remaining_pct"].as_f64().unwrap_or(0.0)));
            }
        }
        if cfg["show_temp"].as_bool().unwrap_or(true) {
            if let Some(t) = cpu_temp {
                parts.push(format!("{t}°C"));
            }
        }
        if parts.is_empty() {
            "MyNitro".to_string()
        } else {
            parts.join(" · ")
        }
    };

    let fmt_line = |name: &str, u: &serde_json::Value| -> String {
        if u["enabled"].as_bool().unwrap_or(false) {
            format!(
                "{name}: {:.0}% 5h left · {:.0}% wk left",
                u["window_5h_remaining_pct"].as_f64().unwrap_or(0.0),
                u["weekly_remaining_pct"].as_f64().unwrap_or(0.0)
            )
        } else {
            format!(
                "{name}: ⊘ Disabled ({})",
                u["status_label"].as_str().unwrap_or("No Subscription")
            )
        }
    };

    let tooltip = format!(
        "{}\n{}\n{}\nCPU {}°C · GPU {}°C · Fans: {}",
        fmt_line("Claude", &ai["claude"]),
        fmt_line("Gemini", &ai["gemini"]),
        fmt_line("GPT", &ai["gpt"]),
        cpu_temp.map_or("--".to_string(), |t| t.to_string()),
        gpu_temp.map_or("--".to_string(), |t| t.to_string()),
        fan_mode
    );

    let cls = if is_playing { "playing" } else { "idle" };
    (text, tooltip, cls)
}

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--daemon") {
        server::run_daemon_blocking();
        return;
    }

    if args.iter().any(|a| a == "--waybar") {
        let out = match fetch_daemon_topbar() {
            Some(val) => {
                let (text, tooltip, cls) = format_cli_status(&val);
                serde_json::json!({ "text": text, "tooltip": tooltip, "class": cls })
            }
            None => serde_json::json!({
                "text": "MyNitro",
                "tooltip": "Daemon not running. Start with: systemctl --user start mynitro-daemon",
                "class": "offline"
            }),
        };
        println!("{out}");
        return;
    }

    if args.iter().any(|a| a == "--status") {
        match fetch_daemon_topbar() {
            Some(val) => {
                let (text, _, _) = format_cli_status(&val);
                println!("{text}");
            }
            None => println!("MyNitro"),
        }
        return;
    }

    let port = server::start_gui_server();
    let url = format!("http://127.0.0.1:{port}/");
    webview::run_window(&url);
}
