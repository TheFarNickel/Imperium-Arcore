use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::backend::aur::AurClient;
use crate::backend::runner::TaskRunnerHandle;
use crate::backend::{appimage, flatpak, pacman};
use crate::model::{
    AppImageEntry, PackageDetail, PackageSource, PackageSummary, StoreError, TaskKind,
};
use crate::ui::icons::build_package_icon;
use crate::ui::runtime;
use crate::ui::widgets::{
    build_installed_badge, build_metadata_tile, build_source_badge, confirm_uninstall_chain,
};

#[derive(Clone)]
pub struct DetailPane {
    root: gtk4::Box,
    back_label: gtk4::Label,
    content_stack: gtk4::Stack,
    body_box: gtk4::Box,
    runner: TaskRunnerHandle,
    current: Rc<RefCell<Option<PackageSummary>>>,
    load_gen: Rc<Cell<u64>>,
    on_toast: Rc<dyn Fn(String)>,
    on_back: Rc<RefCell<Option<Rc<dyn Fn()>>>>,
    on_appimage_changed: Rc<RefCell<Option<Rc<dyn Fn()>>>>,
}

impl DetailPane {
    pub fn new(runner: TaskRunnerHandle, on_toast: Rc<dyn Fn(String)>) -> Self {
        let root = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(true);
        root.add_css_class("obsidian-canvas");

        let top_bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        top_bar.set_margin_top(14);
        top_bar.set_margin_bottom(8);
        top_bar.set_margin_start(24);
        top_bar.set_margin_end(24);

        let back_btn = gtk4::Button::with_label("← Back");
        back_btn.add_css_class("subtle-pill-btn");

        let back_label = gtk4::Label::new(Some("Package Inspector"));
        back_label.add_css_class("dim-label");
        back_label.set_xalign(0.0);
        back_label.set_hexpand(true);
        back_label.set_ellipsize(gtk4::pango::EllipsizeMode::End);

        let refresh_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
        refresh_btn.add_css_class("subtle-pill-btn");
        refresh_btn.set_tooltip_text(Some("Reload metadata"));

        top_bar.append(&back_btn);
        top_bar.append(&back_label);
        top_bar.append(&refresh_btn);
        root.append(&top_bar);

        let content_stack = gtk4::Stack::new();
        content_stack.set_hexpand(true);
        content_stack.set_vexpand(true);
        content_stack.set_transition_type(gtk4::StackTransitionType::Crossfade);

        let spinner = gtk4::Spinner::new();
        spinner.set_spinning(true);
        spinner.set_size_request(36, 36);
        let loading = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        loading.set_valign(gtk4::Align::Center);
        loading.set_halign(gtk4::Align::Center);
        loading.append(&spinner);
        loading.append(&gtk4::Label::new(Some("Loading package metadata...")));
        content_stack.add_named(&loading, Some("loading"));

        let body_box = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
        body_box.set_margin_top(6);
        body_box.set_margin_bottom(28);
        body_box.set_margin_start(24);
        body_box.set_margin_end(24);

        let clamp = adw::Clamp::builder()
            .maximum_size(1060)
            .tightening_threshold(760)
            .child(&body_box)
            .build();

        let scrolled = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vexpand(true)
            .child(&clamp)
            .build();
        content_stack.add_named(&scrolled, Some("detail"));

        root.append(&content_stack);

        let pane = Self {
            root,
            back_label,
            content_stack,
            body_box,
            runner,
            current: Rc::new(RefCell::new(None)),
            load_gen: Rc::new(Cell::new(0)),
            on_toast,
            on_back: Rc::new(RefCell::new(None)),
            on_appimage_changed: Rc::new(RefCell::new(None)),
        };

        {
            let on_back = Rc::clone(&pane.on_back);
            back_btn.connect_clicked(move |_| {
                if let Some(cb) = on_back.borrow().as_ref() {
                    cb();
                }
            });
        }
        {
            let p = pane.clone();
            refresh_btn.connect_clicked(move |_| {
                p.reload_current();
            });
        }

        pane
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.root
    }

    pub fn set_on_back(&self, cb: Rc<dyn Fn()>) {
        *self.on_back.borrow_mut() = Some(cb);
    }

    pub fn set_on_appimage_changed(&self, cb: Rc<dyn Fn()>) {
        *self.on_appimage_changed.borrow_mut() = Some(cb);
    }

    pub fn reload_current(&self) {
        if let Some(cur) = self.current.borrow().clone() {
            self.show_package(cur);
        }
    }

