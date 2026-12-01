pub mod icons;
pub mod render;
pub mod state;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;
use tokio::sync::mpsc;

use crate::backend::appimage;
use crate::backend::aur::AurClient;
use crate::backend::featured;
use crate::backend::flatpak;
use crate::backend::pacman;
use crate::backend::processes;
use crate::backend::runner::TaskRunnerHandle;
use crate::backend::self_update::{self, AppTarget};
use crate::config::LayoutMode;
use crate::model::{InstalledFilter, PackageSource, SourceFilter, TaskEvent, TaskKind};
use crate::tui::icons::TuiIconCache;
use crate::tui::state::{ActiveTab, BackendMsg, ConfirmAction, InputMode, TuiSourceFilter, TuiState};

pub fn run_tui() -> io::Result<()> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;

    let orig_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
        orig_hook(info);
    }));

    enable_raw_mode()?;
    let mut stdout = io::stdout();
    execute!(stdout, EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(stdout);
    let mut terminal = Terminal::new(backend)?;

    let res = run_event_loop(&mut terminal, rt.handle());

    let _ = disable_raw_mode();
    let _ = execute!(terminal.backend_mut(), LeaveAlternateScreen);
    let _ = terminal.show_cursor();

    res
}

fn run_event_loop(
    terminal: &mut Terminal<CrosstermBackend<io::Stdout>>,
    rt: &tokio::runtime::Handle,
) -> io::Result<()> {
    let aur = Arc::new(AurClient::new().map_err(|e| io::Error::other(e.to_string()))?);
    let (runner, task_rx) = TaskRunnerHandle::spawn(rt);
    let (msg_tx, mut msg_rx) = mpsc::unbounded_channel::<BackendMsg>();

    let mut state = TuiState::new();
    runner.set_helper_preference(state.config.aur_helper);
    runner.set_appimage_dir(state.config.appimage_dir.clone());
    runner.set_remember_password(state.config.remember_password);
    let mut icon_cache = TuiIconCache::new();

    spawn_featured_page(rt, &aur, &msg_tx, &mut state, true);
    spawn_installed_load(rt, &msg_tx, &mut state);
    state.appimages = appimage::list_installed_appimages();
    spawn_updates_load(rt, &aur, &msg_tx, &mut state);
    spawn_processes_load(rt, &msg_tx);
    spawn_chaotic_check(rt, &msg_tx);
    spawn_app_update_check(rt, &msg_tx);

    let mut last_proc_poll = Instant::now();
    let mut last_tick = Instant::now();

    loop {
        if last_tick.elapsed() >= Duration::from_millis(120) {
            state.tick = state.tick.wrapping_add(1);
            last_tick = Instant::now();
        }

        let proc_interval = if state.tab == ActiveTab::Processes {
            Duration::from_secs(2)
        } else {
            Duration::from_secs(5)
        };
        if last_proc_poll.elapsed() >= proc_interval {
            spawn_processes_load(rt, &msg_tx);
            last_proc_poll = Instant::now();
        }

        while let Ok(msg) = msg_rx.try_recv() {
            handle_backend_msg(msg, &mut state, &mut icon_cache, rt, &aur, &msg_tx);
        }

        while let Ok(ev) = task_rx.try_recv() {
            let finished = matches!(ev, TaskEvent::Finished { .. });
            state.apply_task_event(&ev);
            if finished {
                featured::clear_page_cache();
                spawn_chaotic_check(rt, &msg_tx);
                spawn_installed_load(rt, &msg_tx, &mut state);
                state.appimages = appimage::list_installed_appimages();
                spawn_updates_load(rt, &aur, &msg_tx, &mut state);
                if state.tab == ActiveTab::Explore && state.in_discovery_mode {
                    spawn_featured_page(rt, &aur, &msg_tx, &mut state, true);
                } else if let Some(summary) = state.selected_summary() {
                    spawn_detail_load(rt, &aur, &msg_tx, &mut state, summary);
                }
            }
        }

        terminal.draw(|f| render::draw(f, &state, &mut icon_cache))?;

        for (pkg_id, hint) in icon_cache.take_pending_remote() {
            let tx = msg_tx.clone();
            rt.spawn(async move {
                if let Some(path) =
                    crate::backend::icons::fetch_remote_icon(&pkg_id, hint.as_deref()).await
                {
                    let _ = tx.send(BackendMsg::IconFetched { pkg_id, path });
                }
            });
        }

        if event::poll(Duration::from_millis(50))? {
            if let Event::Key(key) = event::read()? {
                if key.kind != KeyEventKind::Press {
                    continue;
                }
                if handle_key(key, &mut state, rt, &aur, &runner, &msg_tx) {
                    break;
                }
            }
        }
    }

    Ok(())
}

