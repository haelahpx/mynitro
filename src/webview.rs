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

pub fn run_window(url: &str) {
    unsafe {
        let glib = Library::new("libglib-2.0.so.0").expect("libglib-2.0.so.0 not found");
        let gobject = Library::new("libgobject-2.0.so.0").expect("libgobject-2.0.so.0 not found");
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
        let gtk_window_set_icon_name: Symbol<unsafe extern "C" fn(*mut c_void, *const c_char)> =
            gtk.get(b"gtk_window_set_icon_name\0").unwrap();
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

        let webkit_web_view_new: Symbol<unsafe extern "C" fn() -> *mut c_void> =
            webkit.get(b"webkit_web_view_new\0").unwrap();
        let webkit_web_view_load_uri: Symbol<unsafe extern "C" fn(*mut c_void, *const c_char)> =
            webkit.get(b"webkit_web_view_load_uri\0").unwrap();
        let webkit_web_view_set_background_color: Symbol<
            unsafe extern "C" fn(*mut c_void, *const GdkRGBA),
        > = webkit
            .get(b"webkit_web_view_set_background_color\0")
            .unwrap();
        let webkit_web_view_get_settings: Symbol<unsafe extern "C" fn(*mut c_void) -> *mut c_void> =
            webkit.get(b"webkit_web_view_get_settings\0").unwrap();
        let webkit_web_context_get_default: Symbol<unsafe extern "C" fn() -> *mut c_void> =
            webkit.get(b"webkit_web_context_get_default\0").unwrap();
        let webkit_web_context_set_cache_model: Symbol<
            unsafe extern "C" fn(*mut c_void, c_int),
        > = webkit.get(b"webkit_web_context_set_cache_model\0").unwrap();
        let set_page_cache: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            webkit.get(b"webkit_settings_set_enable_page_cache\0").unwrap();
        let set_webgl: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            webkit.get(b"webkit_settings_set_enable_webgl\0").unwrap();
        let set_webaudio: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            webkit.get(b"webkit_settings_set_enable_webaudio\0").unwrap();
        let set_media_stream: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            webkit.get(b"webkit_settings_set_enable_media_stream\0").unwrap();
        let set_dns_prefetch: Symbol<unsafe extern "C" fn(*mut c_void, c_int)> =
            webkit.get(b"webkit_settings_set_enable_dns_prefetching\0").unwrap();

        let app_id = CString::new("local.mynitro.app").unwrap();
        g_set_prgname(app_id.as_ptr());

        gtk_init(ptr::null_mut(), ptr::null_mut());

        let settings = gtk_settings_get_default();
        if !settings.is_null() {
            let dark_prop = CString::new("gtk-application-prefer-dark-theme").unwrap();
            g_object_set_int(settings, dark_prop.as_ptr(), 1, ptr::null());
        }

        let window = gtk_window_new(0);
        let title = CString::new("MyNitro").unwrap();
        let icon = CString::new("mynitro").unwrap();
        let destroy_sig = CString::new("destroy").unwrap();
        let uri = CString::new(url).unwrap();

        gtk_window_set_title(window, title.as_ptr());
        gtk_window_set_icon_name(window, icon.as_ptr());
        gtk_window_set_default_size(window, 1360, 860);
        gtk_window_maximize(window);

        g_signal_connect_data(
            window,
            destroy_sig.as_ptr(),
            *gtk_main_quit as *const c_void,
            ptr::null_mut(),
            ptr::null(),
            0,
        );

        // Minimize WebKitGTK memory footprint (DOCUMENT_VIEWER cache model + disable unused heavy engines)
        let web_ctx = webkit_web_context_get_default();
        if !web_ctx.is_null() {
            webkit_web_context_set_cache_model(web_ctx, 0); // WEBKIT_CACHE_MODEL_DOCUMENT_VIEWER
        }

        let webview = webkit_web_view_new();
        let web_settings = webkit_web_view_get_settings(webview);
        if !web_settings.is_null() {
            set_page_cache(web_settings, 0);
            set_webgl(web_settings, 0);
            set_webaudio(web_settings, 0);
            set_media_stream(web_settings, 0);
            set_dns_prefetch(web_settings, 0);
        }
        let bg = GdkRGBA { red: 0.043, green: 0.043, blue: 0.051, alpha: 1.0 };
        webkit_web_view_set_background_color(webview, &bg);
        webkit_web_view_load_uri(webview, uri.as_ptr());

        gtk_container_add(window, webview);
        gtk_widget_show_all(window);
        gtk_main();
    }
}
