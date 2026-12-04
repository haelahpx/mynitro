mod ai_usage;
mod config;
mod media;
mod server;
mod system;
mod webview;

fn main() {
    let daemon = std::env::args().any(|a| a == "--daemon");
    if daemon {
        server::run_daemon_blocking();
        return;
    }

    let port = server::start_gui_server();
    let url = format!("http://127.0.0.1:{port}/");
    webview::run_window(&url);
}