fn handle_backend_msg(
    msg: BackendMsg,
    state: &mut TuiState,
    icon_cache: &mut TuiIconCache,
    rt: &tokio::runtime::Handle,
    aur: &Arc<AurClient>,
    msg_tx: &mpsc::UnboundedSender<BackendMsg>,
) {
    match msg {
        BackendMsg::FeaturedPage {
            gen_id,
            page,
            pkgs,
            warning,
            has_more,
        } => {
            if state.search_gen != gen_id {
                return;
            }
            state.loading_search = false;
            state.loading_more = false;
            state.featured_page = page + 1;
            state.has_more = has_more;
            if let Some(w) = warning {
                state.status_notice = Some(w);
            }
            let was_empty = state.search_items.is_empty();
            for pkg in pkgs {
                let key = format!("{}:{}", pkg.source.label(), pkg.id);
                if state.seen_keys.insert(key) {
                    state.search_items.push(pkg);
                }
            }
            if was_empty && !state.search_items.is_empty() && state.tab == ActiveTab::Explore {
                state.search_selected = 0;
                if let Some(summary) = state.selected_summary() {
                    spawn_detail_load(rt, aur, msg_tx, state, summary);
                }
            }
        }
        BackendMsg::SearchResults {
            gen_id,
            pkgs,
            warning,
        } => {
            if state.search_gen != gen_id {
                return;
            }
            state.loading_search = false;
            if let Some(w) = warning {
                state.status_notice = Some(w);
            }
            state.search_items = pkgs;
            state.search_selected = 0;
            if state.tab == ActiveTab::Explore {
                if let Some(summary) = state.selected_summary() {
                    spawn_detail_load(rt, aur, msg_tx, state, summary);
                } else {
                    state.detail = None;
                }
            }
        }
        BackendMsg::InstalledLoaded {
            gen_id,
            pkgs,
            explicit_set,
            error,
        } => {
            if state.installed_gen != gen_id {
                return;
            }
            state.loading_installed = false;
            state.explicit_packages = explicit_set;
            if let Some(e) = error {
                state.status_notice = Some(e);
            } else {
                state.all_installed = pkgs;
                state.apply_installed_text_filter();
                if state.tab == ActiveTab::Installed {
                    if let Some(summary) = state.selected_summary() {
                        spawn_detail_load(rt, aur, msg_tx, state, summary);
                    }
                }
            }
        }
        BackendMsg::AppImagesLoaded { pkgs } => {
            state.appimages = pkgs;
            if state.appimages_selected >= state.appimages.len() {
                state.appimages_selected = state.appimages.len().saturating_sub(1);
            }
            if state.tab == ActiveTab::AppImages {
                if let Some(summary) = state.selected_summary() {
                    spawn_detail_load(rt, aur, msg_tx, state, summary);
                } else {
                    state.detail = None;
                }
            }
        }
        BackendMsg::UpdatesLoaded {
            gen_id,
            updates,
            warning,
        } => {
            if state.updates_gen != gen_id {
                return;
            }
            state.loading_updates = false;
            if let Some(w) = warning {
                state.status_notice = Some(w);
            }
            state.updates = updates;
            if state.updates_selected >= state.updates.len() {
                state.updates_selected = state.updates.len().saturating_sub(1);
            }
        }
        BackendMsg::ProcessesLoaded { snapshot } => {
            state.system_snapshot = Some(snapshot);
            let len = state.visible_processes().len();
            if state.processes_selected >= len {
                state.processes_selected = len.saturating_sub(1);
            }
        }
        BackendMsg::DetailLoaded { gen_id, result } => {
            if state.detail_gen != gen_id {
                return;
            }
            state.loading_detail = false;
            match result {
                Ok(detail) => {
                    state.detail = Some(detail);
                    state.detail_scroll = 0;
                }
                Err(e) => {
                    state.detail = None;
                    state.status_notice = Some(format!("Detail error: {e}"));
                }
            }
        }
        BackendMsg::PkgbuildLoaded { gen_id, result } => {
            if state.detail_gen != gen_id {
                return;
            }
            state.loading_pkgbuild = false;
            match result {
                Ok(text) => state.pkgbuild_text = Some(text),
                Err(e) => state.pkgbuild_text = Some(format!("Failed to load PKGBUILD: {e}")),
            }
        }
        BackendMsg::ChaoticStatus { enabled } => {
            state.chaotic_enabled = enabled;
        }
        BackendMsg::OrphansLoaded { packages } => {
            if packages.is_empty() {
                state.status_notice = Some("No orphaned packages found — system is clean.".into());
            } else {
                state.confirm_modal = Some(ConfirmAction::CleanOrphans { packages });
            }
        }
        BackendMsg::IconFetched { pkg_id, path } => {
            icon_cache.insert_fetched_icon(&pkg_id, path);
        }
        BackendMsg::AppUpdateAvailable { info } => {
            state.status_notice = Some(format!(
                "New Imperium Arcore {} available! Press [V] to download & install.",
                info.tag
            ));
            state.app_update = Some(info);
        }
        BackendMsg::AppUpdateFinished { tag, result } => {
            state.app_updating = false;
            match result {
                Ok(()) => {
                    state.app_update = None;
                    state.status_notice = Some(format!(
                        "Updated to {tag}! Quit [q] and restart imperium-arcore-tui to apply."
                    ));
                }
                Err(e) => {
                    state.status_notice = Some(format!("Self-update failed: {e}"));
                }
            }
        }
        BackendMsg::Notice(msg) => {
            state.status_notice = Some(msg);
        }
    }
}