    pub fn show_package(&self, summary: PackageSummary) {
        *self.current.borrow_mut() = Some(summary.clone());
        self.back_label
            .set_text(&format!("{}  ·  {}", summary.name, summary.source.label()));

        let next_gen = self.load_gen.get().wrapping_add(1);
        self.load_gen.set(next_gen);

        if summary.source == PackageSource::AppImage {
            if let Ok(detail) = appimage::get_appimage_detail(&summary.id) {
                self.render_detail(detail);
                return;
            }
        }

        let instant = PackageDetail {
            summary: summary.clone(),
            package_base: None,
            url: None,
            maintainer: None,
            licenses: Vec::new(),
            depends: Vec::new(),
            make_depends: Vec::new(),
            opt_depends: Vec::new(),
            permissions: Vec::new(),
            installed_size: None,
            download_size: None,
            screenshots: Vec::new(),
            appimage: None,
            can_launch: summary.installed,
        };
        self.render_detail(instant);

        let (tx, rx) = async_channel::bounded(1);
        runtime().spawn(async move {
            let res = fetch_detail(&summary).await;
            let _ = tx.send(res).await;
        });

        let pane = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(Ok(detail)) = rx.recv().await {
                if pane.load_gen.get() != next_gen {
                    return;
                }
                *pane.current.borrow_mut() = Some(detail.summary.clone());
                pane.render_detail(detail);
            }
        });
    }

    fn render_detail(&self, detail: PackageDetail) {
        while let Some(child) = self.body_box.first_child() {
            self.body_box.remove(&child);
        }

        let summary = detail.summary.clone();

        let hero_card = gtk4::Box::new(gtk4::Orientation::Horizontal, 18);
        hero_card.add_css_class("obsidian-panel");
        hero_card.set_hexpand(true);

        let icon = build_package_icon(&summary, 68);
        icon.set_valign(gtk4::Align::Center);
        hero_card.append(&icon);

        let title_col = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
        title_col.set_hexpand(true);
        title_col.set_valign(gtk4::Align::Center);

        let title = gtk4::Label::new(Some(&summary.name));
        title.add_css_class("hero-title");
        title.set_xalign(0.0);
        title.set_ellipsize(gtk4::pango::EllipsizeMode::End);

        let sub_text = if summary.version.is_empty() {
            summary.id.clone()
        } else {
            format!("{}  ·  {}", summary.id, summary.version)
        };
        let subtitle = gtk4::Label::new(Some(&sub_text));
        subtitle.add_css_class("dim-label");
        subtitle.set_xalign(0.0);
        subtitle.set_selectable(true);

        let badges = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        badges.append(&build_source_badge(&summary.source));
        if summary.installed {
            badges.append(&build_installed_badge());
        }
        if summary.out_of_date.is_some() {
            let ood = gtk4::Label::new(Some("Flagged Out-of-Date"));
            ood.add_css_class("source-badge");
            ood.add_css_class("badge-chaotic");
            badges.append(&ood);
        }

        title_col.append(&title);
        title_col.append(&subtitle);
        title_col.append(&badges);
        hero_card.append(&title_col);

        let actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        actions.set_valign(gtk4::Align::Center);

        if summary.installed {
            let launch_btn = gtk4::Button::with_label("Launch");
            launch_btn.add_css_class("cyan-action-btn");
            let s_c = summary.clone();
            let toast_c = Rc::clone(&self.on_toast);
            launch_btn.connect_clicked(move |_| {
                launch_summary(&s_c, &toast_c);
            });
            actions.append(&launch_btn);

            if summary.source != PackageSource::AppImage {
                let edit_launcher_btn = gtk4::Button::with_label("Edit Launcher");
                edit_launcher_btn.add_css_class("subtle-pill-btn");
                let pane_c = self.clone();
                let s_c = summary.clone();
                edit_launcher_btn.connect_clicked(move |_| {
                    pane_c.open_desktop_editor_for(&s_c);
                });
                actions.append(&edit_launcher_btn);
            }
        }

        if summary.source != PackageSource::AppImage {
            let install_btn = gtk4::Button::with_label(if summary.installed {
                "Reinstall"
            } else {
                "Install"
            });
            install_btn.add_css_class(if summary.installed {
                "subtle-pill-btn"
            } else {
                "cyan-action-btn"
            });
            let runner_c = self.runner.clone();
            let toast_c = Rc::clone(&self.on_toast);
            let s_c = summary.clone();
            install_btn.connect_clicked(move |btn| {
                let queued = runner_c.enqueue(TaskKind::Install {
                    id: s_c.id.clone(),
                    name: s_c.name.clone(),
                    source: s_c.source.clone(),
                });
                if queued {
                    btn.set_label("Installing...");
                    btn.set_sensitive(false);
                    toast_c(format!("Queued install for {}", s_c.name));
                } else {
                    toast_c(format!("{} is already queued", s_c.name));
                }
            });
            actions.append(&install_btn);
        } else if !summary.installed {
            if let Some(repo) = appimage::lookup_catalog_repo(&summary.id) {
                let install_btn = gtk4::Button::with_label("Install from GitHub");
                install_btn.add_css_class("cyan-action-btn");
                let runner_c = self.runner.clone();
                let toast_c = Rc::clone(&self.on_toast);
                let repo_s = repo.to_string();
                let pkg_name = summary.name.clone();
                install_btn.connect_clicked(move |btn| {
                    let queued = runner_c.enqueue(TaskKind::DownloadAppImageGitHub {
                        repo: repo_s.clone(),
                    });
                    if queued {
                        btn.set_label("Downloading...");
                        btn.set_sensitive(false);
                        toast_c(format!("Downloading {pkg_name} from GitHub Releases..."));
                    } else {
                        toast_c(format!("{pkg_name} is already downloading"));
                    }
                });
                actions.append(&install_btn);
            }
        }

        if let Some(ref ai_entry) = detail.appimage {
            let edit_btn = gtk4::Button::with_label("Edit");
            edit_btn.add_css_class("subtle-pill-btn");
            {
                let entry_c = ai_entry.clone();
                let pane_c = self.clone();
                edit_btn.connect_clicked(move |_| {
                    pane_c.show_edit_appimage_dialog(entry_c.clone());
                });
            }
            actions.append(&edit_btn);

            if let Some(ref repo) = ai_entry.github_repo {
                if !repo.trim().is_empty() {
                    let upd_btn = gtk4::Button::with_label("Update GitHub");
                    upd_btn.add_css_class("gold-action-btn");
                    let runner_c = self.runner.clone();
                    let entry_id = ai_entry.id.clone();
                    let entry_name = ai_entry.name.clone();
                    upd_btn.connect_clicked(move |_| {
                        runner_c.enqueue(TaskKind::UpdateAppImage {
                            id: entry_id.clone(),
                            name: entry_name.clone(),
                        });
                    });
                    actions.append(&upd_btn);
                }
            }
        }

        if summary.installed {
            let remove_btn = gtk4::Button::with_label("Remove");
            remove_btn.add_css_class("danger-pill-btn");
            let pane_c = self.clone();
            let s_c = summary.clone();
            remove_btn.connect_clicked(move |btn| {
                let pane_inner = pane_c.clone();
                let s_inner = s_c.clone();
                confirm_uninstall_chain(
                    btn,
                    s_c.name.clone(),
                    Rc::clone(&pane_c.on_toast),
                    Rc::new(move || {
                        if s_inner.source == PackageSource::AppImage {
                            match appimage::remove_appimage(&s_inner.id) {
                                Ok(()) => {
                                    (pane_inner.on_toast)(format!(
                                        "Removed AppImage {}",
                                        s_inner.name
                                    ));
                                    if let Some(cb) =
                                        pane_inner.on_appimage_changed.borrow().as_ref()
                                    {
                                        cb();
                                    }
                                    if let Some(cb) = pane_inner.on_back.borrow().as_ref() {
                                        cb();
                                    }
                                }
                                Err(err) => {
                                    (pane_inner.on_toast)(format!("Remove failed: {err}"));
                                }
                            }
                        } else {
                            pane_inner.runner.enqueue(TaskKind::Remove {
                                id: s_inner.id.clone(),
                                name: s_inner.name.clone(),
                                source: s_inner.source.clone(),
                            });
                        }
                    }),
                );
            });
            actions.append(&remove_btn);
        }

        hero_card.append(&actions);
        self.body_box.append(&hero_card);

        let meta_strip = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        meta_strip.set_homogeneous(true);

        let third_label;
        let third_value;
        if let Some(ref ai) = detail.appimage {
            third_label = "GITHUB REPO";
            third_value = ai
                .github_repo
                .clone()
                .unwrap_or_else(|| "Local file".to_string());
        } else if let Some(votes) = summary.votes {
            third_label = "AUR VOTES";
            third_value = format!("★ {votes}");
        } else if let Some(ref size) = detail.installed_size {
            third_label = "INSTALLED SIZE";
            third_value = size.clone();
        } else {
            third_label = "DOWNLOAD SIZE";
            third_value = detail
                .download_size
                .clone()
                .unwrap_or_else(|| "-".to_string());
        }

        let fourth_value = if !detail.licenses.is_empty() {
            detail.licenses.join(", ")
        } else {
            detail
                .maintainer
                .clone()
                .unwrap_or_else(|| "-".to_string())
        };

        meta_strip.append(&build_metadata_tile("VERSION", &summary.version));
        meta_strip.append(&build_metadata_tile("SOURCE", summary.source.label()));
        meta_strip.append(&build_metadata_tile(third_label, &third_value));
        meta_strip.append(&build_metadata_tile("LICENSE", &fourth_value));
        self.body_box.append(&meta_strip);

        let tab_bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
        let tab_overview = gtk4::ToggleButton::with_label("Overview");
        tab_overview.add_css_class("inspector-tab");
        tab_overview.set_active(true);

        let tab_deps = gtk4::ToggleButton::with_label("Dependencies");
        tab_deps.add_css_class("inspector-tab");
        tab_deps.set_group(Some(&tab_overview));

        let tab_pkgbuild = gtk4::ToggleButton::with_label("PKGBUILD");
        tab_pkgbuild.add_css_class("inspector-tab");
        tab_pkgbuild.set_group(Some(&tab_overview));

        let tab_perms = gtk4::ToggleButton::with_label("Permissions & Files");
        tab_perms.add_css_class("inspector-tab");
        tab_perms.set_group(Some(&tab_overview));

        tab_bar.append(&tab_overview);
        tab_bar.append(&tab_deps);
        tab_bar.append(&tab_pkgbuild);
        tab_bar.append(&tab_perms);
        self.body_box.append(&tab_bar);

        let tab_stack = gtk4::Stack::new();
        tab_stack.set_transition_type(gtk4::StackTransitionType::Crossfade);

        let pkgbase = detail
            .package_base
            .clone()
            .unwrap_or_else(|| summary.id.clone());
        tab_stack.add_named(&self.build_overview_tab(&detail), Some("overview"));
        tab_stack.add_named(&self.build_deps_tab(&detail), Some("deps"));
        tab_stack.add_named(&self.build_pkgbuild_tab(&summary, &pkgbase), Some("pkgbuild"));
        tab_stack.add_named(&self.build_permissions_tab(&detail), Some("perms"));

        for (btn, name) in [
            (&tab_overview, "overview"),
            (&tab_deps, "deps"),
            (&tab_pkgbuild, "pkgbuild"),
            (&tab_perms, "perms"),
        ] {
            let stack_c = tab_stack.clone();
            btn.connect_toggled(move |b| {
                if b.is_active() {
                    stack_c.set_visible_child_name(name);
                }
            });
        }

        self.body_box.append(&tab_stack);
        self.content_stack.set_visible_child_name("detail");
    }

    fn build_overview_tab(&self, detail: &PackageDetail) -> gtk4::Box {
        let box_v = gtk4::Box::new(gtk4::Orientation::Vertical, 14);

        let desc_panel = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        desc_panel.add_css_class("obsidian-panel");

        let desc_heading = gtk4::Label::new(Some("ABOUT"));
        desc_heading.add_css_class("meta-tile-label");
        desc_heading.set_xalign(0.0);

        let desc_body = gtk4::Label::new(Some(if detail.summary.description.is_empty() {
            "No description available."
        } else {
            &detail.summary.description
        }));
        desc_body.set_xalign(0.0);
        desc_body.set_wrap(true);
        desc_body.set_selectable(true);

        desc_panel.append(&desc_heading);
        desc_panel.append(&desc_body);

        if let Some(ref maint) = detail.maintainer {
            let m_lbl = gtk4::Label::new(Some(&format!("Maintainer: {maint}")));
            m_lbl.add_css_class("dim-label");
            m_lbl.set_xalign(0.0);
            m_lbl.set_selectable(true);
            desc_panel.append(&m_lbl);
        }

        if let Some(ref url) = detail.url {
            if !url.trim().is_empty() {
                let link = gtk4::LinkButton::with_label(url, url);
                link.set_halign(gtk4::Align::Start);
                desc_panel.append(&link);
            }
        }

        box_v.append(&desc_panel);

        if !detail.screenshots.is_empty() {
            let shot_panel = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
            shot_panel.add_css_class("obsidian-panel");
            let sh = gtk4::Label::new(Some("SCREENSHOTS"));
            sh.add_css_class("meta-tile-label");
            sh.set_xalign(0.0);
            shot_panel.append(&sh);

            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
            for url in detail.screenshots.iter().take(4) {
                let pic = gtk4::Picture::new();
                pic.set_size_request(340, 200);
                pic.set_content_fit(gtk4::ContentFit::Cover);
                pic.set_can_shrink(true);
                row.append(&pic);

                let url_c = url.clone();
                let pic_weak = pic.downgrade();
                let (tx, rx) = async_channel::bounded::<Vec<u8>>(1);
                runtime().spawn(async move {
                    if let Ok(resp) = reqwest::get(&url_c).await {
                        if resp.status().is_success() {
                            if let Ok(bytes) = resp.bytes().await {
                                let _ = tx.send(bytes.to_vec()).await;
                            }
                        }
                    }
                });
                glib::spawn_future_local(async move {
                    if let Ok(bytes) = rx.recv().await {
                        if let Some(p) = pic_weak.upgrade() {
                            let gb = glib::Bytes::from(&bytes);
                            if let Ok(tex) = gtk4::gdk::Texture::from_bytes(&gb) {
                                p.set_paintable(Some(&tex));
                            }
                        }
                    }
                });
            }

            let sw = gtk4::ScrolledWindow::builder()
                .hscrollbar_policy(gtk4::PolicyType::Automatic)
                .vscrollbar_policy(gtk4::PolicyType::Never)
                .min_content_height(212)
                .child(&row)
                .build();
            shot_panel.append(&sw);
            box_v.append(&shot_panel);
        }

        if let Some(ref ai) = detail.appimage {
            let ai_panel = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
            ai_panel.add_css_class("obsidian-panel");

            let h = gtk4::Label::new(Some("APPIMAGE CONFIGURATION"));
            h.add_css_class("meta-tile-label");
            h.set_xalign(0.0);
            ai_panel.append(&h);

            for (k, v) in [
                ("Binary Path", ai.file_path.as_str()),
                ("Desktop Entry", ai.desktop_path.as_str()),
                (
                    "Extra Args",
                    if ai.exec_args.is_empty() {
                        "(none)"
                    } else {
                        ai.exec_args.as_str()
                    },
                ),
                (
                    "Env Vars",
                    if ai.env_vars.is_empty() {
                        "(none)"
                    } else {
                        ai.env_vars.as_str()
                    },
                ),
            ] {
                let row = gtk4::Label::new(Some(&format!("{k}: {v}")));
                row.set_xalign(0.0);
                row.set_wrap(true);
                row.set_selectable(true);
                ai_panel.append(&row);
            }

            box_v.append(&ai_panel);
        }

        box_v
    }

    fn build_deps_tab(&self, detail: &PackageDetail) -> gtk4::Box {
        let box_v = gtk4::Box::new(gtk4::Orientation::Vertical, 12);

        let req_panel = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        req_panel.add_css_class("obsidian-panel");
        let h1 = gtk4::Label::new(Some(&format!("DEPENDENCIES ({})", detail.depends.len())));
        h1.add_css_class("meta-tile-label");
        h1.set_xalign(0.0);
        req_panel.append(&h1);

        let deps_text = if detail.depends.is_empty() {
            "None listed.".to_string()
        } else {
            detail.depends.join("   ·   ")
        };
        let lbl1 = gtk4::Label::new(Some(&deps_text));
        lbl1.set_xalign(0.0);
        lbl1.set_wrap(true);
        lbl1.set_selectable(true);
        req_panel.append(&lbl1);
        box_v.append(&req_panel);

        let opt_panel = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        opt_panel.add_css_class("obsidian-panel");
        let h2 = gtk4::Label::new(Some(&format!(
            "OPTIONAL DEPENDENCIES ({})",
            detail.opt_depends.len()
        )));
        h2.add_css_class("meta-tile-label");
        h2.set_xalign(0.0);
        opt_panel.append(&h2);

        if detail.opt_depends.is_empty() {
            let none = gtk4::Label::new(Some("None listed."));
            none.add_css_class("dim-label");
            none.set_xalign(0.0);
            opt_panel.append(&none);
        } else {
            for dep in &detail.opt_depends {
                let l = gtk4::Label::new(Some(&format!("• {dep}")));
                l.set_xalign(0.0);
                l.set_wrap(true);
                l.set_selectable(true);
                opt_panel.append(&l);
            }
        }
        box_v.append(&opt_panel);

        box_v
    }

    fn build_pkgbuild_tab(&self, summary: &PackageSummary, pkgbase: &str) -> gtk4::Box {
        let box_v = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        let panel = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        panel.add_css_class("obsidian-panel");

        if summary.source != PackageSource::Aur {
            let msg = gtk4::Label::new(Some(
                "PKGBUILD preview is available for AUR packages. Official, Chaotic-AUR, Flatpak, and AppImage items use prebuilt packages or direct binaries.",
            ));
            msg.add_css_class("dim-label");
            msg.set_xalign(0.0);
            msg.set_wrap(true);
            panel.append(&msg);
            box_v.append(&panel);
            return box_v;
        }

        let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let title = gtk4::Label::new(Some("AUR PKGBUILD"));
        title.add_css_class("meta-tile-label");
        title.set_xalign(0.0);
        title.set_hexpand(true);

        let copy_btn = gtk4::Button::with_label("Copy PKGBUILD");
        copy_btn.add_css_class("subtle-pill-btn");
        copy_btn.set_sensitive(false);

        header.append(&title);
        header.append(&copy_btn);
        panel.append(&header);

        let buffer = gtk4::TextBuffer::new(None);
        buffer.set_text("Fetching PKGBUILD from AUR...");

        let tv = gtk4::TextView::with_buffer(&buffer);
        tv.set_editable(false);
        tv.set_monospace(true);
        tv.set_wrap_mode(gtk4::WrapMode::None);
        tv.add_css_class("code-surface");

        let sw = gtk4::ScrolledWindow::builder()
            .min_content_height(280)
            .max_content_height(460)
            .child(&tv)
            .build();
        panel.append(&sw);
        box_v.append(&panel);

        let base = pkgbase.to_string();
        let (tx, rx) = async_channel::bounded(1);
        runtime().spawn(async move {
            let res = match AurClient::new() {
                Ok(client) => client.fetch_pkgbuild(&base).await,
                Err(e) => Err(e),
            };
            let _ = tx.send(res).await;
        });

        let toast_c = Rc::clone(&self.on_toast);
        glib::spawn_future_local(async move {
            if let Ok(res) = rx.recv().await {
                match res {
                    Ok(code) => {
                        buffer.set_text(&code);
                        copy_btn.set_sensitive(true);
                        let code_c = code.clone();
                        copy_btn.connect_clicked(move |b| {
                            b.clipboard().set_text(&code_c);
                            toast_c("PKGBUILD copied to clipboard".to_string());
                        });
                    }
                    Err(err) => {
                        buffer.set_text(&format!("Failed to fetch PKGBUILD: {err}"));
                    }
                }
            }
        });

        box_v
    }

    fn build_permissions_tab(&self, detail: &PackageDetail) -> gtk4::Box {
        let box_v = gtk4::Box::new(gtk4::Orientation::Vertical, 12);

        if detail.summary.installed && detail.summary.source != PackageSource::AppImage && !detail.summary.source.is_flatpak() {
            let ctl_panel = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
            ctl_panel.add_css_class("obsidian-panel");

            let ctl_lbl = gtk4::Label::new(Some("PACKAGE MANAGEMENT"));
            ctl_lbl.add_css_class("meta-tile-label");
            ctl_lbl.set_hexpand(true);
            ctl_lbl.set_xalign(0.0);

            let explicit_btn = gtk4::Button::with_label("Mark Explicit");
            explicit_btn.add_css_class("subtle-pill-btn");
            {
                let runner_c = self.runner.clone();
                let id = detail.summary.id.clone();
                explicit_btn.connect_clicked(move |_| {
                    runner_c.enqueue(TaskKind::SetInstallReason {
                        id: id.clone(),
                        as_explicit: true,
                    });
                });
            }

            let deps_btn = gtk4::Button::with_label("Mark as Dependency");
            deps_btn.add_css_class("subtle-pill-btn");
            {
                let runner_c = self.runner.clone();
                let id = detail.summary.id.clone();
                deps_btn.connect_clicked(move |_| {
                    runner_c.enqueue(TaskKind::SetInstallReason {
                        id: id.clone(),
                        as_explicit: false,
                    });
                });
            }

            ctl_panel.append(&ctl_lbl);
            ctl_panel.append(&explicit_btn);
            ctl_panel.append(&deps_btn);
            box_v.append(&ctl_panel);
        }

        let panel = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        panel.add_css_class("obsidian-panel");

        let heading = gtk4::Label::new(Some("SANDBOX PERMISSIONS & INSTALLED FILES"));
        heading.add_css_class("meta-tile-label");
        heading.set_xalign(0.0);
        panel.append(&heading);

        if !detail.permissions.is_empty() {
            for perm in &detail.permissions {
                let lbl = gtk4::Label::new(Some(&format!("• {perm}")));
                lbl.set_xalign(0.0);
                lbl.set_wrap(true);
                lbl.set_selectable(true);
                panel.append(&lbl);
            }
        } else if let Some(ref ai) = detail.appimage {
            let info = format!(
                "• Executable: {}\n• Desktop File: {}\n• Icon: {}",
                ai.file_path,
                ai.desktop_path,
                ai.icon_path.as_deref().unwrap_or("(default)")
            );
            let lbl = gtk4::Label::new(Some(&info));
            lbl.set_xalign(0.0);
            lbl.set_wrap(true);
            lbl.set_selectable(true);
            panel.append(&lbl);
        } else if detail.summary.installed && !detail.summary.source.is_flatpak() && detail.summary.source != PackageSource::AppImage {
            let buffer = gtk4::TextBuffer::new(None);
            buffer.set_text("Loading installed files...");
            let tv = gtk4::TextView::with_buffer(&buffer);
            tv.set_editable(false);
            tv.set_monospace(true);
            tv.add_css_class("code-surface");
            let sw = gtk4::ScrolledWindow::builder()
                .min_content_height(180)
                .max_content_height(320)
                .child(&tv)
                .build();
            panel.append(&sw);

            let pkg_id = detail.summary.id.clone();
            let (tx, rx) = async_channel::bounded(1);
            runtime().spawn(async move {
                let files = pacman::list_package_files(&pkg_id).await;
                let _ = tx.send(files).await;
            });
            glib::spawn_future_local(async move {
                if let Ok(files) = rx.recv().await {
                    if files.is_empty() {
                        buffer.set_text("No files reported by pacman.");
                    } else {
                        let total = files.len();
                        let shown: Vec<String> = files.into_iter().take(150).collect();
                        let mut text = shown.join("\n");
                        if total > shown.len() {
                            text.push_str(&format!("\n... and {} more files", total - shown.len()));
                        }
                        buffer.set_text(&text);
                    }
                }
            });
        } else {
            let msg = gtk4::Label::new(Some(
                "Install this package to inspect its sandbox permissions or installed files.",
            ));
            msg.add_css_class("dim-label");
            msg.set_xalign(0.0);
            msg.set_wrap(true);
            panel.append(&msg);
        }

        box_v.append(&panel);
        box_v
    }

    fn open_desktop_editor_for(&self, summary: &PackageSummary) {
        let pkg_id = summary.id.clone();
        let flatpak_id = if summary.source.is_flatpak() {
            Some(summary.id.clone())
        } else {
            None
        };
        let (tx, rx) = async_channel::bounded(1);
        runtime().spawn(async move {
            let res = pacman::load_desktop_override(&pkg_id, flatpak_id.as_deref()).await;
            let _ = tx.send(res).await;
        });

        let pane_c = self.clone();
        let pkg_name = summary.name.clone();
        glib::spawn_future_local(async move {
            if let Ok(res) = rx.recv().await {
                match res {
                    Some(ov) => pane_c.show_desktop_override_dialog(ov),
                    None => (pane_c.on_toast)(format!(
                        "{pkg_name} has no .desktop launcher (CLI or library package)"
                    )),
                }
            }
        });
    }

    fn show_desktop_override_dialog(&self, entry: pacman::DesktopOverride) {
        let Some(root_win) = self
            .root
            .root()
            .and_then(|r| r.downcast::<gtk4::Window>().ok())
        else {
            return;
        };

        let dialog = adw::Dialog::builder()
            .title("Edit App Launcher")
            .content_width(480)
            .build();

        let content = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
        content.set_margin_top(16);
        content.set_margin_bottom(16);
        content.set_margin_start(18);
        content.set_margin_end(18);

        let name_entry = adw::EntryRow::builder()
            .title("Display Name")
            .text(&entry.name)
            .build();
        let comment_entry = adw::EntryRow::builder()
            .title("Description / Comment")
            .text(&entry.comment)
            .build();
        let exec_entry = adw::EntryRow::builder()
            .title("Exec Command & Launch Flags")
            .text(&entry.exec)
            .build();
        let icon_entry = adw::EntryRow::builder()
            .title("Icon Name or File Path")
            .text(&entry.icon)
            .build();
        let hide_row = adw::SwitchRow::builder()
            .title("Hide from Application Menu")
            .active(entry.no_display)
            .build();

        let group = adw::PreferencesGroup::builder()
            .description("Saves a safe user override to ~/.local/share/applications/")
            .build();
        group.add(&name_entry);
        group.add(&comment_entry);
        group.add(&exec_entry);
        group.add(&icon_entry);
        group.add(&hide_row);
        content.append(&group);

        let btn_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        if entry.is_user_override {
            let reset_btn = gtk4::Button::with_label("Reset Default");
            reset_btn.add_css_class("danger-pill-btn");
            let d = dialog.clone();
            let toast_c = Rc::clone(&self.on_toast);
            let fname = entry.file_name.clone();
            reset_btn.connect_clicked(move |_| match pacman::reset_desktop_override(&fname) {
                Ok(()) => {
                    toast_c(format!("Restored default launcher for {fname}"));
                    d.close();
                }
                Err(err) => toast_c(format!("Reset failed: {err}")),
            });
            btn_row.append(&reset_btn);
        }

        let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        btn_row.append(&spacer);

        let cancel = gtk4::Button::with_label("Cancel");
        cancel.add_css_class("subtle-pill-btn");
        let save = gtk4::Button::with_label("Save Launcher");
        save.add_css_class("cyan-action-btn");
        btn_row.append(&cancel);
        btn_row.append(&save);
        content.append(&btn_row);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&content));
        dialog.set_child(Some(&toolbar));

        {
            let d = dialog.clone();
            cancel.connect_clicked(move |_| {
                d.close();
            });
        }
        {
            let d = dialog.clone();
            let toast_c = Rc::clone(&self.on_toast);
            let orig = entry.clone();
            save.connect_clicked(move |_| {
                let mut updated = orig.clone();
                updated.name = name_entry.text().to_string();
                updated.comment = comment_entry.text().to_string();
                updated.exec = exec_entry.text().to_string();
                updated.icon = icon_entry.text().to_string();
                updated.no_display = hide_row.is_active();
                match pacman::save_desktop_override(&updated) {
                    Ok(path) => {
                        toast_c(format!("Saved launcher override to {path}"));
                        d.close();
                    }
                    Err(err) => toast_c(format!("Save failed: {err}")),
                }
            });
        }

        dialog.present(Some(&root_win));
    }

    fn show_edit_appimage_dialog(&self, entry: AppImageEntry) {
        let Some(root_win) = self
            .root
            .root()
            .and_then(|r| r.downcast::<gtk4::Window>().ok())
        else {
            return;
        };

        let dialog = adw::Dialog::builder()
            .title("Edit AppImage")
            .content_width(460)
            .build();

        let content = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
        content.set_margin_top(16);
        content.set_margin_bottom(16);
        content.set_margin_start(18);
        content.set_margin_end(18);

        let name_entry = adw::EntryRow::builder()
            .title("Display Name")
            .text(&entry.name)
            .build();
        let repo_entry = adw::EntryRow::builder()
            .title("GitHub Repo (owner/repo)")
            .text(entry.github_repo.as_deref().unwrap_or(""))
            .build();
        let args_entry = adw::EntryRow::builder()
            .title("Extra Exec Args")
            .text(&entry.exec_args)
            .build();
        let env_entry = adw::EntryRow::builder()
            .title("Environment Vars (KEY=VAL)")
            .text(&entry.env_vars)
            .build();

        let group = adw::PreferencesGroup::new();
        group.add(&name_entry);
        group.add(&repo_entry);
        group.add(&args_entry);
        group.add(&env_entry);
        content.append(&group);

        let btn_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        btn_row.set_halign(gtk4::Align::End);
        let cancel = gtk4::Button::with_label("Cancel");
        cancel.add_css_class("subtle-pill-btn");
        let save = gtk4::Button::with_label("Save Changes");
        save.add_css_class("cyan-action-btn");
        btn_row.append(&cancel);
        btn_row.append(&save);
        content.append(&btn_row);

        let toolbar = adw::ToolbarView::new();
        toolbar.add_top_bar(&adw::HeaderBar::new());
        toolbar.set_content(Some(&content));
        dialog.set_child(Some(&toolbar));

        {
            let d = dialog.clone();
            cancel.connect_clicked(move |_| {
                d.close();
            });
        }
        {
            let d = dialog.clone();
            let pane_c = self.clone();
            let orig = entry.clone();
            save.connect_clicked(move |_| {
                let mut updated = orig.clone();
                let new_name = name_entry.text().trim().to_string();
                if !new_name.is_empty() {
                    updated.name = new_name;
                }
                let repo_raw = repo_entry.text().trim().to_string();
                updated.github_repo = if repo_raw.is_empty() {
                    None
                } else {
                    Some(repo_raw)
                };
                updated.exec_args = args_entry.text().to_string();
                updated.env_vars = env_entry.text().to_string();

                match appimage::update_appimage_entry(updated) {
                    Ok(saved) => {
                        (pane_c.on_toast)(format!("Updated {}", saved.name));
                        if let Some(cb) = pane_c.on_appimage_changed.borrow().as_ref() {
                            cb();
                        }
                        pane_c.show_package(appimage::entry_to_summary(&saved));
                        d.close();
                    }
                    Err(err) => {
                        (pane_c.on_toast)(format!("Save failed: {err}"));
                    }
                }
            });
        }

        dialog.present(Some(&root_win));
    }
}

