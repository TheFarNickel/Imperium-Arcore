use std::cell::{Cell, RefCell};
use std::collections::{HashSet, VecDeque};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gtk4::glib;
use gtk4::prelude::*;
use libadwaita as adw;

use crate::backend::aur::AurClient;
use crate::backend::featured::{self, Category};
use crate::backend::runner::TaskRunnerHandle;
use crate::backend::{appimage, flatpak, pacman};
use crate::model::{PackageSource, PackageSummary, SourceFilter, TaskKind};
use crate::ui::detail_pane::launch_summary;
use crate::ui::icons::has_resolved_icon;
use crate::ui::runtime;
use crate::ui::widgets::{build_app_card, build_hero_carousel, confirm_simple};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExploreFilter {
    All,
    Official,
    ChaoticAur,
    Aur,
    Flatpak,
    AppImage,
}

impl ExploreFilter {
    fn from_source_filter(sf: SourceFilter) -> Self {
        match sf {
            SourceFilter::All => Self::All,
            SourceFilter::Official => Self::Official,
            SourceFilter::Aur => Self::Aur,
            SourceFilter::Flatpak => Self::Flatpak,
        }
    }

    fn to_source_filter(self) -> SourceFilter {
        match self {
            Self::All => SourceFilter::All,
            Self::Official | Self::ChaoticAur => SourceFilter::Official,
            Self::Aur => SourceFilter::Aur,
            Self::Flatpak => SourceFilter::Flatpak,
            Self::AppImage => SourceFilter::All,
        }
    }
}

#[derive(Clone)]
pub struct SearchPage {
    root: gtk4::Box,
    hero_slot: gtk4::Box,
    flow_box: gtk4::FlowBox,
    content_stack: gtk4::Stack,
    loading_more: gtk4::Box,
    loading_spinner: gtk4::Spinner,
    load_more_btn: gtk4::Button,
    section_label: gtk4::Label,
    filter: Rc<Cell<ExploreFilter>>,
    category: Rc<Cell<Category>>,
    query: Rc<RefCell<String>>,
    results: Rc<RefCell<Vec<PackageSummary>>>,
    seen_keys: Rc<RefCell<HashSet<String>>>,
    next_page: Rc<Cell<usize>>,
    chaotic_offset: Rc<Cell<usize>>,
    has_more: Rc<Cell<bool>>,
    is_loading_more: Rc<Cell<bool>>,
    debounce_source: Rc<RefCell<Option<glib::SourceId>>>,
    hero_timer: Rc<RefCell<Option<glib::SourceId>>>,
    search_gen: Rc<Cell<u64>>,
    source_btns: Rc<Vec<(gtk4::ToggleButton, ExploreFilter)>>,
    cat_btns: Rc<Vec<(gtk4::ToggleButton, Category)>>,
    on_inspect: Rc<dyn Fn(PackageSummary)>,
    on_action: Rc<dyn Fn(PackageSummary)>,
    on_toast: Rc<dyn Fn(String)>,
}