fn handle_key(
    key: KeyEvent,
    state: &mut TuiState,
    rt: &tokio::runtime::Handle,
    aur: &Arc<AurClient>,
    runner: &TaskRunnerHandle,
    msg_tx: &mpsc::UnboundedSender<BackendMsg>,
) -> bool {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        return true;
    }

    if let Some(action) = state.confirm_modal.clone() {
        return handle_confirm_key(key, action, state, runner, rt, msg_tx);
    }

    if state.show_help {
        if matches!(
            key.code,
            KeyCode::Esc | KeyCode::Char('?') | KeyCode::Char('q') | KeyCode::Enter
        ) {
            state.show_help = false;
        }
        return false;
    }

    if state.show_settings {
        match key.code {
            KeyCode::Esc | KeyCode::Char('o') | KeyCode::Char('q') => {
                state.show_settings = false;
            }
            KeyCode::Down | KeyCode::Char('j') => {
                state.settings_selected = (state.settings_selected + 1) % 5;
            }
            KeyCode::Up | KeyCode::Char('k') => {
                state.settings_selected = if state.settings_selected == 0 {
                    4
                } else {
                    state.settings_selected - 1
                };
            }
            KeyCode::Enter | KeyCode::Char(' ') | KeyCode::Right | KeyCode::Left => {
                if let Some(notice) = state.cycle_selected_setting() {
                    state.status_notice = Some(notice);
                }
                runner.set_helper_preference(state.config.aur_helper);
                runner.set_remember_password(state.config.remember_password);
                let _ = state.config.save();
            }
            _ => {}
        }
        return false;
    }

    if state.input_mode == InputMode::AddAppImage {
        match key.code {
            KeyCode::Esc => {
                state.input_mode = InputMode::Normal;
                state.add_appimage_input.clear();
            }
            KeyCode::Enter => {
                let raw = state.add_appimage_input.trim().to_string();
                state.input_mode = InputMode::Normal;
                state.add_appimage_input.clear();
                if !raw.is_empty() {
                    if appimage::normalize_github_repo(&raw).is_some()
                        && !PathBuf::from(&raw).exists()
                    {
                        runner.enqueue(TaskKind::DownloadAppImageGitHub { repo: raw });
                    } else {
                        let tx = msg_tx.clone();
                        let dest = PathBuf::from(state.config.appimage_dir.clone());
                        rt.spawn(async move {
                            let p = PathBuf::from(&raw);
                            match appimage::import_local_appimage(&p, &dest, None, None, None, None)
                                .await
                            {
                                Ok(entry) => {
                                    let _ = tx.send(BackendMsg::AppImagesLoaded {
                                        pkgs: appimage::list_installed_appimages(),
                                    });
                                    let _ = tx.send(BackendMsg::Notice(format!(
                                        "Integrated AppImage {}",
                                        entry.name
                                    )));
                                }
                                Err(e) => {
                                    let _ = tx.send(BackendMsg::Notice(format!(
                                        "AppImage import failed: {e}"
                                    )));
                                }
                            }
                        });
                    }
                }
            }
            KeyCode::Backspace => {
                state.add_appimage_input.pop();
            }
            KeyCode::Char(c) => {
                state.add_appimage_input.push(c);
            }
            _ => {}
        }
        return false;
    }

    if state.input_mode == InputMode::Editing {
        match key.code {
            KeyCode::Esc => {
                state.input_mode = InputMode::Normal;
            }
            KeyCode::Enter => {
                state.input_mode = InputMode::Normal;
                match state.tab {
                    ActiveTab::Explore => {
                        if state.search_query.trim().is_empty() {
                            spawn_featured_page(rt, aur, msg_tx, state, true);
                        } else {
                            spawn_search(rt, aur, msg_tx, state);
                        }
                    }
                    ActiveTab::Installed => {
                        state.apply_installed_text_filter();
                        if let Some(summary) = state.selected_summary() {
                            spawn_detail_load(rt, aur, msg_tx, state, summary);
                        }
                    }
                    ActiveTab::Processes => {
                        state.processes_selected = 0;
                    }
                    _ => {}
                }
            }
            KeyCode::Backspace => match state.tab {
                ActiveTab::Explore => {
                    state.search_query.pop();
                }
                ActiveTab::Installed => {
                    state.installed_filter_text.pop();
                    state.apply_installed_text_filter();
                }
                ActiveTab::Processes => {
                    state.process_filter_text.pop();
                    state.processes_selected = 0;
                }
                _ => {}
            },
            KeyCode::Char(c) => match state.tab {
                ActiveTab::Explore => {
                    state.search_query.push(c);
                }
                ActiveTab::Installed => {
                    state.installed_filter_text.push(c);
                    state.apply_installed_text_filter();
                }
                ActiveTab::Processes => {
                    state.process_filter_text.push(c);
                    state.processes_selected = 0;
                }
                _ => {}
            },
            _ => {}
        }
        return false;
    }

    match key.code {
        KeyCode::Char('q') => return true,
        KeyCode::Char('?') => {
            state.show_help = true;
        }
        KeyCode::Char('1') => {
            state.tab = ActiveTab::Explore;
            state.show_pkgbuild = false;
            if let Some(summary) = state.selected_summary() {
                spawn_detail_load(rt, aur, msg_tx, state, summary);
            }
        }
        KeyCode::Char('2') => {
            state.tab = ActiveTab::Installed;
            state.show_pkgbuild = false;
            if let Some(summary) = state.selected_summary() {
                spawn_detail_load(rt, aur, msg_tx, state, summary);
            }
        }
        KeyCode::Char('3') => {
            state.tab = ActiveTab::AppImages;
            state.show_pkgbuild = false;
            state.appimages = appimage::list_installed_appimages();
            if let Some(summary) = state.selected_summary() {
                spawn_detail_load(rt, aur, msg_tx, state, summary);
            } else {
                state.detail = None;
            }
        }
        KeyCode::Char('4') => {
            state.tab = ActiveTab::Processes;
            state.show_pkgbuild = false;
            spawn_processes_load(rt, msg_tx);
        }
        KeyCode::Char('5') => {
            state.tab = ActiveTab::Updates;
            state.show_pkgbuild = false;
        }
        KeyCode::Char('/') => {
            if matches!(
                state.tab,
                ActiveTab::Explore | ActiveTab::Installed | ActiveTab::Processes
            ) {
                state.input_mode = InputMode::Editing;
            }
        }
        KeyCode::Esc => {
            if state.show_pkgbuild {
                state.show_pkgbuild = false;
            } else if state.tab == ActiveTab::Explore && !state.search_query.is_empty() {
                state.search_query.clear();
                spawn_featured_page(rt, aur, msg_tx, state, true);
            } else if state.tab == ActiveTab::Installed && !state.installed_filter_text.is_empty() {
                state.installed_filter_text.clear();
                state.apply_installed_text_filter();
            } else if state.tab == ActiveTab::Processes && !state.process_filter_text.is_empty() {
                state.process_filter_text.clear();
                state.processes_selected = 0;
            }
        }
        KeyCode::Down | KeyCode::Char('j') => {
            if state.move_selection(1) {
                state.show_pkgbuild = false;
                if let Some(summary) = state.selected_summary() {
                    spawn_detail_load(rt, aur, msg_tx, state, summary);
                }
                if state.should_load_more_discovery() {
                    spawn_featured_page(rt, aur, msg_tx, state, false);
                }
            }
        }
        KeyCode::Up | KeyCode::Char('k') => {
            if state.tab == ActiveTab::Processes && key.code == KeyCode::Char('k') {
                if let Some(proc_info) = state.visible_processes().get(state.processes_selected) {
                    let pid = proc_info.pid;
                    let name = proc_info.name.clone();
                    match processes::terminate_process(pid, false) {
                        Ok(()) => {
                            state.status_notice = Some(format!("Sent SIGTERM to {name} (PID {pid})"));
                            spawn_processes_load(rt, msg_tx);
                        }
                        Err(e) => {
                            state.status_notice = Some(format!("Stop failed: {e}"));
                        }
                    }
                }
            } else if state.move_selection(-1) {
                state.show_pkgbuild = false;
                if let Some(summary) = state.selected_summary() {
                    spawn_detail_load(rt, aur, msg_tx, state, summary);
                }
            }
        }
        KeyCode::Char('K') => {
            if state.tab == ActiveTab::Processes {
                if let Some(proc_info) = state.visible_processes().get(state.processes_selected) {
                    state.confirm_modal = Some(ConfirmAction::ForceKillProcess {
                        pid: proc_info.pid,
                        name: proc_info.name.clone(),
                    });
                }
            }
        }
        KeyCode::PageDown => {
            if state.move_selection(10) {
                state.show_pkgbuild = false;
                if let Some(summary) = state.selected_summary() {
                    spawn_detail_load(rt, aur, msg_tx, state, summary);
                }
                if state.should_load_more_discovery() {
                    spawn_featured_page(rt, aur, msg_tx, state, false);
                }
            }
        }
        KeyCode::PageUp => {
            if state.move_selection(-10) {
                state.show_pkgbuild = false;
                if let Some(summary) = state.selected_summary() {
                    spawn_detail_load(rt, aur, msg_tx, state, summary);
                }
            }
        }
        KeyCode::Char('J') => {
            state.detail_scroll = state.detail_scroll.saturating_add(3);
        }
        KeyCode::Char('H') => {
            state.detail_scroll = state.detail_scroll.saturating_sub(3);
        }
        KeyCode::Char('f') => match state.tab {
            ActiveTab::Explore => {
                state.cycle_source_filter();
                if state.in_discovery_mode {
                    spawn_featured_page(rt, aur, msg_tx, state, true);
                } else {
                    spawn_search(rt, aur, msg_tx, state);
                }
            }
            ActiveTab::Installed => {
                state.cycle_installed_filter();
                spawn_installed_load(rt, msg_tx, state);
            }
            ActiveTab::Processes => {
                state.processes_apps_only = !state.processes_apps_only;
                state.processes_selected = 0;
            }
            _ => {}
        },
        KeyCode::Tab => {
            if state.tab == ActiveTab::Explore && state.in_discovery_mode {
                state.next_category();
                spawn_featured_page(rt, aur, msg_tx, state, true);
            }
        }
        KeyCode::BackTab => {
            if state.tab == ActiveTab::Explore && state.in_discovery_mode {
                state.prev_category();
                spawn_featured_page(rt, aur, msg_tx, state, true);
            }
        }
        KeyCode::Char('e') => {
            if state.tab == ActiveTab::Explore
                && state.source_filter == TuiSourceFilter::ChaoticAur
                && !state.chaotic_enabled
            {
                state.confirm_modal = Some(ConfirmAction::EnableChaoticAur);
            }
        }
        KeyCode::Char('m') => {
            if state.tab == ActiveTab::Installed {
                if let Some(summary) = state.selected_summary() {
                    if summary.source.is_pacman_repo() || summary.source.is_aur() {
                        let currently_explicit = state.explicit_packages.contains(&summary.id);
                        runner.enqueue(TaskKind::SetInstallReason {
                            id: summary.id,
                            as_explicit: !currently_explicit,
                        });
                    }
                }
            }
        }
        KeyCode::Char('c') => {
            if state.tab == ActiveTab::Installed {
                let tx = msg_tx.clone();
                rt.spawn(async move {
                    let packages = pacman::list_orphan_packages().await;
                    let _ = tx.send(BackendMsg::OrphansLoaded { packages });
                });
            }
        }
        KeyCode::Char('C') => {
            if state.tab == ActiveTab::Installed {
                state.confirm_modal = Some(ConfirmAction::ClearCache);
            }
        }
        KeyCode::Char('a') => {
            if matches!(state.tab, ActiveTab::AppImages | ActiveTab::Explore) {
                state.input_mode = InputMode::AddAppImage;
                state.add_appimage_input.clear();
            }
        }
        KeyCode::Char('i') => {
            if let Some(summary) = state.selected_summary() {
                if !summary.installed {
                    if summary.source == PackageSource::AppImage {
                        if let Some(cat) = appimage::catalog_items()
                            .iter()
                            .find(|c| c.id == summary.id)
                        {
                            runner.enqueue(TaskKind::DownloadAppImageGitHub {
                                repo: cat.repo.to_string(),
                            });
                        }
                    } else {
                        runner.enqueue(TaskKind::Install {
                            id: summary.id,
                            name: summary.name,
                            source: summary.source,
                        });
                    }
                }
            }
        }
        KeyCode::Char('d') => {
            if let Some(summary) = state.selected_summary() {
                if summary.installed {
                    state.confirm_modal = Some(ConfirmAction::Uninstall {
                        id: summary.id,
                        name: summary.name,
                        source: summary.source,
                        step: 1,
                    });
                }
            }
        }
        KeyCode::Char('l') => {
            if let Some(detail) = state.detail.clone() {
                let tx = msg_tx.clone();
                rt.spawn(async move {
                    let res = match detail.summary.source {
                        PackageSource::AppImage => {
                            if let Some(ref entry) = detail.appimage {
                                appimage::launch_appimage(entry)
                            } else {
                                Err(crate::model::StoreError::NotFound(detail.summary.id))
                            }
                        }
                        PackageSource::Flatpak(_) => flatpak::launch_flatpak(&detail.summary.id),
                        _ => pacman::launch_package(&detail.summary.id).await,
                    };
                    if let Err(e) = res {
                        let _ = tx.send(BackendMsg::Notice(format!("Launch failed: {e}")));
                    } else {
                        let _ = tx.send(BackendMsg::Notice(format!(
                            "Launched {}",
                            detail.summary.name
                        )));
                    }
                });
            }
        }
        KeyCode::Char('p') => {
            if let Some(detail) = state.detail.clone() {
                if detail.summary.source.is_aur() {
                    if state.show_pkgbuild {
                        state.show_pkgbuild = false;
                    } else {
                        state.show_pkgbuild = true;
                        state.loading_pkgbuild = true;
                        state.pkgbuild_text = None;
                        let gen_id = state.detail_gen;
                        let pkgbase = detail
                            .package_base
                            .unwrap_or_else(|| detail.summary.id.clone());
                        let aur_c = Arc::clone(aur);
                        let tx = msg_tx.clone();
                        rt.spawn(async move {
                            let res = aur_c
                                .fetch_pkgbuild(&pkgbase)
                                .await
                                .map_err(|e| e.to_string());
                            let _ = tx.send(BackendMsg::PkgbuildLoaded { gen_id, result: res });
                        });
                    }
                }
            }
        }
        KeyCode::Char('u') => match state.tab {
            ActiveTab::Updates => {
                if let Some(item) = state.updates.get(state.updates_selected).cloned() {
                    if item.source == PackageSource::AppImage {
                        runner.enqueue(TaskKind::UpdateAppImage {
                            id: item.id,
                            name: item.name,
                        });
                    } else {
                        runner.enqueue(TaskKind::UpdatePackage {
                            id: item.id,
                            name: item.name,
                            source: item.source,
                        });
                    }
                }
            }
            ActiveTab::AppImages => {
                if let Some(summary) = state.selected_summary() {
                    runner.enqueue(TaskKind::UpdateAppImage {
                        id: summary.id,
                        name: summary.name,
                    });
                }
            }
            _ => {}
        },
        KeyCode::Char('U') => {
            runner.enqueue(TaskKind::UpdateAll);
        }
        KeyCode::Char('r') => match state.tab {
            ActiveTab::Installed => spawn_installed_load(rt, msg_tx, state),
            ActiveTab::AppImages => {
                state.appimages = appimage::list_installed_appimages();
                if let Some(summary) = state.selected_summary() {
                    spawn_detail_load(rt, aur, msg_tx, state, summary);
                }
            }
            ActiveTab::Processes => spawn_processes_load(rt, msg_tx),
            ActiveTab::Updates => spawn_updates_load(rt, aur, msg_tx, state),
            ActiveTab::Explore => {
                if state.in_discovery_mode {
                    spawn_featured_page(rt, aur, msg_tx, state, true);
                } else {
                    spawn_search(rt, aur, msg_tx, state);
                }
            }
        },
        KeyCode::Char('g') => {
            state.show_logs = !state.show_logs;
        }
        KeyCode::Char('x') => {
            runner.cancel_current();
        }
        KeyCode::Char('b') => {
            if state.config.layout == LayoutMode::Sidebar {
                state.show_sidebar = !state.show_sidebar;
            }
        }
        KeyCode::Char('o') => {
            state.show_settings = true;
            state.settings_selected = 0;
        }
        KeyCode::Char('V') => {
            if !state.app_updating {
                if let Some(info) = state.app_update.clone() {
                    state.confirm_modal = Some(ConfirmAction::SelfUpdate(info));
                }
            }
        }
        _ => {}
    }

    false
}