pub fn launch_summary(summary: &PackageSummary, on_toast: &Rc<dyn Fn(String)>) {
    match &summary.source {
        PackageSource::AppImage => {
            let res = appimage::load_registry()
                .into_iter()
                .find(|e| e.id == summary.id)
                .ok_or_else(|| StoreError::NotFound(summary.id.clone()))
                .and_then(|e| appimage::launch_appimage(&e));
            match res {
                Ok(()) => on_toast(format!("Launched {}", summary.name)),
                Err(err) => on_toast(format!("Launch failed: {err}")),
            }
        }
        PackageSource::Flatpak(_) => match flatpak::launch_flatpak(&summary.id) {
            Ok(()) => on_toast(format!("Launched {}", summary.name)),
            Err(err) => on_toast(format!("Launch failed: {err}")),
        },
        PackageSource::Official(_) | PackageSource::ChaoticAur | PackageSource::Aur => {
            let pkg_id = summary.id.clone();
            let pkg_name = summary.name.clone();
            let toast_c = Rc::clone(on_toast);
            let (tx, rx) = async_channel::bounded(1);
            runtime().spawn(async move {
                let res = pacman::launch_package(&pkg_id).await;
                let _ = tx.send(res).await;
            });
            glib::spawn_future_local(async move {
                if let Ok(res) = rx.recv().await {
                    match res {
                        Ok(()) => toast_c(format!("Launched {pkg_name}")),
                        Err(err) => toast_c(format!("Launch failed: {err}")),
                    }
                }
            });
        }
    }
}

async fn fetch_detail(summary: &PackageSummary) -> Result<PackageDetail, StoreError> {
    match &summary.source {
        PackageSource::AppImage => appimage::get_appimage_detail(&summary.id),
        PackageSource::Flatpak(remote) => {
            let installed_map = flatpak::installed_flatpaks_map().await;
            let is_inst = installed_map.contains_key(&summary.id);
            flatpak::get_flatpak_detail(&summary.id, remote, is_inst).await
        }
        PackageSource::Aur => {
            let installed_map = pacman::installed_versions_map().await.unwrap_or_default();
            let is_inst = installed_map.contains_key(&summary.id);
            if let Ok(client) = AurClient::new() {
                if let Ok(d) = client.get_aur_detail(&summary.id, &installed_map).await {
                    return Ok(d);
                }
            }
            pacman::get_official_detail(&summary.id, is_inst).await
        }
        PackageSource::Official(_) | PackageSource::ChaoticAur => {
            let installed_map = pacman::installed_versions_map().await.unwrap_or_default();
            let is_inst = installed_map.contains_key(&summary.id);
            pacman::get_official_detail(&summary.id, is_inst).await
        }
    }
}
