use std::sync::OnceLock;

pub mod appimages_page;
pub mod detail_pane;
pub mod icons;
pub mod installed_page;
pub mod processes_page;
pub mod search_page;
pub mod settings_dialog;
pub mod task_drawer;
pub mod updates_page;
pub mod widgets;
pub mod window;

pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("failed to initialize Tokio runtime")
    })
}

pub fn load_css() {
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(include_str!("style.css"));
    if let Some(display) = gtk4::gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}