fn handle_confirm_key(
    key: KeyEvent,
    action: ConfirmAction,
    state: &mut TuiState,
    runner: &TaskRunnerHandle,
    rt: &tokio::runtime::Handle,
    msg_tx: &mpsc::UnboundedSender<BackendMsg>,
) -> bool {
    match key.code {
        KeyCode::Esc | KeyCode::Char('n') | KeyCode::Char('N') => {
            state.confirm_modal = None;
        }
        KeyCode::Enter | KeyCode::Char('y') | KeyCode::Char('Y') => match action {
            ConfirmAction::Uninstall {
                id,
                name,
                source,
                step,
            } => {
                if step < 3 {
                    state.confirm_modal = Some(ConfirmAction::Uninstall {
                        id,
                        name,
                        source,
                        step: step + 1,
                    });
                } else {
                    state.confirm_modal = None;
                    state.status_notice = Some(format!("Fair, uninstalling {name}..."));
                    runner.enqueue(TaskKind::Remove { id, name, source });
                }
            }
            ConfirmAction::EnableChaoticAur => {
                state.confirm_modal = None;
                runner.enqueue(TaskKind::EnableChaoticAur);
            }
            ConfirmAction::CleanOrphans { packages } => {
                state.confirm_modal = None;
                runner.enqueue(TaskKind::CleanOrphans { packages });
            }
            ConfirmAction::ClearCache => {
                state.confirm_modal = None;
                runner.enqueue(TaskKind::ClearPackageCache);
            }
            ConfirmAction::ForceKillProcess { pid, name } => {
                state.confirm_modal = None;
                match processes::terminate_process(pid, true) {
                    Ok(()) => {
                        state.status_notice = Some(format!("Force killed {name} (PID {pid})"));
                        spawn_processes_load(rt, msg_tx);
                    }
                    Err(e) => {
                        state.status_notice = Some(format!("Force kill failed: {e}"));
                    }
                }
            }
            ConfirmAction::SelfUpdate(info) => {
                state.confirm_modal = None;
                state.app_updating = true;
                let tx = msg_tx.clone();
                let use_saved_auth = state.config.remember_password;
                rt.spawn(async move {
                    let tx_prog = tx.clone();
                    let tag = info.tag.clone();
                    let res = self_update::download_and_install_update(
                        &info,
                        AppTarget::Tui,
                        use_saved_auth,
                        move |line| {
                            let _ = tx_prog.send(BackendMsg::Notice(line));
                        },
                    )
                    .await
                    .map(|_| ())
                    .map_err(|e| e.to_string());
                    let _ = tx.send(BackendMsg::AppUpdateFinished { tag, result: res });
                });
            }
        },
        _ => {}
    }
    false
}

