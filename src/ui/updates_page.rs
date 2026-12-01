use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;

use crate::backend::aur::AurClient;
use crate::backend::runner::TaskRunnerHandle;
use crate::backend::{appimage, flatpak, pacman};
use crate::model::{PackageSource, PackageSummary, TaskKind, UpdateItem};
use crate::ui::icons::build_package_icon;
use crate::ui::runtime;
use crate::ui::widgets::build_source_badge;

#[derive(Clone)]
pub struct UpdatesPage {
    root: gtk4::Box,
    summary_label: gtk4::Label,
    update_all_btn: gtk4::Button,
    list_box: gtk4::Box,
    content_stack: gtk4::Stack,
    runner: TaskRunnerHandle,
    updates: Rc<RefCell<Vec<UpdateItem>>>,
    load_gen: Rc<Cell<u64>>,
    on_count_changed: Rc<dyn Fn(usize)>,
    on_inspect: Rc<dyn Fn(PackageSummary)>,
    on_toast: Rc<dyn Fn(String)>,
}

impl UpdatesPage {
    pub fn new(
        runner: TaskRunnerHandle,
        on_count_changed: Rc<dyn Fn(usize)>,
        on_inspect: Rc<dyn Fn(PackageSummary)>,
        on_toast: Rc<dyn Fn(String)>,
    ) -> Self {
        let root = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(true);
        root.add_css_class("obsidian-canvas");

        let body = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
        body.set_margin_top(18);
        body.set_margin_bottom(28);
        body.set_margin_start(24);
        body.set_margin_end(24);

        let hero = gtk4::Box::new(gtk4::Orientation::Horizontal, 16);
        hero.add_css_class("obsidian-panel");

        let text_col = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
        text_col.set_hexpand(true);
        let title = gtk4::Label::new(Some("Unified System Updates"));
        title.add_css_class("section-heading");
        title.set_xalign(0.0);
        let summary_label = gtk4::Label::new(Some(
            "Checking Official, Chaotic-AUR, AUR, Flatpak, and AppImages...",
        ));
        summary_label.add_css_class("card-desc");
        summary_label.set_xalign(0.0);
        text_col.append(&title);
        text_col.append(&summary_label);

        let refresh_btn = gtk4::Button::with_label("Check Now");
        refresh_btn.add_css_class("subtle-pill-btn");
        refresh_btn.set_valign(gtk4::Align::Center);

        let update_all_btn = gtk4::Button::with_label("Update All");
        update_all_btn.add_css_class("cyan-action-btn");
        update_all_btn.set_valign(gtk4::Align::Center);
        update_all_btn.set_sensitive(false);

        hero.append(&text_col);
        hero.append(&refresh_btn);
        hero.append(&update_all_btn);
        body.append(&hero);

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
        loading.append(&gtk4::Label::new(Some("Checking all sources for updates...")));
        content_stack.add_named(&loading, Some("loading"));

        let empty = adw::StatusPage::builder()
            .icon_name("emblem-ok-symbolic")
            .title("System Up to Date")
            .description("Official repos, Chaotic-AUR, AUR, Flatpak, and AppImages are current.")
            .build();
        content_stack.add_named(&empty, Some("empty"));

        let list_box = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        content_stack.add_named(&list_box, Some("results"));

        body.append(&content_stack);

        let clamp = adw::Clamp::builder()
            .maximum_size(1100)
            .tightening_threshold(760)
            .child(&body)
            .build();

        let scrolled = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vexpand(true)
            .child(&clamp)
            .build();
        root.append(&scrolled);

        let page = Self {
            root,
            summary_label,
            update_all_btn,
            list_box,
            content_stack,
            runner,
            updates: Rc::new(RefCell::new(Vec::new())),
            load_gen: Rc::new(Cell::new(0)),
            on_count_changed,
            on_inspect,
            on_toast,
        };

        {
            let p = page.clone();
            refresh_btn.connect_clicked(move |_| p.reload());
        }
        {
            let p = page.clone();
            page.update_all_btn.connect_clicked(move |_| {
                let items = p.updates.borrow().clone();
                let has_sys = items
                    .iter()
                    .any(|i| i.source.is_pacman_repo() || i.source.is_aur());
                if has_sys {
                    p.runner.enqueue(TaskKind::UpdateAll);
                } else {
                    for item in items {
                        if item.source.is_flatpak() {
                            p.runner.enqueue(TaskKind::UpdatePackage {
                                id: item.id,
                                name: item.name,
                                source: item.source,
                            });
                        } else if item.source == PackageSource::AppImage {
                            p.runner.enqueue(TaskKind::UpdateAppImage {
                                id: item.id,
                                name: item.name,
                            });
                        }
                    }
                }
            });
        }

        {
            let p = page.clone();
            glib::timeout_add_local_once(std::time::Duration::from_millis(1500), move || {
                p.reload();
            });
        }
        page
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.root
    }

