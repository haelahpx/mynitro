mod ai_usage;
mod config;
mod media;
mod server;
mod system;
mod webview;

fn main() {
    let island = std::env::args().any(|a| a == "--island");
    if island {
        // Use XWayland when available so Mutter/Wayland honors exact (x, y) screen placement
        if std::env::var_os("DISPLAY").is_some() && std::env::var_os("GDK_BACKEND").is_none() {
            unsafe {
                std::env::set_var("GDK_BACKEND", "x11");
            }
        }
        config::write_island_pid(std::process::id());
    }

    let cfg = config::load_config();
    let port = server::start_server(island);
    let url = if island {
        format!("http://127.0.0.1:{port}/island")
    } else {
        format!("http://127.0.0.1:{port}/")
    };

    webview::run_window(&url, island, &cfg);

    if island {
        config::clear_island_pid();
    }
}
