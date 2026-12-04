mod server;
mod system;
mod webview;

fn main() {
    let port = server::start_server();
    let url = format!("http://127.0.0.1:{port}/");
    webview::run_window(&url);
}
