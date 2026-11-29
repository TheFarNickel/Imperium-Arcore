use std::cell::RefCell;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;

use crate::backend::appimage;
use crate::backend::runner::TaskRunnerHandle;
use crate::config::AppConfig;
use crate::model::{PackageSource, PackageSummary, TaskKind};
use crate::ui::detail_pane::launch_summary;
use crate::ui::runtime;
use crate::ui::widgets::build_app_card;

#[derive(Clone)]
pub struct AppImagesPage {
    root: gtk4::Box,
    installed_section: gtk4::Box,
    installed_flow: gtk4::FlowBox,
    store_flow: gtk4::FlowBox,
    count_label: gtk4::Label,
    repo_entry: gtk4::Entry,
    store_search: gtk4::SearchEntry,
    store_category: Rc<RefCell<String>>,
    loaded_once: Rc<std::cell::Cell<bool>>,
    config: Rc<RefCell<AppConfig>>,
    on_inspect: Rc<dyn Fn(PackageSummary)>,
    on_action: Rc<dyn Fn(PackageSummary)>,
    on_toast: Rc<dyn Fn(String)>,
}

impl AppImagesPage {
    pub fn new(
        runner: TaskRunnerHandle,
        config: Rc<RefCell<AppConfig>>,
        on_inspect: Rc<dyn Fn(PackageSummary)>,
        on_toast: Rc<dyn Fn(String)>,
    ) -> Self {
        let on_action: Rc<dyn Fn(PackageSummary)> = {
            let runner_c = runner.clone();
            let toast_c = Rc::clone(&on_toast);
            Rc::new(move |pkg: PackageSummary| {
                if pkg.installed {
                    launch_summary(&pkg, &toast_c);
                } else if let Some(repo) = appimage::lookup_catalog_repo(&pkg.id) {
                    runner_c.enqueue(TaskKind::DownloadAppImageGitHub {
                        repo: repo.to_string(),
                    });
                } else {
                    toast_c(format!("No GitHub repo configured for {}", pkg.name));
                }
            })
        };

        let root = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(true);
        root.add_css_class("obsidian-canvas");

        let body = gtk4::Box::new(gtk4::Orientation::Vertical, 18);
        body.set_margin_top(18);
        body.set_margin_bottom(28);
        body.set_margin_start(28);
        body.set_margin_end(28);

        let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        let title = gtk4::Label::new(Some("AppImage Hub"));
        title.add_css_class("section-heading");
        title.set_xalign(0.0);

        let count_label = gtk4::Label::new(Some("0 integrated"));
        count_label.add_css_class("dim-label");
        count_label.set_xalign(0.0);
        count_label.set_hexpand(true);

        let import_btn = gtk4::Button::with_label("+ Import Local .AppImage");
        import_btn.add_css_class("cyan-action-btn");

        let refresh_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
        refresh_btn.add_css_class("subtle-pill-btn");
        refresh_btn.set_tooltip_text(Some("Refresh AppImages"));

        header.append(&title);
        header.append(&count_label);
        header.append(&import_btn);
        header.append(&refresh_btn);
        body.append(&header);

        if !appimage::has_fuse2() {
            let fuse_bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
            fuse_bar.add_css_class("promo-card");
            let fuse_lbl = gtk4::Label::new(Some(
                "fuse2 (libfuse.so.2) is not installed — some older AppImages require it to launch on Arch Linux.",
            ));
            fuse_lbl.set_xalign(0.0);
            fuse_lbl.set_hexpand(true);
            fuse_lbl.set_wrap(true);
            let fuse_btn = gtk4::Button::with_label("Install fuse2");
            fuse_btn.add_css_class("cyan-action-btn");
            fuse_btn.set_valign(gtk4::Align::Center);
            let runner_c = runner.clone();
            fuse_btn.connect_clicked(move |b| {
                b.set_label("Queued...");
                b.set_sensitive(false);
                runner_c.enqueue(TaskKind::Install {
                    id: "fuse2".to_string(),
                    name: "fuse2".to_string(),
                    source: PackageSource::Official("extra".to_string()),
                });
            });
            fuse_bar.append(&fuse_lbl);
            fuse_bar.append(&fuse_btn);
            body.append(&fuse_bar);
        }

        let gh_bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        gh_bar.add_css_class("obsidian-panel");
        let gh_label = gtk4::Label::new(Some("Direct GitHub Release:"));
        gh_label.add_css_class("heading");
        let repo_entry = gtk4::Entry::new();
        repo_entry.set_placeholder_text(Some("Enter any GitHub owner/repo (e.g. obsidianmd/obsidian-releases)..."));
        repo_entry.set_hexpand(true);
        let gh_btn = gtk4::Button::with_label("Download & Integrate");
        gh_btn.add_css_class("gold-action-btn");
        gh_bar.append(&gh_label);
        gh_bar.append(&repo_entry);
        gh_bar.append(&gh_btn);
        body.append(&gh_bar);

        let installed_section = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
        let inst_heading = gtk4::Label::new(Some("My Integrated AppImages"));
        inst_heading.add_css_class("section-heading");
        inst_heading.set_xalign(0.0);
        let installed_flow = gtk4::FlowBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .homogeneous(true)
            .min_children_per_line(1)
            .max_children_per_line(3)
            .column_spacing(16)
            .row_spacing(16)
            .valign(gtk4::Align::Start)
            .build();
        installed_flow.add_css_class("store-flowbox");
        installed_section.append(&inst_heading);
        installed_section.append(&installed_flow);
        installed_section.set_visible(false);
        body.append(&installed_section);

        let store_header = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        let store_title = gtk4::Label::new(Some("GitHub AppImage Store"));
        store_title.add_css_class("section-heading");
        store_title.set_xalign(0.0);

        let store_sub = gtk4::Label::new(Some("1-click download, icon extraction & auto-updates from GitHub Releases"));
        store_sub.add_css_class("dim-label");
        store_sub.set_xalign(0.0);
        store_sub.set_hexpand(true);

        let store_search = gtk4::SearchEntry::new();
        store_search.set_placeholder_text(Some("Filter AppImage Store..."));
        store_search.set_width_request(230);
        store_search.add_css_class("omni-search");

        store_header.append(&store_title);
        store_header.append(&store_sub);
        store_header.append(&store_search);
        body.append(&store_header);

        let cat_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let mut cat_btns = Vec::new();
        let mut first_cat: Option<gtk4::ToggleButton> = None;
        for cat in [
            "All",
            "Hidden Gems",
            "Browsers",
            "Dev",
            "Gaming",
            "Media",
            "Notes",
            "Utilities",
        ] {
            let btn = gtk4::ToggleButton::with_label(cat);
            btn.add_css_class("filter-pill");
            if let Some(ref g) = first_cat {
                btn.set_group(Some(g));
            } else {
                first_cat = Some(btn.clone());
                btn.set_active(true);
            }
            cat_row.append(&btn);
            cat_btns.push((btn, cat.to_string()));
        }
        body.append(&cat_row);

        let store_flow = gtk4::FlowBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .homogeneous(true)
            .min_children_per_line(1)
            .max_children_per_line(3)
            .column_spacing(16)
            .row_spacing(16)
            .valign(gtk4::Align::Start)
            .build();
        store_flow.add_css_class("store-flowbox");
        body.append(&store_flow);

        let scrolled = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vexpand(true)
            .child(&body)
            .build();
        root.append(&scrolled);

        let page = Self {
            root,
            installed_section,
            installed_flow,
            store_flow,
            count_label,
            repo_entry,
            store_search,
            store_category: Rc::new(RefCell::new("All".to_string())),
            loaded_once: Rc::new(std::cell::Cell::new(false)),
            config,
            on_inspect,
            on_action,
            on_toast,
        };

        {
            let p = page.clone();
            refresh_btn.connect_clicked(move |_| p.reload());
        }
        {
            let p = page.clone();
            import_btn.connect_clicked(move |_| p.open_import_dialog());
        }
        {
            let p = page.clone();
            let runner_c = runner.clone();
            gh_btn.connect_clicked(move |_| {
                p.trigger_github_download(&runner_c);
            });
        }
        {
            let p = page.clone();
            let runner_c = runner;
            page.repo_entry.connect_activate(move |_| {
                p.trigger_github_download(&runner_c);
            });
        }
        {
            let p = page.clone();
            page.store_search.connect_search_changed(move |_| {
                p.render_store();
            });
        }
        for (btn, cat) in cat_btns {
            let p = page.clone();
            btn.connect_toggled(move |b| {
                if b.is_active() {
                    *p.store_category.borrow_mut() = cat.clone();
                    p.render_store();
                }
            });
        }

        let drop_target =
            gtk4::DropTarget::new(gtk4::gio::File::static_type(), gtk4::gdk::DragAction::COPY);
        {
            let p = page.clone();
            drop_target.connect_drop(move |_, value, _, _| {
                let Ok(file) = value.get::<gtk4::gio::File>() else {
                    return false;
                };
                let Some(path) = file.path() else {
                    return false;
                };
                let is_ai = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|e| e.eq_ignore_ascii_case("appimage"))
                    .unwrap_or(false);
                if !is_ai {
                    (p.on_toast)("Drop a .AppImage file to integrate it".to_string());
                    return false;
                }
                p.import_file_path(path);
                true
            });
        }
        page.root.add_controller(drop_target);