fn spawn_featured_page(
    rt: &tokio::runtime::Handle,
    aur: &Arc<AurClient>,
    msg_tx: &mpsc::UnboundedSender<BackendMsg>,
    state: &mut TuiState,
    reset: bool,
) {
    if reset {
        state.search_gen = state.search_gen.wrapping_add(1);
        state.in_discovery_mode = true;
        state.featured_page = 0;
        state.has_more = true;
        state.search_items.clear();
        state.seen_keys.clear();
        state.search_selected = 0;
        state.loading_search = true;
        state.loading_more = false;
    } else {
        state.loading_more = true;
    }

    let gen_id = state.search_gen;
    let page = state.featured_page;
    let filter = state.source_filter;
    let category = state.current_category();
    let seen = state.seen_keys.clone();
    let aur_c = Arc::clone(aur);
    let tx = msg_tx.clone();

    rt.spawn(async move {
        let (pkgs, warning, has_more) = match filter {
            TuiSourceFilter::ChaoticAur => {
                if !pacman::has_chaotic_aur().await {
                    (Vec::new(), None, false)
                } else {
                    match pacman::list_chaotic_page(page, 24).await {
                        Ok((items, more)) => (items, None, more),
                        Err(e) => (Vec::new(), Some(e.to_string()), false),
                    }
                }
            }
            TuiSourceFilter::AppImage => {
                let items = if page == 0 {
                    appimage::catalog_summaries(None)
                } else {
                    Vec::new()
                };
                (items, None, false)
            }
            other => {
                let sf = match other {
                    TuiSourceFilter::Official => SourceFilter::Official,
                    TuiSourceFilter::Aur => SourceFilter::Aur,
                    TuiSourceFilter::Flatpak => SourceFilter::Flatpak,
                    _ => SourceFilter::All,
                };
                featured::load_featured_page(&aur_c, sf, category, page, &seen).await
            }
        };
        let _ = tx.send(BackendMsg::FeaturedPage {
            gen_id,
            page,
            pkgs,
            warning,
            has_more,
        });
    });
}

