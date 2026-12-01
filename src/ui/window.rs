use std::cell::RefCell;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;

use crate::backend::runner::TaskRunnerHandle;
use crate::config::{AppConfig, ThemeMode};
use crate::model::{PackageSummary, TaskEvent};
use crate::ui::appimages_page::AppImagesPage;
use crate::ui::detail_pane::DetailPane;
use crate::ui::installed_page::InstalledPage;
use crate::ui::processes_page::ProcessesPage;
use crate::ui::runtime;
use crate::ui::search_page::SearchPage;
use crate::ui::settings_dialog::show_settings_dialog;
use crate::ui::task_drawer::TaskDrawer;
use crate::ui::updates_page::UpdatesPage;

const APP_ICON_BYTES: &[u8] = include_bytes!("../../assets/imperium-arcore.png");

pub fn build_window(app: &adw::Application) -> adw::ApplicationWindow {
    let config = Rc::new(RefCell::new(AppConfig::load()));

    let (task_runner, task_rx) = TaskRunnerHandle::spawn(runtime().handle());
    task_runner.set_helper_preference(config.borrow().aur_helper);
    task_runner.set_appimage_dir(config.borrow().appimage_dir.clone());
    task_runner.set_remember_password(config.borrow().remember_password);

    let toast_overlay = adw::ToastOverlay::new();
    let on_toast: Rc<dyn Fn(String)> = {
        let overlay = toast_overlay.clone();
        Rc::new(move |msg: String| {
            let toast = adw::Toast::new("");
            toast.set_use_markup(false);
            toast.set_title(&msg);
            toast.set_timeout(3);
            overlay.add_toast(toast);
        })
    };

    let content_stack = gtk4::Stack::new();
    content_stack.set_hexpand(true);
    content_stack.set_vexpand(true);
    content_stack.set_transition_type(gtk4::StackTransitionType::SlideLeftRight);
    content_stack.set_transition_duration(180);

    let last_tab: Rc<RefCell<String>> = Rc::new(RefCell::new("explore".to_string()));

    let detail_pane = DetailPane::new(task_runner.clone(), Rc::clone(&on_toast));
    {
        let stack_c = content_stack.clone();
        let last_c = Rc::clone(&last_tab);
        detail_pane.set_on_back(Rc::new(move || {
            let prev = last_c.borrow().clone();
            stack_c.set_visible_child_name(&prev);
        }));
    }

    let on_inspect: Rc<dyn Fn(PackageSummary)> = {
        let stack_c = content_stack.clone();
        let last_c = Rc::clone(&last_tab);
        let detail_c = detail_pane.clone();
        Rc::new(move |pkg: PackageSummary| {
            if let Some(cur) = stack_c.visible_child_name() {
                let cur_str = cur.as_str();
                if cur_str != "detail" {
                    *last_c.borrow_mut() = cur_str.to_string();
                }
            }
            detail_c.show_package(pkg);
            stack_c.set_visible_child_name("detail");
        })
    };

    let search_page = SearchPage::new(
        task_runner.clone(),
        config.borrow().default_source.to_source_filter(),
        Rc::clone(&on_inspect),
        Rc::clone(&on_toast),
    );
    let installed_page = InstalledPage::new(
        task_runner.clone(),
        Rc::clone(&on_inspect),
        Rc::clone(&on_toast),
    );
    let appimages_page = AppImagesPage::new(
        task_runner.clone(),
        Rc::clone(&config),
        Rc::clone(&on_inspect),
        Rc::clone(&on_toast),
    );
    let processes_page = ProcessesPage::new(Rc::clone(&on_toast));

    let updates_badge = gtk4::Label::new(None);
    updates_badge.add_css_class("nav-updates-badge");
    updates_badge.set_visible(false);

    let on_updates_count: Rc<dyn Fn(usize)> = {
        let badge = updates_badge.clone();
        Rc::new(move |count: usize| {
            if count > 0 {
                badge.set_text(&count.to_string());
                badge.set_visible(true);
            } else {
                badge.set_visible(false);
            }
        })
    };

    let updates_page = UpdatesPage::new(
        task_runner.clone(),
        on_updates_count,
        Rc::clone(&on_inspect),
        Rc::clone(&on_toast),
    );

    {
        let inst_c = installed_page.clone();
        let ai_c = appimages_page.clone();
        detail_pane.set_on_appimage_changed(Rc::new(move || {
            ai_c.reload();
            inst_c.reload();
        }));
    }

    content_stack.add_named(search_page.widget(), Some("explore"));
    content_stack.add_named(installed_page.widget(), Some("installed"));
    content_stack.add_named(appimages_page.widget(), Some("appimages"));
    content_stack.add_named(processes_page.widget(), Some("processes"));
    content_stack.add_named(updates_page.widget(), Some("updates"));
    content_stack.add_named(detail_pane.widget(), Some("detail"));
    content_stack.set_visible_child_name("explore");

    let drawer = TaskDrawer::new(task_runner.clone());

    let header = adw::HeaderBar::new();
    header.add_css_class("storefront-header");

    let brand_box = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    brand_box.set_margin_start(4);
    brand_box.append(&build_brand_logo(26));
    let brand_title = gtk4::Label::new(Some("Imperium Arcore"));
    brand_title.add_css_class("heading");
    brand_box.append(&brand_title);
    header.pack_start(&brand_box);

    let nav_pill_group = gtk4::Box::new(gtk4::Orientation::Horizontal, 4);
    nav_pill_group.add_css_class("nav-pill-group");

    let nav_explore = make_nav_pill("compass-symbolic", "Explore", None, None);
    nav_explore.set_active(true);

    let nav_installed = make_nav_pill(
        "package-x-generic-symbolic",
        "Installed",
        Some(&nav_explore),
        None,
    );

    let nav_appimages = make_nav_pill(
        "application-x-executable-symbolic",
        "AppImages",
        Some(&nav_explore),
        None,
    );

    let nav_processes = make_nav_pill(
        "utilities-system-monitor-symbolic",
        "Processes",
        Some(&nav_explore),
        None,
    );

    let nav_updates = make_nav_pill(
        "software-update-available-symbolic",
        "Updates",
        Some(&nav_explore),
        Some(&updates_badge),
    );

    nav_pill_group.append(&nav_explore);
    nav_pill_group.append(&nav_installed);
    nav_pill_group.append(&nav_appimages);
    nav_pill_group.append(&nav_processes);
    nav_pill_group.append(&nav_updates);
    header.set_title_widget(Some(&nav_pill_group));

    let settings_btn = gtk4::Button::from_icon_name("emblem-system-symbolic");
    settings_btn.add_css_class("flat");
    settings_btn.set_tooltip_text(Some("Settings"));
    header.pack_end(&settings_btn);

    let omni_search = gtk4::SearchEntry::new();
    omni_search.set_placeholder_text(Some("Search apps... (Ctrl+K)"));
    omni_search.add_css_class("omni-search");
    header.pack_end(&omni_search);

    let main_col = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    main_col.set_hexpand(true);
    main_col.set_vexpand(true);
    main_col.append(&header);
    main_col.append(&content_stack);
    main_col.append(drawer.widget());

    toast_overlay.set_child(Some(&main_col));

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("Imperium Arcore")
        .default_width(1320)
        .default_height(840)
        .content(&toast_overlay)
        .build();
    window.add_css_class("storefront-window");
    apply_theme(&window, config.borrow().theme);

    let navigate_to: Rc<dyn Fn(&str)> = {
        let stack_c = content_stack.clone();
        let last_c = Rc::clone(&last_tab);
        let b_exp = nav_explore.clone();
        let b_inst = nav_installed.clone();
        let b_ai = nav_appimages.clone();
        let b_proc = nav_processes.clone();
        let b_upd = nav_updates.clone();
        let inst_p = installed_page.clone();
        let ai_p = appimages_page.clone();
        let proc_p = processes_page.clone();
        Rc::new(move |target: &str| {
            *last_c.borrow_mut() = target.to_string();
            stack_c.set_visible_child_name(target);
            proc_p.set_active(target == "processes");
            match target {
                "explore" => {
                    if !b_exp.is_active() {
                        b_exp.set_active(true);
                    }
                }
                "installed" => {
                    inst_p.ensure_loaded();
                    if !b_inst.is_active() {
                        b_inst.set_active(true);
                    }
                }
                "appimages" => {
                    ai_p.ensure_loaded();
                    if !b_ai.is_active() {
                        b_ai.set_active(true);
                    }
                }
                "processes" => {
                    if !b_proc.is_active() {
                        b_proc.set_active(true);
                    }
                }
                "updates" => {
                    if !b_upd.is_active() {
                        b_upd.set_active(true);
                    }
                }
                _ => {}
            }
        })
    };

    for (btn, name) in [
        (&nav_explore, "explore"),
        (&nav_installed, "installed"),
        (&nav_appimages, "appimages"),
        (&nav_processes, "processes"),
        (&nav_updates, "updates"),
    ] {
        let nav = Rc::clone(&navigate_to);
        btn.connect_toggled(move |b| {
            if b.is_active() {
                nav(name);
            }
        });
    }

    {
        let nav = Rc::clone(&navigate_to);
        let sp = search_page.clone();
        omni_search.connect_search_changed(move |entry| {
            let text = entry.text().to_string();
            if !text.trim().is_empty() {
                nav("explore");
            }
            sp.set_query(&text);
        });
    }

    {
        let win_c = window.clone();
        let cfg_c = Rc::clone(&config);
        let runner_c = task_runner.clone();
        let search_c = search_page.clone();
        let toast_c = Rc::clone(&on_toast);
        settings_btn.connect_clicked(move |_| {
            let win_inner = win_c.clone();
            let runner_inner = runner_c.clone();
            let search_inner = search_c.clone();
            show_settings_dialog(
                &win_c,
                Rc::clone(&cfg_c),
                Rc::new(move |updated: &AppConfig| {
                    apply_theme(&win_inner, updated.theme);
                    search_inner.set_source_filter(updated.default_source.to_source_filter());
                    runner_inner.set_helper_preference(updated.aur_helper);
                    runner_inner.set_appimage_dir(updated.appimage_dir.clone());
                    runner_inner.set_remember_password(updated.remember_password);
                }),
                Rc::clone(&toast_c),
            );
        });
    }

    let key_ctrl = gtk4::EventControllerKey::new();
    {
        let search_c = omni_search.clone();
        let stack_c = content_stack.clone();
        let last_c = Rc::clone(&last_tab);
        let drawer_c = drawer.clone();
        key_ctrl.connect_key_pressed(move |_, key, _, mods| {
            if mods.contains(gtk4::gdk::ModifierType::CONTROL_MASK)
                && (key == gtk4::gdk::Key::k || key == gtk4::gdk::Key::K)
            {
                search_c.grab_focus();
                return glib::Propagation::Stop;
            }
            if mods.contains(gtk4::gdk::ModifierType::CONTROL_MASK)
                && (key == gtk4::gdk::Key::l || key == gtk4::gdk::Key::L)
            {
                let vis = !drawer_c.widget().is_visible();
                drawer_c.widget().set_visible(vis);
                if vis {
                    drawer_c.toggle_expanded();
                }
                return glib::Propagation::Stop;
            }
            if key == gtk4::gdk::Key::Escape {
                if let Some(cur) = stack_c.visible_child_name() {
                    if cur.as_str() == "detail" {
                        let prev = last_c.borrow().clone();
                        stack_c.set_visible_child_name(&prev);
                        return glib::Propagation::Stop;
                    }
                }
            }
            glib::Propagation::Proceed
        });
    }
    window.add_controller(key_ctrl);

    {
        let drawer_c = drawer.clone();
        let toast_c = Rc::clone(&on_toast);
        let search_c = search_page.clone();
        let installed_c = installed_page.clone();
        let appimages_c = appimages_page.clone();
        let updates_c = updates_page.clone();
        let detail_c = detail_pane.clone();
        glib::spawn_future_local(async move {
            while let Ok(event) = task_rx.recv().await {
                drawer_c.handle_event(&event);
                if let TaskEvent::Finished {
                    label,
                    success,
                    message,
                } = event
                {
                    if success {
                        crate::backend::featured::clear_page_cache();
                        toast_c(format!("Completed: {label}"));
                        search_c.refresh_current();
                        installed_c.reload();
                        appimages_c.reload();
                        updates_c.reload();
                        detail_c.reload_current();
                    } else {
                        toast_c(format!("Failed: {message}"));
                    }
                }
            }
        });
    }

    window.present();
    window
}

