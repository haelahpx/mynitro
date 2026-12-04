use crate::config::IslandConfig;
use libloading::{Library, Symbol};
use std::ffi::{c_char, c_double, c_int, c_uint, c_void, CString};
use std::ptr;

#[repr(C)]
struct GdkRGBA {
    red: c_double,
    green: c_double,
    blue: c_double,
    alpha: c_double,
}

#[repr(C)]
struct GdkRectangle {
    x: c_int,
    y: c_int,
    width: c_int,
    height: c_int,
}

pub fn run_window(url: &str, island: bool, cfg: &IslandConfig) {
    unsafe {
        let glib = Library::new("libglib-2.0.so.0").expect("libglib-2.0.so.0 not found");
        let gobject = Library::new("libgobject-2.0.so.0").expect("libgobject-2.0.so.0 not found");
        let gdk = Library::new("libgdk-3.so.0").expect("libgdk-3.so.0 not found");
        let gtk = Library::new("libgtk-3.so.0").expect("libgtk-3.so.0 not found");
        let webkit = Library::new("libwebkit2gtk-4.1.so.0")
            .or_else(|_| Library::new("libwebkit2gtk-4.0.so.37"))
            .expect("libwebkit2gtk-4.1.so.0 not found");

        let g_set_prgname: Symbol<unsafe extern "C" fn(*const c_char)> =
            glib.get(b"g_set_prgname\0").unwrap();
        let g_signal_connect_data: Symbol<
            unsafe extern "C" fn(
                *mut c_void,
                *const c_char,
                *const c_void,
                *mut c_void,
                *const c_void,
                c_uint,
            ) -> usize,
        > = gobject.get(b"g_signal_connect_data\0").unwrap();

        let gtk_init: Symbol<unsafe extern "C" fn(*mut c_int, *mut *mut *mut c_char)> =
            gtk.get(b"gtk_init\0").unwrap();
        let gtk_window_new: Symbol<unsafe extern "C" fn(c_int) -> *mut c_void> =
            gtk.get(b"gtk_window_new\0").unwrap();
        let gtk_window_set_title: Symbol<unsafe extern "C" fn(*mut c_void, *const c_char)> =
            gtk.get(b"gtk_window_set_title\0").unwrap();
        let gtk_window_set_default_size: Symbol<unsafe extern "C" fn(*mut c_void, c_int, c_int)> =
            gtk.get(b"gtk_window_set_default_size\0").unwrap();
        let gtk_window_maximize: Symbol<unsafe extern "C" fn(*mut c_void)> =
            gtk.get(b"gtk_window_maximize\0").unwrap();
        let gtk_window_set_decorated: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            gtk.get(b"gtk_window_set_decorated\0").unwrap();
        let gtk_window_set_keep_above: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            gtk.get(b"gtk_window_set_keep_above\0").unwrap();
        let gtk_window_stick: Symbol<unsafe extern "C" fn(*mut c_void)> =
            gtk.get(b"gtk_window_stick\0").unwrap();
        let gtk_window_set_skip_taskbar_hint: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            gtk.get(b"gtk_window_set_skip_taskbar_hint\0").unwrap();
        let gtk_window_set_skip_pager_hint: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            gtk.get(b"gtk_window_set_skip_pager_hint\0").unwrap();
        let gtk_window_set_accept_focus: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            gtk.get(b"gtk_window_set_accept_focus\0").unwrap();
        let gtk_window_set_type_hint: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            gtk.get(b"gtk_window_set_type_hint\0").unwrap();
        let gtk_window_set_resizable: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            gtk.get(b"gtk_window_set_resizable\0").unwrap();
        let gtk_window_move: Symbol<unsafe extern "C" fn(*mut c_void, c_int, c_int)> =
            gtk.get(b"gtk_window_move\0").unwrap();
        let gtk_window_set_icon_name: Symbol<unsafe extern "C" fn(*mut c_void, *const c_char)> =
            gtk.get(b"gtk_window_set_icon_name\0").unwrap();
        let gtk_widget_get_screen: Symbol<unsafe extern "C" fn(*mut c_void) -> *mut c_void> =
            gtk.get(b"gtk_widget_get_screen\0").unwrap();
        let gtk_widget_set_visual: Symbol<unsafe extern "C" fn(*mut c_void, *mut c_void)> =
            gtk.get(b"gtk_widget_set_visual\0").unwrap();
        let gtk_widget_set_app_paintable: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            gtk.get(b"gtk_widget_set_app_paintable\0").unwrap();
        let gtk_container_add: Symbol<unsafe extern "C" fn(*mut c_void, *mut c_void)> =
            gtk.get(b"gtk_container_add\0").unwrap();
        let gtk_widget_show_all: Symbol<unsafe extern "C" fn(*mut c_void)> =
            gtk.get(b"gtk_widget_show_all\0").unwrap();
        let gtk_main: Symbol<unsafe extern "C" fn()> = gtk.get(b"gtk_main\0").unwrap();
        let gtk_main_quit: Symbol<unsafe extern "C" fn()> = gtk.get(b"gtk_main_quit\0").unwrap();
        let gtk_settings_get_default: Symbol<unsafe extern "C" fn() -> *mut c_void> =
            gtk.get(b"gtk_settings_get_default\0").unwrap();
        let g_object_set_int: Symbol<
            unsafe extern "C" fn(*mut c_void, *const c_char, c_int, *const c_void),
        > = gobject.get(b"g_object_set\0").unwrap();

        let gdk_screen_get_rgba_visual: Symbol<unsafe extern "C" fn(*mut c_void) -> *mut c_void> =
            gdk.get(b"gdk_screen_get_rgba_visual\0").unwrap();
        let gdk_display_get_default: Symbol<unsafe extern "C" fn() -> *mut c_void> =
            gdk.get(b"gdk_display_get_default\0").unwrap();
        let gdk_display_get_primary_monitor: Symbol<
            unsafe extern "C" fn(*mut c_void) -> *mut c_void,
        > = gdk.get(b"gdk_display_get_primary_monitor\0").unwrap();
        let gdk_display_get_monitor: Symbol<
            unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void,
        > = gdk.get(b"gdk_display_get_monitor\0").unwrap();
        let gdk_monitor_get_geometry: Symbol<
            unsafe extern "C" fn(*mut c_void, *mut GdkRectangle),
        > = gdk.get(b"gdk_monitor_get_geometry\0").unwrap();

        let webkit_web_view_new: Symbol<unsafe extern "C" fn() -> *mut c_void> =
            webkit.get(b"webkit_web_view_new\0").unwrap();
        let webkit_web_view_load_uri: Symbol<unsafe extern "C" fn(*mut c_void, *const c_char)> =
            webkit.get(b"webkit_web_view_load_uri\0").unwrap();
        let webkit_web_view_set_background_color: Symbol<
            unsafe extern "C" fn(*mut c_void, *const GdkRGBA),
        > = webkit
            .get(b"webkit_web_view_set_background_color\0")
            .unwrap();

        let app_id = CString::new(if island {
            "local.mynitro.island"
        } else {
            "local.mynitro.app"
        })
        .unwrap();
        g_set_prgname(app_id.as_ptr());

        gtk_init(ptr::null_mut(), ptr::null_mut());

        let settings = gtk_settings_get_default();
        if !settings.is_null() {
            let dark_prop = CString::new("gtk-application-prefer-dark-theme").unwrap();
            g_object_set_int(settings, dark_prop.as_ptr(), 1, ptr::null());
        }

        let window = gtk_window_new(0);
        let title = CString::new(if island { "MyNitro Island" } else { "MyNitro" }).unwrap();
        let icon = CString::new("mynitro").unwrap();
        gtk_window_set_title(window, title.as_ptr());
        gtk_window_set_icon_name(window, icon.as_ptr());

        let mut target_pos: Option<(c_int, c_int)> = None;

        if island {
            let island_w = cfg.width + 20;
            let island_h = 64;
            gtk_window_set_decorated(window, 0);
            gtk_window_set_type_hint(window, 6); // GDK_WINDOW_TYPE_HINT_DOCK
            gtk_window_set_accept_focus(window, 0);
            gtk_window_set_keep_above(window, 1);
            gtk_window_stick(window);
            gtk_window_set_skip_taskbar_hint(window, 1);
            gtk_window_set_skip_pager_hint(window, 1);
            gtk_window_set_resizable(window, 0);
            gtk_window_set_default_size(window, island_w, island_h);

            let screen = gtk_widget_get_screen(window);
            if !screen.is_null() {
                let visual = gdk_screen_get_rgba_visual(screen);
                if !visual.is_null() {
                    gtk_widget_set_visual(window, visual);
                    gtk_widget_set_app_paintable(window, 1);
                }
            }

            let display = gdk_display_get_default();
            if !display.is_null() {
                let mut mon = gdk_display_get_primary_monitor(display);
                if mon.is_null() {
                    mon = gdk_display_get_monitor(display, 0);
                }
                if !mon.is_null() {
                    let mut geo = GdkRectangle {
                        x: 0,
                        y: 0,
                        width: 1920,
                        height: 1080,
                    };
                    gdk_monitor_get_geometry(mon, &mut geo);

                    let x = match cfg.position.as_str() {
                        "top-left" | "bottom-left" => geo.x + cfg.offset_x,
                        "top-right" | "bottom-right" => geo.x + geo.width - island_w - cfg.offset_x,
                        _ => geo.x + (geo.width - island_w) / 2,
                    };
                    let y = match cfg.position.as_str() {
                        "bottom-center" | "bottom-left" | "bottom-right" => {
                            geo.y + geo.height - island_h - cfg.offset_y
                        }
                        _ => geo.y + cfg.offset_y,
                    };
                    target_pos = Some((x, y));
                    gtk_window_move(window, x, y);
                }
            }
        } else {
            gtk_window_set_default_size(window, 1360, 860);
            gtk_window_maximize(window);
        }

        let destroy_sig = CString::new("destroy").unwrap();
        g_signal_connect_data(
            window,
            destroy_sig.as_ptr(),
            *gtk_main_quit as *const c_void,
            ptr::null_mut(),
            ptr::null(),
            0,
        );

        let webview = webkit_web_view_new();
        let bg = if island {
            GdkRGBA { red: 0.0, green: 0.0, blue: 0.0, alpha: 0.0 }
        } else {
            GdkRGBA { red: 0.043, green: 0.043, blue: 0.051, alpha: 1.0 }
        };
        webkit_web_view_set_background_color(webview, &bg);

        let uri = CString::new(url).unwrap();
        webkit_web_view_load_uri(webview, uri.as_ptr());

        gtk_container_add(window, webview);
        gtk_widget_show_all(window);

        // Re-apply move after show_all so XWayland/Mutter places it at exact (x, y)
        if let Some((x, y)) = target_pos {
            gtk_window_move(window, x, y);
        }

        gtk_main();
    }
}