fn spawn_search(
    rt: &tokio::runtime::Handle,
    aur: &Arc<AurClient>,
    msg_tx: &mpsc::UnboundedSender<BackendMsg>,
    state: &mut TuiState,
) {
    state.search_gen = state.search_gen.wrapping_add(1);
    state.in_discovery_mode = false;
    state.loading_search = true;
    state.loading_more = false;
    state.has_more = false;
    state.search_items.clear();
    state.search_selected = 0;

    let gen_id = state.search_gen;
    let query = state.search_query.trim().to_string();
    let filter = state.source_filter;
    let aur_c = Arc::clone(aur);
    let tx = msg_tx.clone();

    rt.spawn(async move {
        let installed_map = pacman::installed_versions_map().await.unwrap_or_default();
        let (pac_res, aur_res, fp_res, ai_items) = tokio::join!(
            async {
                if matches!(
                    filter,
                    TuiSourceFilter::All | TuiSourceFilter::Official | TuiSourceFilter::ChaoticAur
                ) {
                    pacman::search_official(&query).await
                } else {
                    Ok(Vec::new())
                }
            },
            async {
                if matches!(filter, TuiSourceFilter::All | TuiSourceFilter::Aur) {
                    aur_c.search_aur(&query, &installed_map).await
                } else {
                    Ok(Vec::new())
                }
            },
            async {
                if matches!(filter, TuiSourceFilter::All | TuiSourceFilter::Flatpak)
                    && flatpak::is_available()
                {
                    flatpak::search_flatpak(&query, 40).await
                } else {
                    Ok(Vec::new())
                }
            },
            async {
                if matches!(filter, TuiSourceFilter::All | TuiSourceFilter::AppImage) {
                    let needle = query.to_lowercase();
                    appimage::catalog_summaries(None)
                        .into_iter()
                        .filter(|p| {
                            p.name.to_lowercase().contains(&needle)
                                || p.id.to_lowercase().contains(&needle)
                                || p.description.to_lowercase().contains(&needle)
                        })
                        .collect()
                } else {
                    Vec::new()
                }
            }
        );

        let mut combined = Vec::new();
        let mut warnings = Vec::new();

        match pac_res {
            Ok(mut items) => {
                if filter == TuiSourceFilter::ChaoticAur {
                    items.retain(|p| p.source.is_chaotic());
                } else if filter == TuiSourceFilter::Official {
                    items.retain(|p| matches!(p.source, PackageSource::Official(_)));
                }
                combined.extend(items);
            }
            Err(e) => warnings.push(format!("Pacman: {e}")),
        }
        match aur_res {
            Ok(items) => combined.extend(items),
            Err(e) => warnings.push(format!("AUR: {e}")),
        }
        match fp_res {
            Ok(items) => combined.extend(items),
            Err(e) => warnings.push(format!("Flatpak: {e}")),
        }
        combined.extend(ai_items);

        let q = query.to_lowercase();
        combined.sort_by(|a, b| {
            let score = |p: &crate::model::PackageSummary| -> u8 {
                let n = p.name.to_lowercase();
                if n == q {
                    0
                } else if n.starts_with(&q) {
                    1
                } else {
                    2
                }
            };
            score(a)
                .cmp(&score(b))
                .then_with(|| b.installed.cmp(&a.installed))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });

        let warning = if warnings.is_empty() {
            None
        } else {
            Some(warnings.join(" | "))
        };
        let _ = tx.send(BackendMsg::SearchResults {
            gen_id,
            pkgs: combined,
            warning,
        });
    });
}

