use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::backend::{auth, flatpak, icons, pacman, runner};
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

    let security = adw::PreferencesGroup::builder()
        .title("Security & Authentication")
        .description("Optional local sudo password caching to skip repeated prompts")
        .build();

    let initially_saved = config.borrow().remember_password && auth::has_saved_password();
    let suppress_toggle = Rc::new(Cell::new(false));
    let auth_row = adw::SwitchRow::builder()
        .title("Remember Sudo Password (Optional)")
        .subtitle(if initially_saved {
            "Enabled — stored locally with chmod 600 (never transmitted)"
        } else {
            "Off — ask via Polkit (pkexec) for every privileged action"
        })
        .active(initially_saved)
        .build();

    {
        let parent_c = parent.clone();
        let cfg = Rc::clone(&config);
        let cb = Rc::clone(&on_change);
        let toast_c = Rc::clone(&on_toast);
        let suppress = Rc::clone(&suppress_toggle);
        auth_row.connect_active_notify(move |row| {
            if suppress.get() {
                return;
            }
            let want_on = row.is_active();
            if !want_on {
                auth::clear_password();
                {
                    let mut c = cfg.borrow_mut();
                    c.remember_password = false;
                    let _ = c.save();
                }
                row.set_subtitle("Off — ask via Polkit (pkexec) for every privileged action");
                cb(&cfg.borrow());
                toast_c("Wiped saved sudo password".to_string());
                return;
            }

            let disclaimer = adw::AlertDialog::builder()
                .heading("Use at Your Own Risk")
                .body(
                    "Before enabling saved sudo authentication, please read carefully:\n\n\
                     • You must trust Imperium Arcore — this feature is 100% optional and OFF by default.\n\
                     • We do NOT collect, log, or transmit your password or any personal data anywhere. The project is fully open-source (MIT).\n\
                     • Your password is stored locally only (~/.config/imperium-arcore/.auth_vault, chmod 600) and passed to sudo through a temporary RAM-only askpass helper.\n\
                     • Storing a sudo password on disk carries inherent local security risk — use it at your own risk. Disable this switch anytime to securely wipe it.",
                )
                .build();
            disclaimer.add_response("cancel", "Cancel");
            disclaimer.add_response("accept", "I Trust & Understand — Continue");
            disclaimer.set_response_appearance("accept", adw::ResponseAppearance::Destructive);
            disclaimer.set_default_response(Some("cancel"));
            disclaimer.set_close_response("cancel");

            let row_c = row.clone();
            let parent_i = parent_c.clone();
            let cfg_i = Rc::clone(&cfg);
            let cb_i = Rc::clone(&cb);
            let toast_i = Rc::clone(&toast_c);
            let sup_i = Rc::clone(&suppress);
            disclaimer.connect_response(None, move |_, resp| {
                if resp != "accept" {
                    sup_i.set(true);
                    row_c.set_active(false);
                    sup_i.set(false);
                    return;
                }
                show_password_entry_dialog(
                    &parent_i,
                    row_c.clone(),
                    Rc::clone(&sup_i),
                    Rc::clone(&cfg_i),
                    Rc::clone(&cb_i),
                    Rc::clone(&toast_i),
                );
            });
            disclaimer.present(Some(&parent_c));
        });
    }

    security.add(&auth_row);

    let partners = adw::PreferencesGroup::builder()
        .title("Community & Partner Stores")
        .description("Explore companion Arch & Linux app stores from our community")
        .build();

    let aur_store_row = adw::ActionRow::builder()
        .title("AUR-store")
        .subtitle("Fast, lightweight dedicated AUR storefront by TheFarNickel")
        .build();
    let aur_store_btn =
        gtk4::LinkButton::with_label("https://github.com/TheFarNickel/AUR-store", "GitHub ↗");
    aur_store_btn.set_valign(gtk4::Align::Center);
    aur_store_btn.add_css_class("subtle-pill-btn");
    aur_store_row.add_suffix(&aur_store_btn);

    let flatstore_row = adw::ActionRow::builder()
        .title("FlatStore")
        .subtitle("Clean, focused Flatpak & Flathub desktop app store by whilnew")
        .build();
    let flatstore_btn =
        gtk4::LinkButton::with_label("https://github.com/whilnew/FlatStore", "GitHub ↗");
    flatstore_btn.set_valign(gtk4::Align::Center);
    flatstore_btn.add_css_class("subtle-pill-btn");
    flatstore_row.add_suffix(&flatstore_btn);

    partners.add(&aur_store_row);
    partners.add(&flatstore_row);

    page.add(&appearance);
    page.add(&sources);
    page.add(&storage);
    page.add(&security);
    page.add(&partners);
    dialog.add(&page);
    dialog.present(Some(parent));
}

