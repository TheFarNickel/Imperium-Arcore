use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::*;

use crate::backend::processes::{self, ProcessInfo, SystemSnapshot};
use crate::model::{PackageSource, PackageSummary};
use crate::ui::icons::build_package_icon;
use crate::ui::widgets::confirm_simple;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProcessFilter {
    DesktopApps,
    All,
    TopCpu,
    TopRam,
}

#[derive(Clone)]
pub struct ProcessesPage {
    root: gtk4::Box,
    cpu_value: gtk4::Label,
    cpu_bar: gtk4::ProgressBar,
    mem_value: gtk4::Label,
    mem_bar: gtk4::ProgressBar,
    procs_value: gtk4::Label,
    apps_value: gtk4::Label,
    search_entry: gtk4::SearchEntry,
    list_box: gtk4::Box,
    filter: Rc<Cell<ProcessFilter>>,
    auto_refresh: Rc<Cell<bool>>,
    active_view: Rc<Cell<bool>>,
    last_snapshot: Rc<RefCell<Option<SystemSnapshot>>>,
    on_toast: Rc<dyn Fn(String)>,
}

impl ProcessesPage {
    pub fn new(on_toast: Rc<dyn Fn(String)>) -> Self {
        let root = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        root.set_hexpand(true);
        root.set_vexpand(true);
        root.add_css_class("obsidian-canvas");

        let body = gtk4::Box::new(gtk4::Orientation::Vertical, 16);
        body.set_margin_top(18);
        body.set_margin_bottom(28);
        body.set_margin_start(28);
        body.set_margin_end(28);

        let header = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
        let title = gtk4::Label::new(Some("Live Process & System Manager"));
        title.add_css_class("section-heading");
        title.set_xalign(0.0);
        title.set_hexpand(true);

        let auto_btn = gtk4::ToggleButton::with_label("Auto-Refresh (2s)");
        auto_btn.add_css_class("filter-pill");
        auto_btn.set_active(true);

        let refresh_btn = gtk4::Button::from_icon_name("view-refresh-symbolic");
        refresh_btn.add_css_class("subtle-pill-btn");
        refresh_btn.set_tooltip_text(Some("Refresh now"));

        header.append(&title);
        header.append(&auto_btn);
        header.append(&refresh_btn);
        body.append(&header);

        let kpi_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
        kpi_row.set_homogeneous(true);

        let (cpu_tile, cpu_value, cpu_bar) = build_meter_tile("CPU LOAD", "0.0%");
        let (mem_tile, mem_value, mem_bar) = build_meter_tile("MEMORY (RAM)", "0.0 / 0.0 GiB");
        let (procs_tile, procs_value) = build_stat_tile("TOTAL PROCESSES", "0");
        let (apps_tile, apps_value) = build_stat_tile("ACTIVE USER APPS", "0");

        kpi_row.append(&cpu_tile);
        kpi_row.append(&mem_tile);
        kpi_row.append(&procs_tile);
        kpi_row.append(&apps_tile);
        body.append(&kpi_row);

        let filter_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        let btn_apps = gtk4::ToggleButton::with_label("Desktop Apps");
        btn_apps.add_css_class("filter-pill");
        btn_apps.set_active(true);

        let btn_all = gtk4::ToggleButton::with_label("All Processes");
        btn_all.add_css_class("filter-pill");
        btn_all.set_group(Some(&btn_apps));

        let btn_cpu = gtk4::ToggleButton::with_label("Top CPU");
        btn_cpu.add_css_class("filter-pill");
        btn_cpu.set_group(Some(&btn_apps));

        let btn_ram = gtk4::ToggleButton::with_label("Top RAM");
        btn_ram.add_css_class("filter-pill");
        btn_ram.set_group(Some(&btn_apps));

        let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
        spacer.set_hexpand(true);

        let search_entry = gtk4::SearchEntry::new();
        search_entry.set_placeholder_text(Some("Filter by name, command, or PID..."));
        search_entry.set_width_request(260);
        search_entry.add_css_class("omni-search");

        filter_row.append(&btn_apps);
        filter_row.append(&btn_all);
        filter_row.append(&btn_cpu);
        filter_row.append(&btn_ram);
        filter_row.append(&spacer);
        filter_row.append(&search_entry);
        body.append(&filter_row);

        let list_box = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
        body.append(&list_box);

        let scrolled = gtk4::ScrolledWindow::builder()
            .hscrollbar_policy(gtk4::PolicyType::Never)
            .vexpand(true)
            .child(&body)
            .build();
        root.append(&scrolled);

        let page = Self {
            root,
            cpu_value,
            cpu_bar,
            mem_value,
            mem_bar,
            procs_value,
            apps_value,
            search_entry,
            list_box,
            filter: Rc::new(Cell::new(ProcessFilter::DesktopApps)),
            auto_refresh: Rc::new(Cell::new(true)),
            active_view: Rc::new(Cell::new(false)),
            last_snapshot: Rc::new(RefCell::new(None)),
            on_toast,
        };

        {
            let p = page.clone();
            refresh_btn.connect_clicked(move |_| p.refresh_now());
        }
        {
            let auto = Rc::clone(&page.auto_refresh);
            auto_btn.connect_toggled(move |b| {
                auto.set(b.is_active());
            });
        }
        {
            let p = page.clone();
            page.search_entry.connect_search_changed(move |_| {
                p.render_current();
            });
        }
        for (btn, mode) in [
            (&btn_apps, ProcessFilter::DesktopApps),
            (&btn_all, ProcessFilter::All),
            (&btn_cpu, ProcessFilter::TopCpu),
            (&btn_ram, ProcessFilter::TopRam),
        ] {
            let p = page.clone();
            btn.connect_toggled(move |b| {
                if b.is_active() && p.filter.get() != mode {
                    p.filter.set(mode);
                    p.render_current();
                }
            });
        }

        {
            let p = page.clone();
            glib::timeout_add_local(Duration::from_secs(2), move || {
                if p.active_view.get() && p.auto_refresh.get() {
                    p.refresh_now();
                }
                glib::ControlFlow::Continue
            });
        }

        page
    }