impl SearchPage {
    pub fn new(
        runner: TaskRunnerHandle,
        initial_filter: SourceFilter,
        on_inspect: Rc<dyn Fn(PackageSummary)>,
        on_toast: Rc<dyn Fn(String)>,
    ) -> Self {
        let init_ef = ExploreFilter::from_source_filter(initial_filter);
        let on_action: Rc<dyn Fn(PackageSummary)> = {
            let runner_c = runner.clone();
            let toast_c = Rc::clone(&on_toast);
            Rc::new(move |pkg: PackageSummary| {
                if pkg.installed {
                    launch_summary(&pkg, &toast_c);
                } else if pkg.source == PackageSource::AppImage {
                    if let Some(repo) = appimage::lookup_catalog_repo(&pkg.id) {
                        runner_c.enqueue(TaskKind::DownloadAppImageGitHub {
                            repo: repo.to_string(),
                        });
                    } else {
                        toast_c(format!("No GitHub repo configured for {}", pkg.name));
                    }
                } else {
                    runner_c.enqueue(TaskKind::Install {
                        id: pkg.id.clone(),
                        name: pkg.name.clone(),
                        source: pkg.source.clone(),
                    });
                }
            })
        };

        let root = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(true);
        root.add_css_class("obsidian-canvas");

        let body = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
        body.set_margin_top(18);
        body.set_margin_bottom(28);
        body.set_margin_start(28);
        body.set_margin_end(28);

        let hero_slot = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        body.append(&hero_slot);

        let filter_bar = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        filter_bar.set_margin_top(2);
        filter_bar.set_margin_bottom(2);

        let mut source_btns = Vec::new();
        let src_defs = [
            ("All", ExploreFilter::All),
            ("Official", ExploreFilter::Official),
            ("Chaotic-AUR", ExploreFilter::ChaoticAur),
            ("AUR", ExploreFilter::Aur),
            ("Flatpak", ExploreFilter::Flatpak),
            ("AppImage", ExploreFilter::AppImage),
        ];
        let mut first_src: Option<gtk4::ToggleButton> = None;
        for (label, sf) in src_defs {
            let btn = gtk4::ToggleButton::with_label(label);
            btn.add_css_class("filter-pill");
            if let Some(ref g) = first_src {
                btn.set_group(Some(g));
            } else {
                first_src = Some(btn.clone());
            }
            if sf == init_ef {
                btn.set_active(true);
            }
            filter_bar.append(&btn);
            source_btns.push((btn, sf));
        }

        let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);
        filter_bar.append(&spacer);

        let mut cat_btns = Vec::new();
        let mut first_cat: Option<gtk4::ToggleButton> = None;
        for &cat in [
            Category::All,
            Category::Development,
            Category::Media,
            Category::Browsers,
            Category::Gaming,
        ]
        .iter()
        {
            let btn = gtk4::ToggleButton::with_label(cat.label());
            btn.add_css_class("category-pill");
            if let Some(ref g) = first_cat {
                btn.set_group(Some(g));
            } else {
                first_cat = Some(btn.clone());
            }
            if cat == Category::All {
                btn.set_active(true);
            }
            filter_bar.append(&btn);
            cat_btns.push((btn, cat));
        }

        body.append(&filter_bar);

        let partner_strip = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        partner_strip.add_css_class("partner-promo-strip");
        let partner_lbl = gtk4::Label::new(Some("✦ Also check out our partner stores:"));
        partner_lbl.add_css_class("partner-promo-label");
        let aur_link = gtk4::LinkButton::with_label(
            "https://github.com/TheFarNickel/AUR-store",
            "AUR-store ↗",
        );
        aur_link.add_css_class("partner-link-pill");
        let flat_link = gtk4::LinkButton::with_label(
            "https://github.com/whilnew/FlatStore",
            "FlatStore ↗",
        );
        flat_link.add_css_class("partner-link-pill");
        let partner_spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        partner_spacer.set_hexpand(true);
        let hide_partner = gtk4::Button::from_icon_name("window-close-symbolic");
        hide_partner.add_css_class("flat");
        hide_partner.set_tooltip_text(Some("Hide"));
        {
            let strip_c = partner_strip.clone();
            hide_partner.connect_clicked(move |_| {
                strip_c.set_visible(false);
            });
        }
        partner_strip.append(&partner_lbl);
        partner_strip.append(&aur_link);
        partner_strip.append(&flat_link);
        partner_strip.append(&partner_spacer);
        partner_strip.append(&hide_partner);
        body.append(&partner_strip);

        let section_label = gtk4::Label::new(None);
        section_label.add_css_class("section-heading");
        section_label.set_xalign(0.0);
        section_label.set_visible(false);
        body.append(&section_label);

        let content_stack = gtk4::Stack::new();
        content_stack.set_hexpand(true);
        content_stack.set_vexpand(true);
        content_stack.set_transition_type(gtk4::StackTransitionType::Crossfade);

