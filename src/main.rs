mod ai_usage;
mod media;
mod server;
mod system;
mod webview;

fn main() {
    let island = std::env::args().any(|a| a == "--island");
    let port = server::start_server(island);
    let url = if island {
        format!("http://127.0.0.1:{port}/island")
    } else {
        format!("http://127.0.0.1:{port}/")
    };
    webview::run_window(&url, island);
}