    pub fn widget(&self) -> &gtk4::Box {
        &self.root
    }

    pub fn set_active(&self, active: bool) {
        let was_active = self.active_view.replace(active);
        if active && !was_active {
            self.refresh_now();
        }
    }

    pub fn refresh_now(&self) {
        let snap = processes::collect_snapshot();
        self.cpu_value
            .set_text(&format!("{:.1}%  ({} cores)", snap.cpu_percent, snap.cpu_cores));
        self.cpu_bar
            .set_fraction((snap.cpu_percent / 100.0).clamp(0.0, 1.0));

        self.mem_value.set_text(&format!(
            "{:.1} / {:.1} GiB ({:.0}%)",
            snap.mem_used_mib as f64 / 1024.0,
            snap.mem_total_mib as f64 / 1024.0,
            snap.mem_percent
        ));
        self.mem_bar
            .set_fraction((snap.mem_percent / 100.0).clamp(0.0, 1.0));

        self.procs_value.set_text(&snap.total_processes.to_string());
        let app_count = snap.processes.iter().filter(|p| p.is_user_app).count();
        self.apps_value.set_text(&app_count.to_string());

        *self.last_snapshot.borrow_mut() = Some(snap);
        self.render_current();
    }

    fn render_current(&self) {
        while let Some(child) = self.list_box.first_child() {
            self.list_box.remove(&child);
        }

        let Some(ref snap) = *self.last_snapshot.borrow() else {
            return;
        };

        let needle = self.search_entry.text().trim().to_lowercase();
        let filter = self.filter.get();

        if filter == ProcessFilter::DesktopApps {
            struct AppGroup {
                name: String,
                cmdline: String,
                pids: Vec<i32>,
                cpu_percent: f64,
                mem_mib: f64,
            }
            let mut groups: HashMap<String, AppGroup> = HashMap::new();
            for p in snap.processes.iter().filter(|p| p.is_user_app) {
                if !needle.is_empty()
                    && !p.name.to_lowercase().contains(&needle)
                    && !p.cmdline.to_lowercase().contains(&needle)
                    && !p.pid.to_string().contains(&needle)
                {
                    continue;
                }
                let entry = groups.entry(p.name.clone()).or_insert_with(|| AppGroup {
                    name: p.name.clone(),
                    cmdline: p.cmdline.clone(),
                    pids: Vec::new(),
                    cpu_percent: 0.0,
                    mem_mib: 0.0,
                });
                entry.pids.push(p.pid);
                entry.cpu_percent += p.cpu_percent;
                entry.mem_mib += p.mem_mib;
            }
            let mut grouped: Vec<AppGroup> = groups.into_values().collect();
            grouped.sort_by(|a, b| {
                b.mem_mib
                    .partial_cmp(&a.mem_mib)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            grouped.truncate(60);

            for g in grouped {
                let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
                row.add_css_class("obsidian-card");

                let fake_summary = PackageSummary {
                    id: g.name.clone(),
                    name: g.name.clone(),
                    version: String::new(),
                    description: String::new(),
                    source: PackageSource::Official("proc".to_string()),
                    installed: true,
                    installed_version: None,
                    votes: None,
                    popularity: None,
                    out_of_date: None,
                    icon_hint: None,
                };
                row.append(&build_package_icon(&fake_summary, 36));

                let info = gtk4::Box::new(gtk4::Orientation::Vertical, 3);
                info.set_hexpand(true);

                let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
                let name_lbl = gtk4::Label::new(Some(&g.name));
                name_lbl.add_css_class("card-title");
                name_lbl.set_xalign(0.0);
                top.append(&name_lbl);

                let count_text = if g.pids.len() == 1 {
                    format!("PID {}", g.pids[0])
                } else {
                    format!("{} processes", g.pids.len())
                };
                let count_badge = gtk4::Label::new(Some(&count_text));
                count_badge.add_css_class("hero-pill-tag");
                top.append(&count_badge);

                let cmd_lbl = gtk4::Label::new(Some(&g.cmdline));
                cmd_lbl.add_css_class("card-desc");
                cmd_lbl.set_xalign(0.0);
                cmd_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);

                info.append(&top);
                info.append(&cmd_lbl);
                row.append(&info);

                let cpu_lbl = gtk4::Label::new(Some(&format!("CPU {:.1}%", g.cpu_percent)));
                cpu_lbl.add_css_class("source-badge");
                cpu_lbl.add_css_class("badge-official");
                cpu_lbl.set_valign(gtk4::Align::Center);

                let mem_text = if g.mem_mib >= 1024.0 {
                    format!("{:.2} GiB", g.mem_mib / 1024.0)
                } else {
                    format!("{:.0} MiB", g.mem_mib)
                };
                let mem_lbl = gtk4::Label::new(Some(&mem_text));
                mem_lbl.add_css_class("source-badge");
                mem_lbl.add_css_class("badge-aur");
                mem_lbl.set_valign(gtk4::Align::Center);

                let stop_btn = gtk4::Button::with_label("Stop");
                stop_btn.add_css_class("subtle-pill-btn");
                stop_btn.set_valign(gtk4::Align::Center);
                {
                    let pids = g.pids.clone();
                    let name = g.name.clone();
                    let p_c = self.clone();
                    stop_btn.connect_clicked(move |_| {
                        for pid in &pids {
                            let _ = processes::terminate_process(*pid, false);
                        }
                        (p_c.on_toast)(format!("Sent SIGTERM to {name} ({} procs)", pids.len()));
                        p_c.refresh_now();
                    });
                }

                let kill_btn = gtk4::Button::with_label("Kill");
                kill_btn.add_css_class("danger-pill-btn");
                kill_btn.set_valign(gtk4::Align::Center);
                {
                    let pids = g.pids.clone();
                    let name = g.name.clone();
                    let p_c = self.clone();
                    kill_btn.connect_clicked(move |btn| {
                        let pids_i = pids.clone();
                        let name_i = name.clone();
                        let p_i = p_c.clone();
                        confirm_simple(
                            btn,
                            &format!("Force kill {name}?"),
                            &format!("Send SIGKILL to {} process(es) of {name}? Unsaved work will be lost.", pids.len()),
                            "Force Kill",
                            Rc::new(move || {
                                for pid in &pids_i {
                                    let _ = processes::terminate_process(*pid, true);
                                }
                                (p_i.on_toast)(format!("Force killed {name_i}"));
                                p_i.refresh_now();
                            }),
                        );
                    });
                }

                row.append(&cpu_lbl);
                row.append(&mem_lbl);
                row.append(&stop_btn);
                row.append(&kill_btn);
                self.list_box.append(&row);
            }
            return;
        }

        let mut list: Vec<ProcessInfo> = snap
            .processes
            .iter()
            .filter(|p| {
                needle.is_empty()
                    || p.name.to_lowercase().contains(&needle)
                    || p.cmdline.to_lowercase().contains(&needle)
                    || p.pid.to_string().contains(&needle)
            })
            .cloned()
            .collect();

        match filter {
            ProcessFilter::TopCpu => list.sort_by(|a, b| {
                b.cpu_percent
                    .partial_cmp(&a.cpu_percent)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
            _ => list.sort_by(|a, b| {
                b.mem_mib
                    .partial_cmp(&a.mem_mib)
                    .unwrap_or(std::cmp::Ordering::Equal)
            }),
        }

        list.truncate(80);

        for proc in list {
            let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 14);
            row.add_css_class("obsidian-card");

            let fake_summary = PackageSummary {
                id: proc.name.clone(),
                name: proc.name.clone(),
                version: String::new(),
                description: String::new(),
                source: PackageSource::Official("proc".to_string()),
                installed: true,
                installed_version: None,
                votes: None,
                popularity: None,
                out_of_date: None,
                icon_hint: None,
            };
            let icon = build_package_icon(&fake_summary, 36);
            row.append(&icon);

            let info = gtk4::Box::new(gtk4::Orientation::Vertical, 3);
            info.set_hexpand(true);

            let top = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
            let name_lbl = gtk4::Label::new(Some(&proc.name));
            name_lbl.add_css_class("card-title");
            name_lbl.set_xalign(0.0);

            let pid_badge = gtk4::Label::new(Some(&format!("PID {}", proc.pid)));
            pid_badge.add_css_class("hero-pill-tag");

            let state_badge = gtk4::Label::new(Some(match proc.state {
                'R' => "Running",
                'S' => "Sleeping",
                'D' => "Disk Sleep",
                'Z' => "Zombie",
                _ => "Active",
            }));
            state_badge.add_css_class("hero-pill-tag");

            top.append(&name_lbl);
            top.append(&pid_badge);
            top.append(&state_badge);

            let cmd_lbl = gtk4::Label::new(Some(&proc.cmdline));
            cmd_lbl.add_css_class("card-desc");
            cmd_lbl.set_xalign(0.0);
            cmd_lbl.set_ellipsize(gtk4::pango::EllipsizeMode::End);

            info.append(&top);
            info.append(&cmd_lbl);
            row.append(&info);

            let cpu_lbl = gtk4::Label::new(Some(&format!("CPU {:.1}%", proc.cpu_percent)));
            cpu_lbl.add_css_class("source-badge");
            cpu_lbl.add_css_class("badge-official");
            cpu_lbl.set_valign(gtk4::Align::Center);

            let mem_text = if proc.mem_mib >= 1024.0 {
                format!("{:.2} GiB", proc.mem_mib / 1024.0)
            } else {
                format!("{:.0} MiB", proc.mem_mib)
            };
            let mem_lbl = gtk4::Label::new(Some(&mem_text));
            mem_lbl.add_css_class("source-badge");
            mem_lbl.add_css_class("badge-aur");
            mem_lbl.set_valign(gtk4::Align::Center);

            let stop_btn = gtk4::Button::with_label("Stop");
            stop_btn.add_css_class("subtle-pill-btn");
            stop_btn.set_valign(gtk4::Align::Center);
            stop_btn.set_tooltip_text(Some("Send SIGTERM (graceful close)"));
            {
                let pid = proc.pid;
                let name = proc.name.clone();
                let p_c = self.clone();
                stop_btn.connect_clicked(move |_| match processes::terminate_process(pid, false) {
                    Ok(()) => {
                        (p_c.on_toast)(format!("Sent SIGTERM to {name} (PID {pid})"));
                        p_c.refresh_now();
                    }
                    Err(err) => (p_c.on_toast)(format!("Stop failed: {err}")),
                });
            }

            let kill_btn = gtk4::Button::with_label("Kill");
            kill_btn.add_css_class("danger-pill-btn");
            kill_btn.set_valign(gtk4::Align::Center);
            kill_btn.set_tooltip_text(Some("Send SIGKILL (force terminate)"));
            {
                let pid = proc.pid;
                let name = proc.name.clone();
                let p_c = self.clone();
                kill_btn.connect_clicked(move |btn| {
                    let name_i = name.clone();
                    let p_i = p_c.clone();
                    confirm_simple(
                        btn,
                        &format!("Force kill {name} (PID {pid})?"),
                        "Send SIGKILL immediately? Unsaved data may be lost.",
                        "Force Kill",
                        Rc::new(move || match processes::terminate_process(pid, true) {
                            Ok(()) => {
                                (p_i.on_toast)(format!("Force killed {name_i} (PID {pid})"));
                                p_i.refresh_now();
                            }
                            Err(err) => (p_i.on_toast)(format!("Kill failed: {err}")),
                        }),
                    );
                });
            }

            row.append(&cpu_lbl);
            row.append(&mem_lbl);
            row.append(&stop_btn);
            row.append(&kill_btn);
            self.list_box.append(&row);
        }
    }
}

fn build_meter_tile(label: &str, initial: &str) -> (gtk4::Box, gtk4::Label, gtk4::ProgressBar) {
    let tile = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    tile.add_css_class("meta-tile");
    tile.set_hexpand(true);

    let lbl = gtk4::Label::new(Some(label));
    lbl.add_css_class("meta-tile-label");
    lbl.set_xalign(0.0);

    let val = gtk4::Label::new(Some(initial));
    val.add_css_class("meta-tile-value");
    val.set_xalign(0.0);

    let bar = gtk4::ProgressBar::new();
    bar.set_fraction(0.0);

    tile.append(&lbl);
    tile.append(&val);
    tile.append(&bar);
    (tile, val, bar)
}

fn build_stat_tile(label: &str, initial: &str) -> (gtk4::Box, gtk4::Label) {
    let tile = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    tile.add_css_class("meta-tile");
    tile.set_hexpand(true);

    let lbl = gtk4::Label::new(Some(label));
    lbl.add_css_class("meta-tile-label");
    lbl.set_xalign(0.0);

    let val = gtk4::Label::new(Some(initial));
    val.add_css_class("meta-tile-value");
    val.set_xalign(0.0);

    tile.append(&lbl);
    tile.append(&val);
    (tile, val)
}
