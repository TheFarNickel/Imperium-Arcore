use gtk4::glib;
use libadwaita as adw;
use libadwaita::prelude::*;

const APP_ID: &str = "io.github.imperium_arcore.App";

fn main() -> glib::ExitCode {
    let _ = imperium_arcore::ui::runtime();
    let app = adw::Application::builder().application_id(APP_ID).build();

    app.connect_startup(|_| {
        imperium_arcore::ui::load_css();
    });

    app.connect_activate(|app| {
        if let Some(win) = app.active_window() {
            win.present();
            return;
        }
        let win = imperium_arcore::ui::window::build_window(app);
        win.present();
    });

    app.run()
}