fn spawn_installed_load(
    rt: &tokio::runtime::Handle,
    msg_tx: &mpsc::UnboundedSender<BackendMsg>,
    state: &mut TuiState,
) {
    state.installed_gen = state.installed_gen.wrapping_add(1);
    state.loading_installed = true;
    let gen_id = state.installed_gen;
    let filter = state.installed_filter;
    let tx = msg_tx.clone();

    rt.spawn(async move {
        let mut pkgs = Vec::new();
        let mut error = None;
        let explicit_set = pacman::list_explicit_names().await;

        if matches!(
            filter,
            InstalledFilter::All
                | InstalledFilter::Official
                | InstalledFilter::Aur
                | InstalledFilter::Explicit
        ) {
            match pacman::list_installed_pacman(filter).await {
                Ok(items) => pkgs.extend(items),
                Err(e) => error = Some(e.to_string()),
            }
        }
        if matches!(filter, InstalledFilter::All | InstalledFilter::Flatpak)
            && flatpak::is_available()
        {
            if let Ok(items) = flatpak::list_installed_flatpaks().await {
                pkgs.extend(items);
            }
        }
        if matches!(filter, InstalledFilter::All | InstalledFilter::AppImage) {
            pkgs.extend(appimage::list_installed_appimages());
        }

        pkgs.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        let _ = tx.send(BackendMsg::InstalledLoaded {
            gen_id,
            pkgs,
            explicit_set,
            error,
        });
    });
}