        let spinner = gtk4::Spinner::new();
        spinner.set_spinning(true);
        spinner.set_size_request(36, 36);
        let loading_box = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
        loading_box.set_valign(gtk4::Align::Center);
        loading_box.set_halign(gtk4::Align::Center);
        loading_box.set_margin_top(60);
        loading_box.append(&spinner);
        loading_box.append(&gtk4::Label::new(Some("Discovering packages...")));
        content_stack.add_named(&loading_box, Some("loading"));

        let empty_page = adw::StatusPage::builder()
            .icon_name("system-search-symbolic")
            .title("No Packages Found")
            .description("Try a different query or switch source filters above.")
            .build();
        content_stack.add_named(&empty_page, Some("empty"));

        let chaotic_actions = gtk4::Box::new(gtk4::Orientation::Horizontal, 10);
        chaotic_actions.set_halign(gtk4::Align::Center);
        let enable_chaotic_btn = gtk4::Button::with_label("Enable Chaotic-AUR");
        enable_chaotic_btn.add_css_class("cyan-action-btn");
        {
            let runner_c = runner.clone();
            let toast_c = Rc::clone(&on_toast);
            enable_chaotic_btn.connect_clicked(move |btn| {
                let runner_i = runner_c.clone();
                let toast_i = Rc::clone(&toast_c);
                let btn_c = btn.clone();
                confirm_simple(
                    btn,
                    "Enable Chaotic-AUR Repository?",
                    "This will import the official Chaotic-AUR signing key, install chaotic-keyring & chaotic-mirrorlist, add [chaotic-aur] to /etc/pacman.conf, and sync pacman.",
                    "Enable Chaotic-AUR",
                    Rc::new(move || {
                        if runner_i.enqueue(TaskKind::EnableChaoticAur) {
                            btn_c.set_label("Enabling...");
                            btn_c.set_sensitive(false);
                            toast_i("Enabling Chaotic-AUR repository...".to_string());
                        }
                    }),
                );
            });
        }
        let chaotic_link = gtk4::LinkButton::with_label("https://aur.chaotic.cx/", "Visit aur.chaotic.cx");
        chaotic_link.add_css_class("subtle-pill-btn");
        chaotic_actions.append(&enable_chaotic_btn);
        chaotic_actions.append(&chaotic_link);

        let chaotic_empty = adw::StatusPage::builder()
            .icon_name("network-server-symbolic")
            .title("Chaotic-AUR Not Configured")
            .description("Chaotic-AUR is not enabled in /etc/pacman.conf yet. Enable it to browse and install thousands of prebuilt AUR binaries without compiling.")
            .child(&chaotic_actions)
            .build();
        content_stack.add_named(&chaotic_empty, Some("chaotic-empty"));

        let grid_wrap = gtk4::Box::new(gtk4::Orientation::Vertical, 14);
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

        let loading_more = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        loading_more.set_halign(gtk4::Align::Center);
        loading_more.set_margin_top(8);
        loading_more.set_visible(false);
        let loading_spinner = gtk4::Spinner::new();
        loading_spinner.set_size_request(18, 18);
        loading_more.append(&loading_spinner);
        loading_more.append(&gtk4::Label::new(Some("Loading more packages...")));

        let load_more_btn = gtk4::Button::with_label("Load More Packages");
        load_more_btn.add_css_class("subtle-pill-btn");
        load_more_btn.set_halign(gtk4::Align::Center);
        load_more_btn.set_margin_top(6);
        load_more_btn.set_visible(false);

        let footer_slot = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        footer_slot.set_size_request(-1, 44);
        footer_slot.set_valign(gtk4::Align::Center);
        footer_slot.append(&loading_more);
        footer_slot.append(&load_more_btn);

        grid_wrap.append(&flow_box);
        grid_wrap.append(&footer_slot);
        content_stack.add_named(&grid_wrap, Some("results"));

        body.append(&content_stack);

        let scrolled = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vexpand(true)
            .child(&body)
            .build();
        root.append(&scrolled);