fn make_nav_pill(
    icon_name: &str,
    label: &str,
    group: Option<&gtk4::ToggleButton>,
    trailing: Option<&gtk4::Label>,
) -> gtk4::ToggleButton {
    let btn = gtk4::ToggleButton::new();
    btn.add_css_class("top-nav-pill");
    if let Some(g) = group {
        btn.set_group(Some(g));
    }
    let inner = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
    let icon = gtk4::Image::from_icon_name(icon_name);
    icon.set_pixel_size(15);
    inner.append(&icon);
    inner.append(&gtk4::Label::new(Some(label)));
    if let Some(badge) = trailing {
        inner.append(badge);
    }
    btn.set_child(Some(&inner));
    btn
}

fn build_brand_logo(size: i32) -> gtk4::Image {
    let bytes = glib::Bytes::from_static(APP_ICON_BYTES);
    if let Ok(tex) = gtk4::gdk::Texture::from_bytes(&bytes) {
        let img = gtk4::Image::from_paintable(Some(&tex));
        img.set_pixel_size(size);
        return img;
    }
    let img = gtk4::Image::from_icon_name("system-software-install-symbolic");
    img.set_pixel_size(size);
    img
}

fn apply_theme(window: &adw::ApplicationWindow, mode: ThemeMode) {
    let mgr = adw::StyleManager::default();
    match mode {
        ThemeMode::System => {
            mgr.set_color_scheme(adw::ColorScheme::Default);
            if mgr.is_dark() {
                window.remove_css_class("light-theme");
            } else {
                window.add_css_class("light-theme");
            }
        }
        ThemeMode::Dark => {
            mgr.set_color_scheme(adw::ColorScheme::ForceDark);
            window.remove_css_class("light-theme");
        }
        ThemeMode::Light => {
            mgr.set_color_scheme(adw::ColorScheme::ForceLight);
            window.add_css_class("light-theme");
        }
    }
}
