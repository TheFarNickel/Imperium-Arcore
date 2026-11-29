use std::cell::{Cell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;

use crate::backend::runner::TaskRunnerHandle;
use crate::backend::{appimage, flatpak, pacman};
use crate::model::{InstalledFilter, PackageSource, PackageSummary, TaskKind};
use crate::ui::detail_pane::launch_summary;
use crate::ui::runtime;
use crate::ui::widgets::{build_app_card, confirm_simple};

const PAGE_STEP: usize = 60;

#[derive(Clone)]
pub struct InstalledPage {
    root: gtk4::Box,
    filter_entry: gtk4::SearchEntry,
    count_label: gtk4::Label,
    orphans_btn: gtk4::Button,
    orphans: Rc<RefCell<Vec<String>>>,
    flow_box: gtk4::FlowBox,
    show_more_btn: gtk4::Button,
    content_stack: gtk4::Stack,
    runner: TaskRunnerHandle,
    filter: Rc<Cell<InstalledFilter>>,
    all_items: Rc<RefCell<Vec<PackageSummary>>>,
    explicit_ids: Rc<RefCell<HashSet<String>>>,
    rendered_limit: Rc<Cell<usize>>,
    loaded_once: Rc<Cell<bool>>,
    load_gen: Rc<Cell<u64>>,
    on_inspect: Rc<dyn Fn(PackageSummary)>,
    on_action: Rc<dyn Fn(PackageSummary)>,
    on_toast: Rc<dyn Fn(String)>,
}

impl InstalledPage {
    pub fn new(
        runner: TaskRunnerHandle,
        on_inspect: Rc<dyn Fn(PackageSummary)>,
        on_toast: Rc<dyn Fn(String)>,
    ) -> Self {
        let on_action: Rc<dyn Fn(PackageSummary)> = {
            let toast_c = Rc::clone(&on_toast);
            Rc::new(move |pkg: PackageSummary| {
                launch_summary(&pkg, &toast_c);
            })
        };

        let root = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(true);
        root.add_css_class("obsidian-canvas");

        let body = gtk4::Box::new(gtk4::Orientation::Vertical, 14);
        body.set_margin_top(18);
        body.set_margin_bottom(28);
        body.set_margin_start(28);
        body.set_margin_end(28);

        let top_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        let heading = gtk4::Label::new(Some("App & Package Manager"));
        heading.add_css_class("section-heading");
        heading.set_xalign(0.0);

        let count_label = gtk4::Label::new(Some("Ready"));
        count_label.add_css_class("dim-label");
        count_label.set_xalign(0.0);
        count_label.set_hexpand(true);

        let orphans_btn = gtk4::Button::with_label("Clean Orphans (0)");
        orphans_btn.add_css_class("subtle-pill-btn");
        orphans_btn.set_sensitive(false);
        orphans_btn.set_tooltip_text(Some("Remove unneeded orphaned pacman dependencies"));

        let cache_btn = gtk4::Button::with_label("Clear Cache");
        cache_btn.add_css_class("subtle-pill-btn");
        cache_btn.set_tooltip_text(Some("Free disk space by cleaning old pacman package cache"));

        let filter_entry = gtk4::SearchEntry::new();
        filter_entry.set_placeholder_text(Some("Filter installed..."));
        filter_entry.set_width_request(240);
        filter_entry.add_css_class("omni-search");

        let refresh_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
        refresh_btn.add_css_class("subtle-pill-btn");
        refresh_btn.set_tooltip_text(Some("Rescan installed packages"));

        top_row.append(&heading);
        top_row.append(&count_label);
        top_row.append(&orphans_btn);
        top_row.append(&cache_btn);
        top_row.append(&filter_entry);
        top_row.append(&refresh_btn);
        body.append(&top_row);

        let pill_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let btn_all = gtk4::ToggleButton::with_label("All");
        btn_all.add_css_class("filter-pill");
        btn_all.set_active(true);

        let btn_explicit = gtk4::ToggleButton::with_label("Explicit");
        btn_explicit.add_css_class("filter-pill");
        btn_explicit.set_group(Some(&btn_all));

        let btn_official = gtk4::ToggleButton::with_label("Official");
        btn_official.add_css_class("filter-pill");
        btn_official.set_group(Some(&btn_all));

        let btn_aur = gtk4::ToggleButton::with_label("AUR");
        btn_aur.add_css_class("filter-pill");
        btn_aur.set_group(Some(&btn_all));

        let btn_flatpak = gtk4::ToggleButton::with_label("Flatpak");
        btn_flatpak.add_css_class("filter-pill");
        btn_flatpak.set_group(Some(&btn_all));

        let btn_appimage = gtk4::ToggleButton::with_label("AppImage");
        btn_appimage.add_css_class("filter-pill");
        btn_appimage.set_group(Some(&btn_all));

        pill_row.append(&btn_all);
        pill_row.append(&btn_explicit);
        pill_row.append(&btn_official);
        pill_row.append(&btn_aur);
        pill_row.append(&btn_flatpak);
        pill_row.append(&btn_appimage);
        body.append(&pill_row);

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
        loading.set_margin_top(60);
        loading.append(&spinner);
        loading.append(&gtk4::Label::new(Some("Scanning installed packages...")));
        content_stack.add_named(&loading, Some("loading"));

        let empty = adw::StatusPage::builder()
            .icon_name("package-x-generic-symbolic")
            .title("No Installed Packages Match")
            .description("Clear the filter or pick another source.")
            .build();
        content_stack.add_named(&empty, Some("empty"));

        let results_wrap = gtk4::Box::new(gtk4::Orientation::Vertical, 14);
        let flow_box = gtk4::FlowBox::builder()
            .selection_mode(gtk4::SelectionMode::None)
            .homogeneous(true)
            .min_children_per_line(1)
            .max_children_per_line(3)
            .column_spacing(16)
            .row_spacing(16)
            .valign(gtk4::Align::Start)
            .build();
        flow_box.add_css_class("store-flowbox");

        let show_more_btn = gtk4::Button::with_label("Show More (+60)");
        show_more_btn.add_css_class("subtle-pill-btn");
        show_more_btn.set_halign(gtk4::Align::Center);
        show_more_btn.set_visible(false);

        results_wrap.append(&flow_box);
        results_wrap.append(&show_more_btn);
        content_stack.add_named(&results_wrap, Some("results"));

        body.append(&content_stack);

        let scrolled = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vexpand(true)
            .child(&body)
            .build();
        root.append(&scrolled);

        let page = Self {
            root,
            filter_entry,
            count_label,
            orphans_btn,
            orphans: Rc::new(RefCell::new(Vec::new())),
            flow_box,
            show_more_btn,
            content_stack,
            runner,
            filter: Rc::new(Cell::new(InstalledFilter::All)),
            all_items: Rc::new(RefCell::new(Vec::new())),
            explicit_ids: Rc::new(RefCell::new(HashSet::new())),
            rendered_limit: Rc::new(Cell::new(PAGE_STEP)),
            loaded_once: Rc::new(Cell::new(false)),
            load_gen: Rc::new(Cell::new(0)),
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
            page.orphans_btn.connect_clicked(move |btn| {
                let list = p.orphans.borrow().clone();
                if list.is_empty() {
                    (p.on_toast)("No orphaned packages to clean".to_string());
                    return;
                }
                let count = list.len();
                let preview = list.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
                let runner_c = p.runner.clone();
                confirm_simple(
                    btn,
                    "Clean Orphaned Packages?",
                    &format!("Remove {count} unused dependencies ({preview}...) with pacman -Rns?"),
                    "Clean Orphans",
                    Rc::new(move || {
                        runner_c.enqueue(TaskKind::CleanOrphans {
                            packages: list.clone(),
                        });
                    }),
                );
            });
        }
        {
            let runner_c = page.runner.clone();
            cache_btn.connect_clicked(move |_| {
                runner_c.enqueue(TaskKind::ClearPackageCache);
            });
        }
        {
            let p = page.clone();
            page.filter_entry.connect_search_changed(move |_| {
                p.rendered_limit.set(PAGE_STEP);
                p.apply_filters();
            });
        }
        {
            let p = page.clone();
            page.show_more_btn.connect_clicked(move |_| {
                p.rendered_limit.set(p.rendered_limit.get() + PAGE_STEP);
                p.apply_filters();
            });
        }
        for (btn, mode) in [
            (&btn_all, InstalledFilter::All),
            (&btn_explicit, InstalledFilter::Explicit),
            (&btn_official, InstalledFilter::Official),
            (&btn_aur, InstalledFilter::Aur),
            (&btn_flatpak, InstalledFilter::Flatpak),
            (&btn_appimage, InstalledFilter::AppImage),
        ] {
            let p = page.clone();
            btn.connect_toggled(move |b| {
                if b.is_active() && p.filter.get() != mode {
                    p.filter.set(mode);
                    p.rendered_limit.set(PAGE_STEP);
                    p.apply_filters();
                }
            });
        }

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
        self.rendered_limit.set(PAGE_STEP);
        let next_gen = self.load_gen.get().wrapping_add(1);
        self.load_gen.set(next_gen);
        self.content_stack.set_visible_child_name("loading");

        let (tx, rx) = async_channel::bounded(1);
        runtime().spawn(async move {
            let (pac_res, fp_res, explicit_ids, orphans) = tokio::join!(
                pacman::list_installed_pacman(InstalledFilter::All),
                flatpak::list_installed_flatpaks(),
                pacman::list_explicit_names(),
                pacman::list_orphan_packages()
            );

            let mut combined = Vec::new();
            let mut err_msg: Option<String> = None;

            combined.extend(appimage::list_installed_appimages());
            if let Ok(fp) = fp_res {
                combined.extend(fp);
            }
            match pac_res {
                Ok(p) => combined.extend(p),
                Err(e) => err_msg = Some(e.to_string()),
            }

            let _ = tx.send((combined, explicit_ids, orphans, err_msg)).await;
        });

        let page = self.clone();
        glib::spawn_future_local(async move {
            if let Ok((pkgs, explicit_ids, orphans, err_msg)) = rx.recv().await {
                if page.load_gen.get() != next_gen {
                    return;
                }
                if let Some(msg) = err_msg {
                    (page.on_toast)(format!("Installed load warning: {msg}"));
                }
                let oc = orphans.len();
                page.orphans_btn
                    .set_label(&format!("Clean Orphans ({oc})"));
                page.orphans_btn.set_sensitive(oc > 0);
                *page.orphans.borrow_mut() = orphans;
                *page.explicit_ids.borrow_mut() = explicit_ids;
                *page.all_items.borrow_mut() = pkgs;
                page.apply_filters();
            }
        });
    }

    fn apply_filters(&self) {
        let needle = self.filter_entry.text().trim().to_lowercase();
        let mode = self.filter.get();
        let explicit_set = self.explicit_ids.borrow();

        let filtered: Vec<PackageSummary> = self
            .all_items
            .borrow()
            .iter()
            .filter(|p| match mode {
                InstalledFilter::All => true,
                InstalledFilter::Explicit => {
                    p.source == PackageSource::AppImage
                        || p.source.is_flatpak()
                        || explicit_set.contains(&p.id)
                }
                InstalledFilter::Official => p.source.is_pacman_repo(),
                InstalledFilter::Aur => p.source == PackageSource::Aur,
                InstalledFilter::Flatpak => p.source.is_flatpak(),
                InstalledFilter::AppImage => p.source == PackageSource::AppImage,
            })
            .filter(|p| {
                needle.is_empty()
                    || p.name.to_lowercase().contains(&needle)
                    || p.id.to_lowercase().contains(&needle)
                    || p.description.to_lowercase().contains(&needle)
            })
            .cloned()
            .collect();

        while let Some(child) = self.flow_box.first_child() {
            self.flow_box.remove(&child);
        }

        let total = filtered.len();
        let limit = self.rendered_limit.get();
        let shown: Vec<PackageSummary> = filtered.into_iter().take(limit).collect();

        if total > shown.len() {
            self.count_label
                .set_text(&format!("Showing {} of {} packages", shown.len(), total));
            self.show_more_btn.set_label(&format!(
                "Show More ({} remaining)",
                total - shown.len()
            ));
            self.show_more_btn.set_visible(true);
        } else {
            self.count_label.set_text(&format!("{total} packages"));
            self.show_more_btn.set_visible(false);
        }

        if shown.is_empty() {
            self.content_stack.set_visible_child_name("empty");
            return;
        }

        for pkg in &shown {
            let card = build_app_card(
                pkg,
                Rc::clone(&self.on_inspect),
                Rc::clone(&self.on_action),
            );
            self.flow_box.append(&card);
        }
        self.content_stack.set_visible_child_name("results");
    }
}
