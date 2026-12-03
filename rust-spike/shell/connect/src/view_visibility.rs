//! Keep inactive Linux web views hidden when GTK reveals their parent window.

pub fn set_visible(view: &wry::WebView, visible: bool) {
    #[cfg(target_os = "linux")]
    {
        use wry::WebViewExtUnix;
        set_gtk_visible(&view.webview(), visible);
    }
    #[cfg(not(target_os = "linux"))]
    let _ = view.set_visible(visible);
}

#[cfg(target_os = "linux")]
fn set_gtk_visible(widget: &impl gtk::prelude::IsA<gtk::Widget>, visible: bool) {
    use gtk::prelude::*;
    // Tao reveals the parent asynchronously with show_all(), after our hide call.
    widget.set_no_show_all(!visible);
    if visible {
        widget.show_all();
    } else {
        widget.hide();
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;
    use gtk::prelude::*;

    #[test]
    #[ignore = "requires a display: run with xvfb-run"]
    fn parent_reveal_preserves_the_selected_view() {
        gtk::init().expect("GTK display");
        let window = gtk::Window::new(gtk::WindowType::Toplevel);
        let container = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let setup = gtk::Label::new(Some("Connecting"));
        let server = gtk::Label::new(Some("Today"));
        container.pack_start(&setup, true, true, 0);
        container.pack_start(&server, true, true, 0);
        window.add(&container);
        window.show_all();
        for active_server in [true, false, true] {
            set_gtk_visible(&setup, !active_server);
            set_gtk_visible(&server, active_server);
            window.hide();
            // Tao queues this after the app's immediate view visibility calls.
            window.show_all();
            assert_eq!(
                setup.is_visible(),
                !active_server,
                "setup view after reopen"
            );
            assert_eq!(
                server.is_visible(),
                active_server,
                "server view after reopen"
            );
        }
        window.close();
    }
}