        let page = Self {
            root,
            hero_slot,
            flow_box,
            content_stack,
            loading_more,
            loading_spinner,
            load_more_btn,
            section_label,
            filter: Rc::new(Cell::new(init_ef)),
            category: Rc::new(Cell::new(Category::All)),
            query: Rc::new(RefCell::new(String::new())),
            results: Rc::new(RefCell::new(Vec::new())),
            seen_keys: Rc::new(RefCell::new(HashSet::new())),
            next_page: Rc::new(Cell::new(0)),
            chaotic_offset: Rc::new(Cell::new(0)),
            has_more: Rc::new(Cell::new(false)),
            is_loading_more: Rc::new(Cell::new(false)),
            debounce_source: Rc::new(RefCell::new(None)),
            hero_timer: Rc::new(RefCell::new(None)),
            search_gen: Rc::new(Cell::new(0)),
            source_btns: Rc::new(source_btns),
            cat_btns: Rc::new(cat_btns),
            on_inspect,
            on_action,
            on_toast,
        };

        page.connect_signals(&scrolled);
        page.load_featured();
        page
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.root
    }

    pub fn set_query(&self, text: &str) {
        *self.query.borrow_mut() = text.trim().to_string();
        self.schedule_search();
    }

    pub fn set_source_filter(&self, sf: SourceFilter) {
        let ef = ExploreFilter::from_source_filter(sf);
        if self.filter.get() == ef {
            return;
        }
        self.filter.set(ef);
        for (btn, item_ef) in self.source_btns.iter() {
            if *item_ef == ef && !btn.is_active() {
                btn.set_active(true);
            }
        }
        self.trigger_search_now();
    }

    pub fn refresh_current(&self) {
        self.trigger_search_now();
    }

    fn connect_signals(&self, scrolled: &gtk4::ScrolledWindow) {
        for (btn, sf) in self.source_btns.iter() {
            let page = self.clone();
            let sf = *sf;
            btn.connect_toggled(move |b| {
                if b.is_active() && page.filter.get() != sf {
                    page.filter.set(sf);
                    page.trigger_search_now();
                }
            });
        }

        for (btn, cat) in self.cat_btns.iter() {
            let page = self.clone();
            let cat = *cat;
            btn.connect_toggled(move |b| {
                if b.is_active() && page.category.get() != cat {
                    page.category.set(cat);
                    page.trigger_search_now();
                }
            });
        }

        {
            let page = self.clone();
            self.load_more_btn.connect_clicked(move |_| {
                page.load_more_featured();
            });
        }

        {
            let page = self.clone();
            scrolled.connect_edge_reached(move |_, pos| {
                if pos == gtk4::PositionType::Bottom {
                    page.load_more_featured();
                }
            });
        }

        {
            let page = self.clone();
            let vadj = scrolled.vadjustment();
            vadj.connect_value_changed(move |adj| {
                let upper = adj.upper();
                let page_size = adj.page_size();
                if upper > page_size && adj.value() + page_size >= upper - 550.0 {
                    page.load_more_featured();
                }
            });
        }
    }

    fn schedule_search(&self) {
        if let Some(id) = self.debounce_source.borrow_mut().take() {
            id.remove();
        }
        let page = self.clone();
        let id = glib::timeout_add_local_once(Duration::from_millis(260), move || {
            page.debounce_source.borrow_mut().take();
            page.trigger_search_now();
        });
        *self.debounce_source.borrow_mut() = Some(id);
    }

    fn trigger_search_now(&self) {
        let q = self.query.borrow().clone();
        if q.is_empty() {
            self.load_featured();
            return;
        }
        if q.len() < 2 {
            return;
        }

        self.clear_hero();
        self.section_label
            .set_text(&format!("Search results for \"{}\"", q));
        self.section_label.set_visible(true);
        self.has_more.set(false);
        self.is_loading_more.set(false);
        self.loading_spinner.stop();
        self.loading_more.set_visible(false);
        self.load_more_btn.set_visible(false);

        let filter = self.filter.get();
        let next_gen = self.search_gen.get().wrapping_add(1);
        self.search_gen.set(next_gen);
        self.content_stack.set_visible_child_name("loading");

        let (tx, rx) = async_channel::bounded(1);
        runtime().spawn(async move {
            let res = run_unified_search(&q, filter).await;
            let _ = tx.send(res).await;
        });

        let page = self.clone();
        glib::spawn_future_local(async move {
            if let Ok((items, warning)) = rx.recv().await {
                if page.search_gen.get() != next_gen {
                    return;
                }
                if let Some(w) = warning {
                    (page.on_toast)(w);
                }
                page.populate_cards(items, false);
            }
        });
    }

    fn load_featured(&self) {
        let filter = self.filter.get();
        let cat = self.category.get();
        self.section_label.set_visible(false);

        let next_gen = self.search_gen.get().wrapping_add(1);
        self.search_gen.set(next_gen);
        self.next_page.set(0);
        self.chaotic_offset.set(0);
        self.has_more.set(false);
        self.is_loading_more.set(false);
        self.loading_spinner.stop();
        self.loading_more.set_visible(false);
        self.load_more_btn.set_visible(false);
        self.content_stack.set_visible_child_name("loading");

        let (tx, rx) = async_channel::bounded(1);
        runtime().spawn(async move {
            if filter == ExploreFilter::AppImage {
                let mut items = appimage::catalog_summaries(None);
                let existing: HashSet<String> = items.iter().map(|i| i.id.clone()).collect();
                for local in appimage::list_installed_appimages() {
                    if !existing.contains(&local.id) {
                        items.push(local);
                    }
                }
                let _ = tx.send((items, None, false, 0usize, 0usize)).await;
                return;
            }
            if filter == ExploreFilter::ChaoticAur {
                match pacman::list_chaotic_page(0, 19).await {
                    Ok((items, more)) => {
                        let count = items.len();
                        let _ = tx.send((items, None, more, 0, count)).await;
                    }
                    Err(e) => {
                        let _ = tx
                            .send((Vec::new(), Some(format!("Chaotic-AUR: {e}")), false, 0, 0))
                            .await;
                    }
                }
                return;
            }

            let Ok(aur) = AurClient::new() else {
                let _ = tx
                    .send((
                        Vec::new(),
                        Some("Failed to init AUR client".to_string()),
                        false,
                        0,
                        0,
                    ))
                    .await;
                return;
            };

            let seen = HashSet::new();
            let (collected, last_warn, has_more) =
                featured::load_featured_page(&aur, filter.to_source_filter(), cat, 0, &seen).await;

            let _ = tx.send((collected, last_warn, has_more, 1usize, 0)).await;
        });

        let page = self.clone();
        glib::spawn_future_local(async move {
            if let Ok((items, warn, has_more, next_p, chaotic_off)) = rx.recv().await {
                if page.search_gen.get() != next_gen {
                    return;
                }
                if let Some(w) = warn {
                    (page.on_toast)(w);
                }
                let count = items.len();
                page.next_page.set(next_p);
                page.chaotic_offset.set(chaotic_off);
                page.has_more.set(has_more);
                page.load_more_btn.set_visible(has_more);
                page.populate_cards(items, true);
                if count < 15 && has_more {
                    page.load_more_featured();
                }
            }
        });
    }

    fn load_more_featured(&self) {
        if !self.has_more.get() || self.is_loading_more.get() || !self.query.borrow().is_empty() {
            return;
        }
        self.is_loading_more.set(true);
        self.loading_spinner.start();
        self.loading_more.set_visible(true);
        self.load_more_btn.set_visible(false);

        let cur_gen = self.search_gen.get();
        let page_idx = self.next_page.get();
        let chaotic_off = self.chaotic_offset.get();
        let cat = self.category.get();
        let filter = self.filter.get();
        let seen_snapshot = self.seen_keys.borrow().clone();

        let (tx, rx) = async_channel::bounded(1);
        runtime().spawn(async move {
            if filter == ExploreFilter::ChaoticAur {
                match pacman::list_chaotic_page(chaotic_off, 18).await {
                    Ok((more_items, has_more)) => {
                        let new_off = chaotic_off + more_items.len();
                        let _ = tx.send((more_items, has_more, page_idx, new_off)).await;
                    }
                    Err(_) => {
                        let _ = tx.send((Vec::new(), false, page_idx, chaotic_off)).await;
                    }
                }
                return;
            }

            let Ok(aur) = AurClient::new() else {
                let _ = tx.send((Vec::new(), false, page_idx, chaotic_off)).await;
                return;
            };
            let (more, _, has_more) = featured::load_featured_page(
                &aur,
                filter.to_source_filter(),
                cat,
                page_idx,
                &seen_snapshot,
            )
            .await;
            let _ = tx.send((more, has_more, page_idx + 1, chaotic_off)).await;
        });

        let page = self.clone();
        glib::spawn_future_local(async move {
            if let Ok((more, has_more, next_p, new_off)) = rx.recv().await {
                if page.search_gen.get() != cur_gen {
                    return;
                }
                page.is_loading_more.set(false);
                page.loading_spinner.stop();
                page.loading_more.set_visible(false);
                page.next_page.set(next_p);
                page.chaotic_offset.set(new_off);
                page.has_more.set(has_more);
                page.load_more_btn.set_visible(has_more);
                if !more.is_empty() {
                    page.append_cards(more);
                }
            }
        });
    }

    fn clear_hero(&self) {
        if let Some(id) = self.hero_timer.borrow_mut().take() {
            id.remove();
        }
        while let Some(child) = self.hero_slot.first_child() {
            self.hero_slot.remove(&child);
        }
        self.hero_slot.set_visible(false);
    }

    fn populate_cards(&self, items: Vec<PackageSummary>, show_hero: bool) {
        while let Some(child) = self.flow_box.first_child() {
            self.flow_box.remove(&child);
        }
        self.results.borrow_mut().clear();
        self.seen_keys.borrow_mut().clear();
        self.clear_hero();

        if items.is_empty() {
            self.load_more_btn.set_visible(false);
            if self.filter.get() == ExploreFilter::ChaoticAur && self.query.borrow().is_empty() {
                self.content_stack.set_visible_child_name("chaotic-empty");
            } else {
                self.content_stack.set_visible_child_name("empty");
            }
            return;
        }

        if show_hero {
            let mut spotlight_pool: Vec<PackageSummary> = items
                .iter()
                .filter(|p| has_resolved_icon(p))
                .cloned()
                .collect();
            if spotlight_pool.is_empty() {
                spotlight_pool = items.iter().take(6).cloned().collect();
            }
            shuffle_summaries(&mut spotlight_pool);
            spotlight_pool.truncate(6);

            if !spotlight_pool.is_empty() {
                let (carousel, timer) = build_hero_carousel(
                    &spotlight_pool,
                    Rc::clone(&self.on_inspect),
                    Rc::clone(&self.on_action),
                );
                *self.hero_timer.borrow_mut() = timer;
                self.hero_slot.append(&carousel);
                self.hero_slot.set_visible(true);
            }
        }

        self.append_cards(items);
        self.content_stack.set_visible_child_name("results");
    }

    fn append_cards(&self, items: Vec<PackageSummary>) {
        let mut to_add = VecDeque::new();
        {
            let mut seen = self.seen_keys.borrow_mut();
            let mut store = self.results.borrow_mut();
            for pkg in items {
                let key = pkg_dedup_key(&pkg);
                if !seen.insert(key) {
                    continue;
                }
                store.push(pkg.clone());
                to_add.push_back(pkg);
            }
        }

        if to_add.is_empty() {
            return;
        }

        let initial_batch = if self.flow_box.first_child().is_none() {
            9
        } else {
            3
        };
        for _ in 0..initial_batch {
            if let Some(pkg) = to_add.pop_front() {
                let card = build_app_card(
                    &pkg,
                    Rc::clone(&self.on_inspect),
                    Rc::clone(&self.on_action),
                );
                self.flow_box.append(&card);
            }
        }

        if to_add.is_empty() {
            return;
        }

        let expected_gen = self.search_gen.get();
        let page = self.clone();
        let queue = Rc::new(RefCell::new(to_add));
        glib::timeout_add_local(Duration::from_millis(16), move || {
            if page.search_gen.get() != expected_gen {
                return glib::ControlFlow::Break;
            }
            let mut q = queue.borrow_mut();
            for _ in 0..3 {
                let Some(pkg) = q.pop_front() else {
                    return glib::ControlFlow::Break;
                };
                let card = build_app_card(
                    &pkg,
                    Rc::clone(&page.on_inspect),
                    Rc::clone(&page.on_action),
                );
                page.flow_box.append(&card);
            }
            if q.is_empty() {
                glib::ControlFlow::Break
            } else {
                glib::ControlFlow::Continue
            }
        });
    }
}

