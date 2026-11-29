use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::backend::{flatpak, icons, pacman, runner};
use crate::config::{AppConfig, DefaultSource, HelperPreference, ThemeMode};
use crate::ui::runtime;

pub fn show_settings_dialog(
    parent: &adw::ApplicationWindow,
    config: Rc<RefCell<AppConfig>>,
    on_change: Rc<dyn Fn(&AppConfig)>,
    on_toast: Rc<dyn Fn(String)>,
) {
    let dialog = adw::PreferencesDialog::builder()
        .title("Imperium Arcore Settings")
        .build();

    let page = adw::PreferencesPage::new();

    let appearance = adw::PreferencesGroup::builder()
        .title("Appearance")
        .description("Switch between Obsidian Dark and Storefront Light themes")
        .build();

    let theme_model = gtk4::StringList::new(&["System", "Dark", "Light"]);
    let theme_row = adw::ComboRow::builder()
        .title("Color Theme")
        .subtitle("Applies immediately across the entire storefront")
        .model(&theme_model)
        .selected(match config.borrow().theme {
            ThemeMode::System => 0,
            ThemeMode::Dark => 1,
            ThemeMode::Light => 2,
        })
        .build();
    {
        let cfg = Rc::clone(&config);
        let cb = Rc::clone(&on_change);
        theme_row.connect_selected_notify(move |row| {
            let theme = match row.selected() {
                1 => ThemeMode::Dark,
                2 => ThemeMode::Light,
                _ => ThemeMode::System,
            };
            {
                let mut c = cfg.borrow_mut();
                if c.theme == theme {
                    return;
                }
                c.theme = theme;
                let _ = c.save();
            }
            cb(&cfg.borrow());
        });
    }
    appearance.add(&theme_row);

    let sources = adw::PreferencesGroup::builder()
        .title("Sources & Backends")
        .description("Configure Official Repos, Chaotic-AUR, AUR, and Flatpak")
        .build();

    let source_model = gtk4::StringList::new(&["All", "Official", "AUR", "Flatpak"]);
    let source_row = adw::ComboRow::builder()
        .title("Default Explore Source")
        .subtitle("Initial source filter when launching Imperium Arcore")
        .model(&source_model)
        .selected(match config.borrow().default_source {
            DefaultSource::All => 0,
            DefaultSource::Official => 1,
            DefaultSource::Aur => 2,
            DefaultSource::Flatpak => 3,
        })
        .build();
    {
        let cfg = Rc::clone(&config);
        let cb = Rc::clone(&on_change);
        source_row.connect_selected_notify(move |row| {
            let src = match row.selected() {
                1 => DefaultSource::Official,
                2 => DefaultSource::Aur,
                3 => DefaultSource::Flatpak,
                _ => DefaultSource::All,
            };
            {
                let mut c = cfg.borrow_mut();
                if c.default_source == src {
                    return;
                }
                c.default_source = src;
                let _ = c.save();
            }
            cb(&cfg.borrow());
        });
    }

    let active_helper = runner::active_helper_name(config.borrow().aur_helper);
    let helper_model = gtk4::StringList::new(&["Auto", "paru", "yay", "makepkg"]);
    let helper_row = adw::ComboRow::builder()
        .title("AUR Helper")
        .subtitle(format!("Currently active: {active_helper}"))
        .model(&helper_model)
        .selected(match config.borrow().aur_helper {
            HelperPreference::Auto => 0,
            HelperPreference::Paru => 1,
            HelperPreference::Yay => 2,
            HelperPreference::Makepkg => 3,
        })
        .build();
    {
        let cfg = Rc::clone(&config);
        let cb = Rc::clone(&on_change);
        helper_row.connect_selected_notify(move |row| {
            let pref = match row.selected() {
                1 => HelperPreference::Paru,
                2 => HelperPreference::Yay,
                3 => HelperPreference::Makepkg,
                _ => HelperPreference::Auto,
            };
            {
                let mut c = cfg.borrow_mut();
                if c.aur_helper == pref {
                    return;
                }
                c.aur_helper = pref;
                let _ = c.save();
            }
            let now = runner::active_helper_name(pref);
            row.set_subtitle(&format!("Currently active: {now}"));
            cb(&cfg.borrow());
        });
    }

    let status_row = adw::ActionRow::new();
    status_row.set_use_markup(false);
    status_row.set_title("Detected System Backends");
    let fp_status = if flatpak::is_available() {
        "flatpak ready"
    } else {
        "flatpak not installed"
    };
    status_row.set_subtitle(&format!(
        "pacman ready · AUR: {active_helper} · {fp_status} · checking chaotic-aur..."
    ));
    {
        let row_weak = status_row.downgrade();
        let active_h = active_helper.to_string();
        let fp_s = fp_status.to_string();
        let (tx, rx) = async_channel::bounded(1);
        runtime().spawn(async move {
            let has_chaotic = pacman::has_chaotic_aur().await;
            let _ = tx.send(has_chaotic).await;
        });
        glib::spawn_future_local(async move {
            if let Ok(has_chaotic) = rx.recv().await {
                if let Some(row) = row_weak.upgrade() {
                    let ch = if has_chaotic {
                        "chaotic-aur enabled"
                    } else {
                        "chaotic-aur not configured"
                    };
                    row.set_subtitle(&format!(
                        "pacman ready · {ch} · AUR: {active_h} · {fp_s}"
                    ));
                }
            }
        });
    }

    sources.add(&source_row);
    sources.add(&helper_row);
    sources.add(&status_row);

    let storage = adw::PreferencesGroup::builder()
        .title("AppImages, Cache & TUI")
        .description("Manage local AppImage storage, icon cache, and terminal frontend")
        .build();

    let dir_row = adw::ActionRow::new();
    dir_row.set_use_markup(false);
    dir_row.set_title("AppImage Storage Folder");
    dir_row.set_subtitle(&config.borrow().appimage_dir);

    let browse_btn = gtk4::Button::with_label("Choose Folder");
    browse_btn.add_css_class("subtle-pill-btn");
    browse_btn.set_valign(gtk4::Align::Center);
    {
        let parent_c = parent.clone();
        let cfg = Rc::clone(&config);
        let cb = Rc::clone(&on_change);
        let toast_c = Rc::clone(&on_toast);
        let row_c = dir_row.clone();
        browse_btn.connect_clicked(move |_| {
            let picker = gtk4::FileDialog::builder()
                .title("Select AppImage Storage Folder")
                .build();
            let cfg_i = Rc::clone(&cfg);
            let cb_i = Rc::clone(&cb);
            let toast_i = Rc::clone(&toast_c);
            let row_i = row_c.clone();
            picker.select_folder(Some(&parent_c), gtk4::gio::Cancellable::NONE, move |res| {
                let Ok(file) = res else {
                    return;
                };
                let Some(path) = file.path() else {
                    return;
                };
                let dir_str = path.to_string_lossy().into_owned();
                {
                    let mut c = cfg_i.borrow_mut();
                    c.appimage_dir = dir_str.clone();
                    let _ = c.save();
                }
                row_i.set_subtitle(&dir_str);
                cb_i(&cfg_i.borrow());
                toast_i(format!("AppImage folder set to {dir_str}"));
            });
        });
    }
    dir_row.add_suffix(&browse_btn);

    let cache_dir = icons::icon_cache_dir();
    let cache_row = adw::ActionRow::new();
    cache_row.set_use_markup(false);
    cache_row.set_title("Remote Icon Cache");
    cache_row.set_subtitle(&describe_cache(&cache_dir));

    let clear_btn = gtk4::Button::with_label("Clear Cache");
    clear_btn.add_css_class("subtle-pill-btn");
    clear_btn.set_valign(gtk4::Align::Center);
    {
        let cache_dir_c = cache_dir.clone();
        let row_c = cache_row.clone();
        let toast_c = Rc::clone(&on_toast);
        clear_btn.connect_clicked(move |_| {
            if cache_dir_c.exists() {
                let _ = std::fs::remove_dir_all(&cache_dir_c);
            }
            row_c.set_subtitle(&describe_cache(&cache_dir_c));
            toast_c("Cleared cached remote icons".to_string());
        });
    }
    cache_row.add_suffix(&clear_btn);

    let tui_icons_row = adw::SwitchRow::builder()
        .title("TUI Graphical App Icons")
        .subtitle("Render PNG/SVG icons in supported terminals (Kitty, Foot, Ghostty)")
        .active(config.borrow().tui_icons)
        .build();
    {
        let cfg = Rc::clone(&config);
        let cb = Rc::clone(&on_change);
        tui_icons_row.connect_active_notify(move |row| {
            let active = row.is_active();
            {
                let mut c = cfg.borrow_mut();
                if c.tui_icons == active {
                    return;
                }
                c.tui_icons = active;
                let _ = c.save();
            }
            cb(&cfg.borrow());
        });
    }

    storage.add(&dir_row);
    storage.add(&cache_row);
    storage.add(&tui_icons_row);

    page.add(&appearance);
    page.add(&sources);
    page.add(&storage);
    dialog.add(&page);
    dialog.present(Some(parent));
}

fn describe_cache(dir: &Path) -> String {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return "0 cached icons (0 KB)".to_string();
    };
    let mut count = 0usize;
    let mut bytes = 0u64;
    for entry in entries.flatten() {
        if let Ok(meta) = entry.metadata() {
            if meta.is_file() {
                count += 1;
                bytes += meta.len();
            }
        }
    }
    let kb = bytes / 1024;
    format!("{count} cached icons ({kb} KB)")
}