fn show_password_entry_dialog(
    parent: &adw::ApplicationWindow,
    auth_row: adw::SwitchRow,
    suppress: Rc<Cell<bool>>,
    config: Rc<RefCell<AppConfig>>,
    on_change: Rc<dyn Fn(&AppConfig)>,
    on_toast: Rc<dyn Fn(String)>,
) {
    let dialog = adw::Dialog::builder()
        .title("Save Sudo Password Locally")
        .content_width(420)
        .build();

    let content = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    content.set_margin_top(16);
    content.set_margin_bottom(16);
    content.set_margin_start(18);
    content.set_margin_end(18);

    let pass_entry = adw::PasswordEntryRow::builder()
        .title("Sudo Password")
        .build();

    let status_lbl = gtk4::Label::new(Some(
        "Your password will be verified with sudo and saved locally (chmod 600).",
    ));
    status_lbl.add_css_class("dim-label");
    status_lbl.set_wrap(true);
    status_lbl.set_xalign(0.0);

    let group = adw::PreferencesGroup::new();
    group.add(&pass_entry);
    content.append(&group);
    content.append(&status_lbl);

    let btn_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    btn_row.set_halign(gtk4::Align::End);
    let cancel_btn = gtk4::Button::with_label("Cancel");
    cancel_btn.add_css_class("subtle-pill-btn");
    let save_btn = gtk4::Button::with_label("Verify & Save");
    save_btn.add_css_class("cyan-action-btn");
    btn_row.append(&cancel_btn);
    btn_row.append(&save_btn);
    content.append(&btn_row);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&adw::HeaderBar::new());
    toolbar.set_content(Some(&content));
    dialog.set_child(Some(&toolbar));

    let saved_ok = Rc::new(Cell::new(false));
    {
        let auth_r = auth_row.clone();
        let sup = Rc::clone(&suppress);
        let ok_flag = Rc::clone(&saved_ok);
        dialog.connect_closed(move |_| {
            if !ok_flag.get() {
                sup.set(true);
                auth_r.set_active(false);
                sup.set(false);
            }
        });
    }
    {
        let d = dialog.clone();
        cancel_btn.connect_clicked(move |_| {
            d.close();
        });
    }
    {
        let d = dialog.clone();
        let auth_r = auth_row.clone();
        let ok_flag = Rc::clone(&saved_ok);
        let status_c = status_lbl.clone();
        let pass_c = pass_entry.clone();
        save_btn.connect_clicked(move |btn| {
            let pwd = pass_c.text().to_string();
            if pwd.is_empty() {
                status_c.set_text("Please enter your sudo password first.");
                return;
            }
            btn.set_sensitive(false);
            btn.set_label("Verifying...");
            status_c.set_text("Verifying password with sudo...");

            let (tx, rx) = async_channel::bounded(1);
            let pwd_check = pwd.clone();
            runtime().spawn(async move {
                let valid = auth::verify_sudo_password(&pwd_check).await;
                let _ = tx.send(valid).await;
            });

            let btn_c = btn.clone();
            let d_c = d.clone();
            let auth_i = auth_r.clone();
            let ok_i = Rc::clone(&ok_flag);
            let status_i = status_c.clone();
            let cfg_i = Rc::clone(&config);
            let cb_i = Rc::clone(&on_change);
            let toast_i = Rc::clone(&on_toast);
            glib::spawn_future_local(async move {
                if let Ok(valid) = rx.recv().await {
                    if valid {
                        match auth::save_password(&pwd) {
                            Ok(()) => {
                                ok_i.set(true);
                                {
                                    let mut c = cfg_i.borrow_mut();
                                    c.remember_password = true;
                                    let _ = c.save();
                                }
                                auth_i.set_subtitle(
                                    "Enabled — stored locally with chmod 600 (never transmitted)",
                                );
                                cb_i(&cfg_i.borrow());
                                toast_i("Saved sudo password locally (chmod 600)".to_string());
                                d_c.close();
                            }
                            Err(err) => {
                                btn_c.set_sensitive(true);
                                btn_c.set_label("Verify & Save");
                                status_i.set_text(&format!("Failed to save password: {err}"));
                            }
                        }
                    } else {
                        btn_c.set_sensitive(true);
                        btn_c.set_label("Verify & Save");
                        status_i.set_text("Incorrect sudo password. Please try again.");
                    }
                }
            });
        });
    }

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
