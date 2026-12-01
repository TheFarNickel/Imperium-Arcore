use std::collections::HashSet;
use std::path::PathBuf;

use crate::backend::featured::Category;
use crate::backend::processes::SystemSnapshot;
use crate::backend::self_update::AppReleaseInfo;
use crate::config::AppConfig;
use crate::model::{
    InstalledFilter, PackageDetail, PackageSource, PackageSummary, SourceFilter, TaskEvent,
    UpdateItem,
};

pub const TUI_MAX_LOG_LINES: usize = 500;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveTab {
    Explore,
    Installed,
    AppImages,
    Processes,
    Updates,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TuiSourceFilter {
    All,
    Official,
    ChaoticAur,
    Aur,
    Flatpak,
    AppImage,
}

impl TuiSourceFilter {
    pub fn from_source_filter(f: SourceFilter) -> Self {
        match f {
            SourceFilter::All => Self::All,
            SourceFilter::Official => Self::Official,
            SourceFilter::Aur => Self::Aur,
            SourceFilter::Flatpak => Self::Flatpak,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Official => "Official",
            Self::ChaoticAur => "Chaotic-AUR",
            Self::Aur => "AUR",
            Self::Flatpak => "Flatpak",
            Self::AppImage => "AppImage",
        }
    }

    pub fn next(self) -> Self {
        match self {
            Self::All => Self::Official,
            Self::Official => Self::ChaoticAur,
            Self::ChaoticAur => Self::Aur,
            Self::Aur => Self::Flatpak,
            Self::Flatpak => Self::AppImage,
            Self::AppImage => Self::All,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Normal,
    Editing,
    AddAppImage,
}

#[derive(Debug, Clone)]
pub enum ConfirmAction {
    Uninstall {
        id: String,
        name: String,
        source: PackageSource,
        step: u8,
    },
    EnableChaoticAur,
    CleanOrphans {
        packages: Vec<String>,
    },
    ClearCache,
    ForceKillProcess {
        pid: i32,
        name: String,
    },
    SelfUpdate(AppReleaseInfo),
}

pub enum BackendMsg {
    FeaturedPage {
        gen_id: u64,
        page: usize,
        pkgs: Vec<PackageSummary>,
        warning: Option<String>,
        has_more: bool,
    },
    SearchResults {
        gen_id: u64,
        pkgs: Vec<PackageSummary>,
        warning: Option<String>,
    },
    InstalledLoaded {
        gen_id: u64,
        pkgs: Vec<PackageSummary>,
        explicit_set: HashSet<String>,
        error: Option<String>,
    },
    AppImagesLoaded {
        pkgs: Vec<PackageSummary>,
    },
    UpdatesLoaded {
        gen_id: u64,
        updates: Vec<UpdateItem>,
        warning: Option<String>,
    },
    ProcessesLoaded {
        snapshot: SystemSnapshot,
    },
    DetailLoaded {
        gen_id: u64,
        result: Result<PackageDetail, String>,
    },
    PkgbuildLoaded {
        gen_id: u64,
        result: Result<String, String>,
    },
    ChaoticStatus {
        enabled: bool,
    },
    OrphansLoaded {
        packages: Vec<String>,
    },
    IconFetched {
        pkg_id: String,
        path: PathBuf,
    },
    AppUpdateAvailable {
        info: AppReleaseInfo,
    },
    AppUpdateFinished {
        tag: String,
        result: Result<(), String>,
    },
    Notice(String),
}

pub struct TuiState {
    pub tab: ActiveTab,
    pub input_mode: InputMode,
    pub search_query: String,
    pub installed_filter_text: String,
    pub process_filter_text: String,
    pub add_appimage_input: String,

    pub source_filter: TuiSourceFilter,
    pub chaotic_enabled: bool,
    pub category_idx: usize,
    pub installed_filter: InstalledFilter,

    pub search_items: Vec<PackageSummary>,
    pub seen_keys: HashSet<String>,
    pub search_selected: usize,
    pub in_discovery_mode: bool,
    pub featured_page: usize,
    pub has_more: bool,
    pub loading_search: bool,
    pub loading_more: bool,
    pub search_gen: u64,

    pub all_installed: Vec<PackageSummary>,
    pub visible_installed: Vec<PackageSummary>,
    pub explicit_packages: HashSet<String>,
    pub installed_selected: usize,
    pub loading_installed: bool,
    pub installed_gen: u64,

    pub appimages: Vec<PackageSummary>,
    pub appimages_selected: usize,

    pub system_snapshot: Option<SystemSnapshot>,
    pub processes_apps_only: bool,
    pub processes_selected: usize,

    pub updates: Vec<UpdateItem>,
    pub updates_selected: usize,
    pub loading_updates: bool,
    pub updates_gen: u64,

    pub detail: Option<PackageDetail>,
    pub loading_detail: bool,
    pub detail_gen: u64,
    pub detail_scroll: u16,

    pub show_pkgbuild: bool,
    pub pkgbuild_text: Option<String>,
    pub loading_pkgbuild: bool,

    pub show_logs: bool,
    pub task_running: bool,
    pub task_status: String,
    pub task_pending: usize,
    pub logs: Vec<String>,

    pub status_notice: Option<String>,
    pub config: AppConfig,
    pub show_sidebar: bool,
    pub show_settings: bool,
    pub settings_selected: usize,
    pub show_help: bool,
    pub confirm_modal: Option<ConfirmAction>,
    pub app_update: Option<AppReleaseInfo>,
    pub app_updating: bool,
    pub tick: u64,
}

impl Default for TuiState {
    fn default() -> Self {
        Self::new()
    }
}

impl TuiState {
    pub fn new() -> Self {
        let config = AppConfig::load();
        let source_filter = TuiSourceFilter::from_source_filter(config.default_source.to_source_filter());
        let chaotic_enabled = false;
        Self {
            tab: ActiveTab::Explore,
            input_mode: InputMode::Normal,
            search_query: String::new(),
            installed_filter_text: String::new(),
            process_filter_text: String::new(),
            add_appimage_input: String::new(),
            source_filter,
            chaotic_enabled,
            category_idx: 0,
            installed_filter: InstalledFilter::All,
            search_items: Vec::new(),
            seen_keys: HashSet::new(),
            search_selected: 0,
            in_discovery_mode: true,
            featured_page: 0,
            has_more: true,
            loading_search: true,
            loading_more: false,
            search_gen: 0,
            all_installed: Vec::new(),
            visible_installed: Vec::new(),
            explicit_packages: HashSet::new(),
            installed_selected: 0,
            loading_installed: true,
            installed_gen: 0,
            appimages: Vec::new(),
            appimages_selected: 0,
            system_snapshot: None,
            processes_apps_only: true,
            processes_selected: 0,
            updates: Vec::new(),
            updates_selected: 0,
            loading_updates: true,
            updates_gen: 0,
            detail: None,
            loading_detail: false,
            detail_gen: 0,
            detail_scroll: 0,
            show_pkgbuild: false,
            pkgbuild_text: None,
            loading_pkgbuild: false,
            show_logs: false,
            task_running: false,
            task_status: "Idle".to_string(),
            task_pending: 0,
            logs: Vec::new(),
            status_notice: None,
            config,
            show_sidebar: true,
            show_settings: false,
            settings_selected: 0,
            show_help: false,
            confirm_modal: None,
            app_update: None,
            app_updating: false,
            tick: 0,
        }
    }

    pub fn current_category(&self) -> Category {
        Category::ALL[self.category_idx % Category::ALL.len()]
    }

    pub fn cycle_source_filter(&mut self) {
        self.source_filter = self.source_filter.next();
    }

    pub fn cycle_installed_filter(&mut self) {
        self.installed_filter = match self.installed_filter {
            InstalledFilter::All => InstalledFilter::Official,
            InstalledFilter::Official => InstalledFilter::Aur,
            InstalledFilter::Aur => InstalledFilter::Flatpak,
            InstalledFilter::Flatpak => InstalledFilter::AppImage,
            InstalledFilter::AppImage => InstalledFilter::Explicit,
            InstalledFilter::Explicit => InstalledFilter::All,
        };
    }

    pub fn next_category(&mut self) {
        self.category_idx = (self.category_idx + 1) % Category::ALL.len();
    }

    pub fn prev_category(&mut self) {
        if self.category_idx == 0 {
            self.category_idx = Category::ALL.len() - 1;
        } else {
            self.category_idx -= 1;
        }
    }

    pub fn cycle_selected_setting(&mut self) -> Option<String> {
        match self.settings_selected {
            0 => {
                self.config.layout = self.config.layout.toggle();
                None
            }
            1 => {
                self.config.aur_helper = self.config.aur_helper.next();
                None
            }
            2 => {
                self.config.default_source = self.config.default_source.next();
                None
            }
            3 => {
                self.config.tui_icons = !self.config.tui_icons;
                None
            }
            4 => {
                if self.config.remember_password || crate::backend::auth::has_saved_password() {
                    crate::backend::auth::clear_password();
                    self.config.remember_password = false;
                    Some("Cleared saved sudo password".to_string())
                } else {
                    Some("Configure saved sudo password in the GUI Settings".to_string())
                }
            }
            _ => None,
        }
    }

    pub fn visible_processes(&self) -> Vec<&crate::backend::processes::ProcessInfo> {
        let Some(ref snap) = self.system_snapshot else {
            return Vec::new();
        };
        let needle = self.process_filter_text.trim().to_lowercase();
        snap.processes
            .iter()
            .filter(|p| !self.processes_apps_only || p.is_user_app)
            .filter(|p| {
                needle.is_empty()
                    || p.name.to_lowercase().contains(&needle)
                    || p.cmdline.to_lowercase().contains(&needle)
                    || p.pid.to_string().contains(&needle)
            })
            .collect()
    }

    pub fn current_list_len(&self) -> usize {
        match self.tab {
            ActiveTab::Explore => self.search_items.len(),
            ActiveTab::Installed => self.visible_installed.len(),
            ActiveTab::AppImages => self.appimages.len(),
            ActiveTab::Processes => self.visible_processes().len(),
            ActiveTab::Updates => self.updates.len(),
        }
    }

    pub fn selected_index(&self) -> usize {
        match self.tab {
            ActiveTab::Explore => self.search_selected,
            ActiveTab::Installed => self.installed_selected,
            ActiveTab::AppImages => self.appimages_selected,
            ActiveTab::Processes => self.processes_selected,
            ActiveTab::Updates => self.updates_selected,
        }
    }

    pub fn move_selection(&mut self, delta: isize) -> bool {
        let len = self.current_list_len();
        if len == 0 {
            return false;
        }
        let cur = self.selected_index() as isize;
        let next = (cur + delta).clamp(0, (len - 1) as isize) as usize;
        if next == cur as usize {
            return false;
        }
        match self.tab {
            ActiveTab::Explore => self.search_selected = next,
            ActiveTab::Installed => self.installed_selected = next,
            ActiveTab::AppImages => self.appimages_selected = next,
            ActiveTab::Processes => self.processes_selected = next,
            ActiveTab::Updates => self.updates_selected = next,
        }
        true
    }

    pub fn selected_summary(&self) -> Option<PackageSummary> {
        match self.tab {
            ActiveTab::Explore => self.search_items.get(self.search_selected).cloned(),
            ActiveTab::Installed => self.visible_installed.get(self.installed_selected).cloned(),
            ActiveTab::AppImages => self.appimages.get(self.appimages_selected).cloned(),
            ActiveTab::Processes | ActiveTab::Updates => None,
        }
    }

    pub fn should_load_more_discovery(&self) -> bool {
        self.tab == ActiveTab::Explore
            && self.in_discovery_mode
            && !self.loading_more
            && !self.loading_search
            && self.has_more
            && !self.search_items.is_empty()
            && self.search_selected + 6 >= self.search_items.len()
    }

    pub fn apply_installed_text_filter(&mut self) {
        let needle = self.installed_filter_text.trim().to_lowercase();
        self.visible_installed = self
            .all_installed
            .iter()
            .filter(|p| {
                needle.is_empty()
                    || p.name.to_lowercase().contains(&needle)
                    || p.id.to_lowercase().contains(&needle)
                    || p.description.to_lowercase().contains(&needle)
            })
            .cloned()
            .collect();
        if self.installed_selected >= self.visible_installed.len() {
            self.installed_selected = self.visible_installed.len().saturating_sub(1);
        }
    }

    pub fn apply_task_event(&mut self, event: &TaskEvent) {
        match event {
            TaskEvent::Started { label } => {
                self.task_running = true;
                self.task_status = label.clone();
                self.show_logs = true;
                self.push_log(format!("==> {label}"));
            }
            TaskEvent::LogLine(line) => {
                self.push_log(line.clone());
            }
            TaskEvent::Finished {
                label,
                success,
                message,
            } => {
                self.task_running = false;
                let prefix = if *success { "Done" } else { "Failed" };
                self.task_status = format!("{prefix}: {label}");
                self.push_log(format!("==> {prefix}: {message}"));
                self.status_notice = Some(format!("{prefix}: {label} — {message}"));
            }
            TaskEvent::QueueUpdated { pending } => {
                self.task_pending = *pending;
            }
        }
    }

    pub fn push_log(&mut self, line: String) {
        self.logs.push(line);
        if self.logs.len() > TUI_MAX_LOG_LINES {
            let excess = self.logs.len() - TUI_MAX_LOG_LINES;
            self.logs.drain(0..excess);
        }
    }

    pub fn spinner_glyph(&self) -> &'static str {
        const FRAMES: &[&str] = &["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
        FRAMES[(self.tick as usize) % FRAMES.len()]
    }
}