    pub fn reload(&self) {
        let next_gen = self.load_gen.get().wrapping_add(1);
        self.load_gen.set(next_gen);
        self.content_stack.set_visible_child_name("loading");
        self.update_all_btn.set_sensitive(false);

        let (tx, rx) = async_channel::bounded(1);
        runtime().spawn(async move {
            let aur_client = AurClient::new().ok();
            let foreign = pacman::list_foreign_versions().await.unwrap_or_default();
            let (pac_res, aur_res, fp_res, ai_res) = tokio::join!(
                pacman::check_official_updates(),
                async {
                    match aur_client.as_ref() {
                        Some(c) => c.check_aur_updates(&foreign).await,
                        None => Ok(Vec::new()),
                    }
                },
                flatpak::check_flatpak_updates(),
                appimage::check_appimage_updates()
            );
            let mut combined = Vec::new();
            let mut warnings = Vec::new();
            match pac_res {
                Ok(v) => combined.extend(v),
                Err(e) => warnings.push(format!("pacman: {e}")),
            }
            match aur_res {
                Ok(v) => combined.extend(v),
                Err(e) => warnings.push(format!("AUR: {e}")),
            }
            match fp_res {
                Ok(v) => combined.extend(v),
                Err(e) => warnings.push(format!("Flatpak: {e}")),
            }
            match ai_res {
                Ok(v) => combined.extend(v),
                Err(e) => warnings.push(format!("AppImage: {e}")),
            }
            let _ = tx.send((combined, warnings)).await;
        });

        let page = self.clone();
        glib::spawn_future_local(async move {
            if let Ok((items, warnings)) = rx.recv().await {
                if page.load_gen.get() != next_gen {
                    return;
                }
                if !warnings.is_empty() {
                    (page.on_toast)(format!("Update check notice: {}", warnings.join("; ")));
                }
                page.render_updates(items);
            }
        });
    }

    fn render_updates(&self, items: Vec<UpdateItem>) {
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }

        let count = items.len();
        (self.on_count_changed)(count);
        self.update_all_btn.set_sensitive(count > 0);
        *self.updates.borrow_mut() = items.clone();

        if count == 0 {
            self.summary_label
                .set_text("Everything across all 5 ecosystems is up to date.");
            self.content_stack.set_visible_child_name("empty");
            return;
        }

        self.summary_label.set_text(&format!(
            "{count} updates available across Official, Chaotic-AUR, AUR, Flatpak, and AppImages"
        ));

        for item in items {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
            row.add_css_class("obsidian-card");

            let summary = PackageSummary {
                id: item.id.clone(),
                name: item.name.clone(),
                version: item.new_version.clone(),
                description: format!("{}  →  {}", item.old_version, item.new_version),
                source: item.source.clone(),
                installed: true,
                installed_version: Some(item.old_version.clone()),
                votes: None,
                popularity: None,
                out_of_date: None,
                icon_hint: None,
            };

            let icon = build_package_icon(&summary, 40);
            row.append(&icon);

            let info = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
            info.set_hexpand(true);

            let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            let name_lbl = gtk4::Label::new(Some(&item.name));
            name_lbl.add_css_class("card-title");
            name_lbl.set_xalign(0.0);
            top.append(&name_lbl);
            top.append(&build_source_badge(&item.source));

            let ver_lbl = gtk4::Label::new(Some(&format!(
                "{}  →  {}",
                item.old_version, item.new_version
            )));
            ver_lbl.add_css_class("card-desc");
            ver_lbl.set_xalign(0.0);

            info.append(&top);
            info.append(&ver_lbl);
            row.append(&info);

            let inspect_btn = gtk4::Button::with_label("Details");
            inspect_btn.add_css_class("subtle-pill-btn");
            inspect_btn.set_valign(gtk4::Align::Center);
            {
                let on_inspect = Rc::clone(&self.on_inspect);
                let s_c = summary.clone();
                inspect_btn.connect_clicked(move |_| on_inspect(s_c.clone()));
            }

            let upd_btn = gtk4::Button::with_label("Update");
            upd_btn.add_css_class("cyan-action-btn");
            upd_btn.set_valign(gtk4::Align::Center);
            {
                let runner = self.runner.clone();
                let item_c = item.clone();
                upd_btn.connect_clicked(move |_| {
                    if item_c.source == PackageSource::AppImage {
                        runner.enqueue(TaskKind::UpdateAppImage {
                            id: item_c.id.clone(),
                            name: item_c.name.clone(),
                        });
                    } else {
                        runner.enqueue(TaskKind::UpdatePackage {
                            id: item_c.id.clone(),
                            name: item_c.name.clone(),
                            source: item_c.source.clone(),
                        });
                    }
                });
            }

            row.append(&inspect_btn);
            row.append(&upd_btn);
            self.list_box.append(&row);
        }

        self.content_stack.set_visible_child_name("results");
    }
}