fn shuffle_summaries(items: &mut [PackageSummary]) {
    let mut seed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0x9e37_79b9_7f4a_7c15);
    for i in (1..items.len()).rev() {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let j = ((seed >> 33) as usize) % (i + 1);
        items.swap(i, j);
    }
}

fn pkg_dedup_key(pkg: &PackageSummary) -> String {
    format!("{}:{}", pkg.source.label(), pkg.id.to_lowercase())
}

async fn run_unified_search(
    query: &str,
    filter: ExploreFilter,
) -> (Vec<PackageSummary>, Option<String>) {
    let mut results = Vec::new();
    let mut warning: Option<String> = None;
    let installed_map = pacman::installed_versions_map().await.unwrap_or_default();

    match filter {
        ExploreFilter::AppImage => {
            let needle = query.to_lowercase();
            results.extend(appimage::catalog_summaries(None).into_iter().filter(|p| {
                p.name.to_lowercase().contains(&needle)
                    || p.id.to_lowercase().contains(&needle)
                    || p.description.to_lowercase().contains(&needle)
            }));
        }
        ExploreFilter::Flatpak => match flatpak::search_flatpak(query, 40).await {
            Ok(fp) => results.extend(fp),
            Err(e) => warning = Some(format!("Flathub search failed: {e}")),
        },
        ExploreFilter::Aur => match AurClient::new() {
            Ok(client) => match client.search_aur(query, &installed_map).await {
                Ok(a) => results.extend(a),
                Err(e) => warning = Some(format!("AUR search failed: {e}")),
            },
            Err(e) => warning = Some(format!("AUR client failed: {e}")),
        },
        ExploreFilter::Official | ExploreFilter::ChaoticAur => {
            match pacman::search_official(query).await {
                Ok(mut p) => {
                    if filter == ExploreFilter::ChaoticAur {
                        p.retain(|x| matches!(x.source, PackageSource::ChaoticAur));
                    } else {
                        p.retain(|x| matches!(x.source, PackageSource::Official(_)));
                    }
                    results.extend(p);
                }
                Err(e) => warning = Some(format!("Pacman search failed: {e}")),
            }
        }
        ExploreFilter::All => {
            let aur_client = AurClient::new().ok();
            let (pac_res, aur_res, fp_res) = tokio::join!(
                pacman::search_official(query),
                async {
                    match aur_client.as_ref() {
                        Some(c) => c.search_aur(query, &installed_map).await,
                        None => Ok(Vec::new()),
                    }
                },
                flatpak::search_flatpak(query, 30)
            );
            let needle = query.to_lowercase();
            results.extend(
                appimage::list_installed_appimages()
                    .into_iter()
                    .filter(|p| {
                        p.name.to_lowercase().contains(&needle)
                            || p.id.to_lowercase().contains(&needle)
                    }),
            );
            if let Ok(p) = pac_res {
                results.extend(p);
            }
            if let Ok(a) = aur_res {
                results.extend(a);
            }
            if let Ok(f) = fp_res {
                results.extend(f);
            }
        }
    }

    (results, warning)
}