        page
    }

    pub fn ensure_loaded(&self) {
        if !self.loaded_once.get() {
            self.reload();
        }
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.root
    }

    pub fn reload(&self) {
        self.loaded_once.set(true);
        let installed = appimage::list_installed_appimages();
        while let Some(child) = self.installed_flow.first_child() {
            self.installed_flow.remove(&child);
        }

        self.count_label
            .set_text(&format!("{} integrated", installed.len()));

        if installed.is_empty() {
            self.installed_section.set_visible(false);
        } else {
            for pkg in &installed {
                let card = build_app_card(
                    pkg,
                    Rc::clone(&self.on_inspect),
                    Rc::clone(&self.on_action),
                );
                self.installed_flow.append(&card);
            }
            self.installed_section.set_visible(true);
        }

        self.render_store();
    }

    fn render_store(&self) {
        while let Some(child) = self.store_flow.first_child() {
            self.store_flow.remove(&child);
        }

        let cat = self.store_category.borrow().clone();
        let needle = self.store_search.text().trim().to_lowercase();
        let items = appimage::catalog_summaries(Some(&cat));

        for pkg in items {
            if !needle.is_empty()
                && !pkg.name.to_lowercase().contains(&needle)
                && !pkg.id.to_lowercase().contains(&needle)
                && !pkg.description.to_lowercase().contains(&needle)
            {
                continue;
            }
            let card = build_app_card(
                &pkg,
                Rc::clone(&self.on_inspect),
                Rc::clone(&self.on_action),
            );
            self.store_flow.append(&card);
        }
    }

    fn trigger_github_download(&self, runner: &TaskRunnerHandle) {
        let repo = self.repo_entry.text().trim().to_string();
        if repo.is_empty() {
            (self.on_toast)("Enter a GitHub repo like owner/repo first".to_string());
            return;
        }
        runner.enqueue(TaskKind::DownloadAppImageGitHub { repo });
        self.repo_entry.set_text("");
    }

    fn open_import_dialog(&self) {
        let Some(win) = self
            .root
            .root()
            .and_then(|r| r.downcast::<gtk4::Window>().ok())
        else {
            return;
        };

        let filter = gtk4::FileFilter::new();
        filter.set_name(Some("AppImage files (*.AppImage)"));
        filter.add_pattern("*.AppImage");
        filter.add_pattern("*.appimage");

        let filters = gtk4::gio::ListStore::new::<gtk4::FileFilter>();
        filters.append(&filter);

        let dialog = gtk4::FileDialog::builder()
            .title("Select .AppImage to Integrate")
            .filters(&filters)
            .build();

        let page = self.clone();
        dialog.open(Some(&win), gtk4::gio::Cancellable::NONE, move |res| {
            let Ok(file) = res else {
                return;
            };
            let Some(path) = file.path() else {
                return;
            };
            page.import_file_path(path);
        });
    }

    fn import_file_path(&self, path: std::path::PathBuf) {
        let dest_dir = std::path::PathBuf::from(&self.config.borrow().appimage_dir);
        (self.on_toast)(format!(
            "Integrating {}...",
            path.file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("AppImage")
        ));

        let (tx, rx) = async_channel::bounded(1);
        runtime().spawn(async move {
            let res =
                appimage::import_local_appimage(&path, &dest_dir, None, None, None, None).await;
            let _ = tx.send(res).await;
        });

        let page_c = self.clone();
        glib::spawn_future_local(async move {
            if let Ok(res) = rx.recv().await {
                match res {
                    Ok(entry) => {
                        (page_c.on_toast)(format!(
                            "Integrated {} into application menu",
                            entry.name
                        ));
                        page_c.reload();
                    }
                    Err(err) => {
                        (page_c.on_toast)(format!("Import failed: {err}"));
                    }
                }
            }
        });
    }
}