fn spawn_updates_load(
    rt: &tokio::runtime::Handle,
    aur: &Arc<AurClient>,
    msg_tx: &mpsc::UnboundedSender<BackendMsg>,
    state: &mut TuiState,
) {
    state.updates_gen = state.updates_gen.wrapping_add(1);
    state.loading_updates = true;
    let gen_id = state.updates_gen;
    let aur_c = Arc::clone(aur);
    let tx = msg_tx.clone();

    rt.spawn(async move {
        let foreign = pacman::list_foreign_versions().await.unwrap_or_default();
        let (pac_res, aur_res, fp_res, ai_res) = tokio::join!(
            pacman::check_official_updates(),
            aur_c.check_aur_updates(&foreign),
            async {
                if flatpak::is_available() {
                    flatpak::check_flatpak_updates().await
                } else {
                    Ok(Vec::new())
                }
            },
            appimage::check_appimage_updates()
        );

        let mut all = Vec::new();
        let mut warns = Vec::new();
        match pac_res {
            Ok(v) => all.extend(v),
            Err(e) => warns.push(format!("Pacman: {e}")),
        }
        match aur_res {
            Ok(v) => all.extend(v),
            Err(e) => warns.push(format!("AUR: {e}")),
        }
        match fp_res {
            Ok(v) => all.extend(v),
            Err(e) => warns.push(format!("Flatpak: {e}")),
        }
        match ai_res {
            Ok(v) => all.extend(v),
            Err(e) => warns.push(format!("AppImage: {e}")),
        }

        let warning = if warns.is_empty() {
            None
        } else {
            Some(warns.join(" | "))
        };
        let _ = tx.send(BackendMsg::UpdatesLoaded {
            gen_id,
            updates: all,
            warning,
        });
    });
}

fn spawn_processes_load(
    rt: &tokio::runtime::Handle,
    msg_tx: &mpsc::UnboundedSender<BackendMsg>,
) {
    let tx = msg_tx.clone();
    rt.spawn(async move {
        let snapshot = tokio::task::spawn_blocking(processes::collect_snapshot)
            .await
            .unwrap_or_else(|_| processes::collect_snapshot());
        let _ = tx.send(BackendMsg::ProcessesLoaded { snapshot });
    });
}

fn spawn_app_update_check(
    rt: &tokio::runtime::Handle,
    msg_tx: &mpsc::UnboundedSender<BackendMsg>,
) {
    let tx = msg_tx.clone();
    rt.spawn(async move {
        if let Ok(Some(info)) = self_update::check_for_app_update(AppTarget::Tui).await {
            let _ = tx.send(BackendMsg::AppUpdateAvailable { info });
        }
    });
}

fn spawn_chaotic_check(
    rt: &tokio::runtime::Handle,
    msg_tx: &mpsc::UnboundedSender<BackendMsg>,
) {
    let tx = msg_tx.clone();
    rt.spawn(async move {
        let enabled = pacman::has_chaotic_aur().await;
        let _ = tx.send(BackendMsg::ChaoticStatus { enabled });
    });
}

fn spawn_detail_load(
    rt: &tokio::runtime::Handle,
    aur: &Arc<AurClient>,
    msg_tx: &mpsc::UnboundedSender<BackendMsg>,
    state: &mut TuiState,
    summary: crate::model::PackageSummary,
) {
    state.detail_gen = state.detail_gen.wrapping_add(1);
    state.loading_detail = true;
    state.detail = None;
    let gen_id = state.detail_gen;
    let aur_c = Arc::clone(aur);
    let tx = msg_tx.clone();

    rt.spawn(async move {
        let res = match summary.source {
            PackageSource::AppImage => appimage::get_appimage_detail(&summary.id),
            PackageSource::Flatpak(ref remote) => {
                flatpak::get_flatpak_detail(&summary.id, remote, summary.installed).await
            }
            PackageSource::Aur => {
                let installed_map = pacman::installed_versions_map().await.unwrap_or_default();
                aur_c.get_aur_detail(&summary.id, &installed_map).await
            }
            PackageSource::Official(_) | PackageSource::ChaoticAur => {
                pacman::get_official_detail(&summary.id, summary.installed).await
            }
        }
        .map_err(|e| e.to_string());

        let _ = tx.send(BackendMsg::DetailLoaded { gen_id, result: res });
    });
}
