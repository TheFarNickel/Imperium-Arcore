use ratatui::layout::{Alignment, Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{
    Block, BorderType, Borders, Cell, Clear, Gauge, List, ListItem, ListState, Paragraph, Row,
    Table, TableState, Wrap,
};
use ratatui::Frame;
use ratatui_image::StatefulImage;

use crate::backend::auth;
use crate::backend::featured::Category;
use crate::backend::runner::active_helper_name;
use crate::config::LayoutMode;
use crate::model::{InstalledFilter, PackageSource, PackageSummary};
use crate::tui::icons::TuiIconCache;
use crate::tui::state::{ActiveTab, ConfirmAction, InputMode, TuiSourceFilter, TuiState};

const ACCENT_CYAN: Color = Color::Rgb(56, 189, 248);
const ACCENT_VIOLET: Color = Color::Rgb(167, 139, 250);
const ACCENT_AMBER: Color = Color::Rgb(251, 191, 36);
const ACCENT_EMERALD: Color = Color::Rgb(52, 211, 153);
const ACCENT_CORAL: Color = Color::Rgb(251, 113, 133);
const ACCENT_ORANGE: Color = Color::Rgb(251, 146, 60);
const BORDER_DIM: Color = Color::Rgb(62, 74, 92);
const BG_SELECT: Color = Color::Rgb(30, 41, 59);
const BG_MODAL: Color = Color::Rgb(15, 23, 42);
const TEXT_MAIN: Color = Color::Rgb(226, 232, 240);
const TEXT_MUTED: Color = Color::Rgb(148, 163, 184);

fn source_color(source: &PackageSource) -> Color {
    match source {
        PackageSource::Aur => ACCENT_VIOLET,
        PackageSource::ChaoticAur => ACCENT_AMBER,
        PackageSource::Official(_) => ACCENT_CYAN,
        PackageSource::Flatpak(_) => ACCENT_EMERALD,
        PackageSource::AppImage => ACCENT_ORANGE,
    }
}

fn rounded_block(title: impl Into<String>, border_color: Color) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_type(BorderType::Rounded)
        .title(title.into())
        .border_style(Style::default().fg(border_color))
}

fn centered_rect(width: u16, height: u16, area: Rect) -> Rect {
    let w = width.min(area.width.saturating_sub(4));
    let h = height.min(area.height.saturating_sub(4));
    Rect::new(
        area.x + (area.width.saturating_sub(w)) / 2,
        area.y + (area.height.saturating_sub(h)) / 2,
        w,
        h,
    )
}

pub fn draw(frame: &mut Frame, state: &TuiState, icons: &mut TuiIconCache) {
    let use_sidebar = state.config.layout == LayoutMode::Sidebar;

    let mut constraints = vec![Constraint::Length(3), Constraint::Min(10)];
    if state.show_logs {
        constraints.push(Constraint::Length(10));
    }
    constraints.push(Constraint::Length(1));

    let chunks = Layout::default()
        .direction(Direction::Vertical)
        .constraints(constraints)
        .split(frame.area());

    draw_top_bar(frame, state, icons.protocol_name(), chunks[0]);

    let body_area = chunks[1];
    if use_sidebar && state.show_sidebar && body_area.width >= 88 {
        let cols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(24), Constraint::Min(30)])
            .split(body_area);
        draw_sidebar(frame, state, cols[0]);
        draw_active_tab(frame, state, icons, cols[1], false);
    } else {
        draw_active_tab(frame, state, icons, body_area, true);
    }

    let mut next_idx = 2;
    if state.show_logs {
        draw_logs(frame, state, chunks[next_idx]);
        next_idx += 1;
    }
    draw_footer(frame, state, chunks[next_idx]);

    if state.show_settings {
        draw_settings_modal(frame, state);
    }
    if state.input_mode == InputMode::AddAppImage {
        draw_add_appimage_modal(frame, state);
    }
    if state.show_help {
        draw_help_modal(frame);
    }
    if let Some(ref action) = state.confirm_modal {
        draw_confirm_modal(frame, action);
    }
}

fn draw_top_bar(frame: &mut Frame, state: &TuiState, proto_name: &str, area: Rect) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(26),
            Constraint::Min(30),
            Constraint::Length(32),
        ])
        .split(area);

    let brand_spans = if let Some(ref upd) = state.app_update {
        vec![
            Span::styled(" ◆ ", Style::default().fg(ACCENT_CYAN)),
            Span::styled(
                "ARCORE ",
                Style::default()
                    .fg(TEXT_MAIN)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" ⬆ {} [V] ", upd.tag),
                Style::default()
                    .fg(Color::Black)
                    .bg(ACCENT_EMERALD)
                    .add_modifier(Modifier::BOLD),
            ),
        ]
    } else {
        vec![
            Span::styled(" ◆ ", Style::default().fg(ACCENT_CYAN)),
            Span::styled(
                "IMPERIUM ARCORE",
                Style::default()
                    .fg(TEXT_MAIN)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled(
                format!(" v{}", crate::backend::self_update::CURRENT_VERSION),
                Style::default().fg(TEXT_MUTED),
            ),
        ]
    };
    let brand = Paragraph::new(Line::from(brand_spans))
        .block(rounded_block(format!(" {proto_name} "), BORDER_DIM));
    frame.render_widget(brand, cols[0]);

    let tab_pill = |active: bool, label: String, badge_color: Color| -> Vec<Span<'static>> {
        if active {
            vec![
                Span::styled(
                    format!(" {label} "),
                    Style::default()
                        .fg(Color::Black)
                        .bg(badge_color)
                        .add_modifier(Modifier::BOLD),
                ),
                Span::raw(" "),
            ]
        } else {
            vec![
                Span::styled(format!(" {label} "), Style::default().fg(TEXT_MUTED)),
                Span::raw(" "),
            ]
        }
    };

    let mut nav_spans: Vec<Span<'static>> = Vec::new();
    nav_spans.extend(tab_pill(
        state.tab == ActiveTab::Explore,
        "1 Explore".into(),
        ACCENT_CYAN,
    ));
    nav_spans.extend(tab_pill(
        state.tab == ActiveTab::Installed,
        "2 Installed".into(),
        ACCENT_EMERALD,
    ));
    nav_spans.extend(tab_pill(
        state.tab == ActiveTab::AppImages,
        format!("3 AppImages({})", state.appimages.len()),
        ACCENT_ORANGE,
    ));
    nav_spans.extend(tab_pill(
        state.tab == ActiveTab::Processes,
        "4 Procs".into(),
        ACCENT_VIOLET,
    ));
    let upd_label = if state.updates.is_empty() {
        "5 Updates".to_string()
    } else {
        format!("5 Updates({})", state.updates.len())
    };
    nav_spans.extend(tab_pill(
        state.tab == ActiveTab::Updates,
        upd_label,
        ACCENT_AMBER,
    ));

    let nav = Paragraph::new(Line::from(nav_spans))
        .alignment(Alignment::Center)
        .block(rounded_block(" Navigation ", BORDER_DIM));
    frame.render_widget(nav, cols[1]);

    let telemetry_line = if let Some(ref snap) = state.system_snapshot {
        let mut spans = vec![
            Span::styled("CPU ", Style::default().fg(TEXT_MUTED)),
            Span::styled(
                format!("{:4.1}%", snap.cpu_percent),
                Style::default()
                    .fg(if snap.cpu_percent > 80.0 {
                        ACCENT_CORAL
                    } else {
                        ACCENT_CYAN
                    })
                    .add_modifier(Modifier::BOLD),
            ),
            Span::styled("  RAM ", Style::default().fg(TEXT_MUTED)),
            Span::styled(
                format!("{:.0}%", snap.mem_percent),
                Style::default()
                    .fg(if snap.mem_percent > 85.0 {
                        ACCENT_CORAL
                    } else {
                        ACCENT_EMERALD
                    })
                    .add_modifier(Modifier::BOLD),
            ),
        ];
        if state.config.remember_password && auth::has_saved_password() {
            spans.push(Span::styled("  AUTO", Style::default().fg(ACCENT_AMBER)));
        }
        Line::from(spans)
    } else {
        Line::from(Span::styled(
            format!("{} Collecting telemetry...", state.spinner_glyph()),
            Style::default().fg(TEXT_MUTED),
        ))
    };

    let telem = Paragraph::new(telemetry_line)
        .alignment(Alignment::Center)
        .block(rounded_block(" System ", BORDER_DIM));
    frame.render_widget(telem, cols[2]);
}

fn draw_sidebar(frame: &mut Frame, state: &TuiState, area: Rect) {
    let block = rounded_block(" Command Rail ", BORDER_DIM);
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(vec![
        Span::styled("    ◢▲◣   ", Style::default().fg(ACCENT_CYAN)),
        Span::styled(
            "IM.CORE",
            Style::default()
                .fg(TEXT_MAIN)
                .add_modifier(Modifier::BOLD),
        ),
    ]));
    lines.push(Line::from(vec![
        Span::styled("   ◢◤█◥◣  ", Style::default().fg(ACCENT_CYAN)),
        Span::styled(
            format!("v{}", crate::backend::self_update::CURRENT_VERSION),
            Style::default().fg(ACCENT_VIOLET),
        ),
    ]));
    lines.push(Line::from(Span::styled(
        "  ◢◤ ◈ ◥◣ ",
        Style::default().fg(ACCENT_CYAN),
    )));
    lines.push(Line::from(Span::styled(
        " ◢◤━━┻━━◥◣",
        Style::default().fg(ACCENT_CYAN),
    )));
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "CATEGORIES (Tab)",
        Style::default()
            .fg(TEXT_MUTED)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(""));

    for (idx, cat) in Category::ALL.iter().enumerate() {
        let active =
            state.tab == ActiveTab::Explore && state.in_discovery_mode && idx == state.category_idx;
        if active {
            lines.push(Line::from(Span::styled(
                format!(" ▸ {:<18}", cat.label()),
                Style::default()
                    .fg(Color::Black)
                    .bg(ACCENT_CYAN)
                    .add_modifier(Modifier::BOLD),
            )));
        } else {
            lines.push(Line::from(Span::styled(
                format!("   {}", cat.label()),
                Style::default().fg(TEXT_MAIN),
            )));
        }
    }

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "RUNTIME",
        Style::default()
            .fg(TEXT_MUTED)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(vec![
        Span::styled(" Helper: ", Style::default().fg(TEXT_MUTED)),
        Span::styled(
            active_helper_name(state.config.aur_helper),
            Style::default().fg(ACCENT_VIOLET),
        ),
    ]));
    lines.push(Line::from(vec![
        Span::styled(" Chaotic: ", Style::default().fg(TEXT_MUTED)),
        Span::styled(
            if state.chaotic_enabled { "Ready" } else { "Off" },
            Style::default().fg(if state.chaotic_enabled {
                ACCENT_EMERALD
            } else {
                ACCENT_AMBER
            }),
        ),
    ]));
    lines.push(Line::from(vec![
        Span::styled(" Auth: ", Style::default().fg(TEXT_MUTED)),
        Span::styled(
            if state.config.remember_password && auth::has_saved_password() {
                "Saved"
            } else {
                "Prompt"
            },
            Style::default().fg(if state.config.remember_password {
                ACCENT_AMBER
            } else {
                TEXT_MAIN
            }),
        ),
    ]));

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "PARTNERS",
        Style::default()
            .fg(TEXT_MUTED)
            .add_modifier(Modifier::BOLD),
    )));
    lines.push(Line::from(vec![
        Span::styled(" ◆ ", Style::default().fg(ACCENT_VIOLET)),
        Span::styled("AUR-store", Style::default().fg(TEXT_MAIN)),
    ]));
    lines.push(Line::from(vec![
        Span::styled(" ◆ ", Style::default().fg(ACCENT_EMERALD)),
        Span::styled("FlatStore", Style::default().fg(TEXT_MAIN)),
    ]));

    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        " [o] Settings  [b] Rail",
        Style::default().fg(ACCENT_AMBER),
    )));
    lines.push(Line::from(Span::styled(
        " [?] All Keybinds",
        Style::default().fg(ACCENT_CYAN),
    )));

    frame.render_widget(Paragraph::new(lines), inner);
}

fn draw_active_tab(
    frame: &mut Frame,
    state: &TuiState,
    icons: &mut TuiIconCache,
    area: Rect,
    show_inline_categories: bool,
) {
    match state.tab {
        ActiveTab::Explore => draw_explore_tab(frame, state, icons, area, show_inline_categories),
        ActiveTab::Installed => draw_installed_tab(frame, state, icons, area),
        ActiveTab::AppImages => draw_appimages_tab(frame, state, icons, area),
        ActiveTab::Processes => draw_processes_tab(frame, state, area),
        ActiveTab::Updates => draw_updates_tab(frame, state, area),
    }
}

fn draw_explore_tab(
    frame: &mut Frame,
    state: &TuiState,
    icons: &mut TuiIconCache,
    area: Rect,
    show_inline_categories: bool,
) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(area);

    let show_cat_bar = state.in_discovery_mode && show_inline_categories;
    let left_constraints = if show_cat_bar {
        vec![
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(5),
        ]
    } else {
        vec![
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(5),
        ]
    };

    let left = Layout::default()
        .direction(Direction::Vertical)
        .constraints(left_constraints)
        .split(cols[0]);

    let editing = state.input_mode == InputMode::Editing;
    let search_line = if state.search_query.is_empty() && !editing {
        Line::from(Span::styled(
            " Press [/] to search across Official, Chaotic-AUR, AUR, Flatpak, AppImage...",
            Style::default().fg(TEXT_MUTED),
        ))
    } else {
        let cursor = if editing { "▌" } else { "" };
        Line::from(vec![
            Span::styled(" ⌕ ", Style::default().fg(ACCENT_CYAN)),
            Span::styled(
                format!("{}{cursor}", state.search_query),
                Style::default()
                    .fg(TEXT_MAIN)
                    .add_modifier(Modifier::BOLD),
            ),
        ])
    };
    let search_box = Paragraph::new(search_line).block(rounded_block(
        if editing {
            " Search (Enter to run • Esc to exit) "
        } else {
            " Search [/] "
        },
        if editing { ACCENT_CYAN } else { BORDER_DIM },
    ));
    frame.render_widget(search_box, left[0]);

    let filters = [
        TuiSourceFilter::All,
        TuiSourceFilter::Official,
        TuiSourceFilter::ChaoticAur,
        TuiSourceFilter::Aur,
        TuiSourceFilter::Flatpak,
        TuiSourceFilter::AppImage,
    ];
    let mut filter_spans: Vec<Span<'static>> = Vec::new();
    for f in filters {
        if f == state.source_filter {
            filter_spans.push(Span::styled(
                format!(" {} ", f.label()),
                Style::default()
                    .fg(Color::Black)
                    .bg(ACCENT_CYAN)
                    .add_modifier(Modifier::BOLD),
            ));
        } else {
            filter_spans.push(Span::styled(
                format!(" {} ", f.label()),
                Style::default().fg(TEXT_MUTED),
            ));
        }
        filter_spans.push(Span::raw(" "));
    }
    let filter_bar = Paragraph::new(Line::from(filter_spans))
        .block(rounded_block(" Sources [f] ", BORDER_DIM));
    frame.render_widget(filter_bar, left[1]);

    let list_idx = if show_cat_bar {
        let mut cat_spans: Vec<Span<'static>> = Vec::new();
        for (i, cat) in Category::ALL.iter().enumerate() {
            if i == state.category_idx {
                cat_spans.push(Span::styled(
                    format!(" {} ", cat.label()),
                    Style::default()
                        .fg(Color::Black)
                        .bg(ACCENT_VIOLET)
                        .add_modifier(Modifier::BOLD),
                ));
            } else {
                cat_spans.push(Span::styled(
                    format!(" {} ", cat.label()),
                    Style::default().fg(TEXT_MUTED),
                ));
            }
            cat_spans.push(Span::raw(" "));
        }
        let cat_bar = Paragraph::new(Line::from(cat_spans))
            .block(rounded_block(" Category [Tab] ", BORDER_DIM));
        frame.render_widget(cat_bar, left[2]);
        3
    } else {
        2
    };

    if state.source_filter == TuiSourceFilter::ChaoticAur && !state.chaotic_enabled {
        let chaotic_msg = Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::styled(
                "Chaotic-AUR is not configured yet",
                Style::default()
                    .fg(ACCENT_AMBER)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "Enable Chaotic-AUR to install thousands of prebuilt AUR",
                Style::default().fg(TEXT_MAIN),
            )),
            Line::from(Span::styled(
                "binaries directly through pacman without compiling.",
                Style::default().fg(TEXT_MAIN),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "  Press [e] to Enable Chaotic-AUR (1-click setup)  ",
                Style::default()
                    .fg(Color::Black)
                    .bg(ACCENT_CYAN)
                    .add_modifier(Modifier::BOLD),
            )),
        ])
        .alignment(Alignment::Center)
        .block(rounded_block(" Chaotic-AUR ", ACCENT_AMBER));
        frame.render_widget(chaotic_msg, left[list_idx]);
    } else {
        let list_title = if state.loading_search {
            format!(" {} Discovering packages... ", state.spinner_glyph())
        } else if state.loading_more {
            format!(
                " {} Packages ({} • loading more...) ",
                state.spinner_glyph(),
                state.search_items.len()
            )
        } else if state.in_discovery_mode {
            format!(
                " {} • {} ({}) ",
                state.source_filter.label(),
                state.current_category().label(),
                state.search_items.len()
            )
        } else {
            format!(" Results ({}) ", state.search_items.len())
        };
        draw_package_list(
            frame,
            &state.search_items,
            state.search_selected,
            &list_title,
            left[list_idx],
        );
    }

    draw_detail_panel(frame, state, icons, cols[1]);
}

fn draw_installed_tab(
    frame: &mut Frame,
    state: &TuiState,
    icons: &mut TuiIconCache,
    area: Rect,
) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(area);

    let left = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(5)])
        .split(cols[0]);

    let filter_label = match state.installed_filter {
        InstalledFilter::All => "All",
        InstalledFilter::Official => "Official",
        InstalledFilter::Aur => "AUR",
        InstalledFilter::Flatpak => "Flatpak",
        InstalledFilter::AppImage => "AppImage",
        InstalledFilter::Explicit => "Explicit",
    };

    let editing = state.input_mode == InputMode::Editing;
    let cursor = if editing { "▌" } else { "" };
    let header_line = Line::from(vec![
        Span::styled(
            format!(" {filter_label} "),
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT_EMERALD)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        if state.installed_filter_text.is_empty() && !editing {
            Span::styled(
                "[/] Filter • [f] Source • [c] Orphans • [C] Cache",
                Style::default().fg(TEXT_MUTED),
            )
        } else {
            Span::styled(
                format!("{}{cursor}", state.installed_filter_text),
                Style::default()
                    .fg(TEXT_MAIN)
                    .add_modifier(Modifier::BOLD),
            )
        },
    ]);
    let bar = Paragraph::new(header_line).block(rounded_block(
        format!(" Installed ({}) ", state.visible_installed.len()),
        if editing { ACCENT_EMERALD } else { BORDER_DIM },
    ));
    frame.render_widget(bar, left[0]);

    let title = if state.loading_installed {
        format!(" {} Loading installed packages... ", state.spinner_glyph())
    } else {
        " Packages ([m] Explicit/Dep • [d] Remove) ".to_string()
    };
    draw_package_list(
        frame,
        &state.visible_installed,
        state.installed_selected,
        &title,
        left[1],
    );

    draw_detail_panel(frame, state, icons, cols[1]);
}

fn draw_appimages_tab(
    frame: &mut Frame,
    state: &TuiState,
    icons: &mut TuiIconCache,
    area: Rect,
) {
    let cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(46), Constraint::Percentage(54)])
        .split(area);

    let left = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(5)])
        .split(cols[0]);

    let bar = Paragraph::new(Line::from(vec![
        Span::styled(" Dir: ", Style::default().fg(TEXT_MUTED)),
        Span::styled(&state.config.appimage_dir, Style::default().fg(ACCENT_ORANGE)),
        Span::styled("  [a] Add  [u] Update  [l] Launch", Style::default().fg(TEXT_MUTED)),
    ]))
    .block(rounded_block(
        format!(" Managed AppImages ({}) ", state.appimages.len()),
        BORDER_DIM,
    ));
    frame.render_widget(bar, left[0]);

    if state.appimages.is_empty() {
        let empty = Paragraph::new(vec![
            Line::from(""),
            Line::from(Span::styled(
                "No AppImages integrated yet",
                Style::default()
                    .fg(TEXT_MAIN)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "Press [a] to import a local .AppImage or download from GitHub (owner/repo).",
                Style::default().fg(TEXT_MUTED),
            )),
            Line::from(Span::styled(
                "Or switch to [1] Explore and filter by AppImage to browse the built-in store.",
                Style::default().fg(TEXT_MUTED),
            )),
        ])
        .alignment(Alignment::Center)
        .block(rounded_block(" Library ", BORDER_DIM));
        frame.render_widget(empty, left[1]);
    } else {
        draw_package_list(
            frame,
            &state.appimages,
            state.appimages_selected,
            " Integrated AppImages ",
            left[1],
        );
    }

    draw_detail_panel(frame, state, icons, cols[1]);
}

fn draw_processes_tab(frame: &mut Frame, state: &TuiState, area: Rect) {
    let rows_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Length(3),
            Constraint::Min(6),
        ])
        .split(area);

    let gauge_cols = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
        .split(rows_layout[0]);

    let (cpu_pct, cpu_label, mem_pct, mem_label, total_procs) =
        if let Some(ref snap) = state.system_snapshot {
            (
                (snap.cpu_percent.clamp(0.0, 100.0) / 100.0),
                format!("CPU {:.1}% ({} cores)", snap.cpu_percent, snap.cpu_cores),
                (snap.mem_percent.clamp(0.0, 100.0) / 100.0),
                format!(
                    "RAM {:.1} / {:.1} GiB ({:.0}%)",
                    snap.mem_used_mib as f64 / 1024.0,
                    snap.mem_total_mib as f64 / 1024.0,
                    snap.mem_percent
                ),
                snap.total_processes,
            )
        } else {
            (0.0, "CPU ...".into(), 0.0, "RAM ...".into(), 0)
        };

    let cpu_gauge = Gauge::default()
        .block(rounded_block(" Processor ", BORDER_DIM))
        .gauge_style(Style::default().fg(ACCENT_CYAN).bg(BG_SELECT))
        .ratio(cpu_pct)
        .label(cpu_label);
    frame.render_widget(cpu_gauge, gauge_cols[0]);

    let mem_gauge = Gauge::default()
        .block(rounded_block(" Memory ", BORDER_DIM))
        .gauge_style(Style::default().fg(ACCENT_EMERALD).bg(BG_SELECT))
        .ratio(mem_pct)
        .label(mem_label);
    frame.render_widget(mem_gauge, gauge_cols[1]);

    let mode_label = if state.processes_apps_only {
        "Desktop Apps"
    } else {
        "All Processes"
    };
    let editing = state.input_mode == InputMode::Editing;
    let cursor = if editing { "▌" } else { "" };
    let filter_bar = Paragraph::new(Line::from(vec![
        Span::styled(
            format!(" {mode_label} "),
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT_VIOLET)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("  "),
        if state.process_filter_text.is_empty() && !editing {
            Span::styled(
                format!(
                    "{total_procs} total • [/] Filter • [f] Toggle Scope • [k] Stop • [K] Force Kill • [r] Refresh"
                ),
                Style::default().fg(TEXT_MUTED),
            )
        } else {
            Span::styled(
                format!("{}{cursor}", state.process_filter_text),
                Style::default()
                    .fg(TEXT_MAIN)
                    .add_modifier(Modifier::BOLD),
            )
        },
    ]))
    .block(rounded_block(
        " Process Controls ",
        if editing { ACCENT_VIOLET } else { BORDER_DIM },
    ));
    frame.render_widget(filter_bar, rows_layout[1]);

    let procs = state.visible_processes();
    let header = Row::new(vec![
        Cell::from("PID").style(Style::default().fg(TEXT_MUTED).add_modifier(Modifier::BOLD)),
        Cell::from("Process").style(Style::default().fg(TEXT_MUTED).add_modifier(Modifier::BOLD)),
        Cell::from("CPU %").style(Style::default().fg(TEXT_MUTED).add_modifier(Modifier::BOLD)),
        Cell::from("Memory").style(Style::default().fg(TEXT_MUTED).add_modifier(Modifier::BOLD)),
        Cell::from("Command").style(Style::default().fg(TEXT_MUTED).add_modifier(Modifier::BOLD)),
    ])
    .height(1);

    let table_rows: Vec<Row> = procs
        .iter()
        .map(|p| {
            let mem_str = if p.mem_mib >= 1024.0 {
                format!("{:.2} GiB", p.mem_mib / 1024.0)
            } else {
                format!("{:.1} MiB", p.mem_mib)
            };
            let cpu_color = if p.cpu_percent >= 40.0 {
                ACCENT_CORAL
            } else if p.cpu_percent >= 10.0 {
                ACCENT_AMBER
            } else {
                TEXT_MAIN
            };
            Row::new(vec![
                Cell::from(p.pid.to_string()).style(Style::default().fg(TEXT_MUTED)),
                Cell::from(p.name.clone()).style(
                    Style::default()
                        .fg(if p.is_user_app { ACCENT_CYAN } else { TEXT_MAIN })
                        .add_modifier(Modifier::BOLD),
                ),
                Cell::from(format!("{:5.1}%", p.cpu_percent)).style(Style::default().fg(cpu_color)),
                Cell::from(mem_str).style(Style::default().fg(ACCENT_EMERALD)),
                Cell::from(p.cmdline.clone()).style(Style::default().fg(TEXT_MUTED)),
            ])
        })
        .collect();

    let table = Table::new(
        table_rows,
        [
            Constraint::Length(8),
            Constraint::Length(22),
            Constraint::Length(9),
            Constraint::Length(12),
            Constraint::Min(20),
        ],
    )
    .header(header)
    .block(rounded_block(
        format!(" Running Processes ({}) ", procs.len()),
        BORDER_DIM,
    ))
    .row_highlight_style(
        Style::default()
            .bg(BG_SELECT)
            .add_modifier(Modifier::BOLD),
    )
    .highlight_symbol("▸ ");

    let mut tstate = TableState::default();
    if !procs.is_empty() {
        tstate.select(Some(state.processes_selected.min(procs.len() - 1)));
    }
    frame.render_stateful_widget(table, rows_layout[2], &mut tstate);
}

fn draw_updates_tab(frame: &mut Frame, state: &TuiState, area: Rect) {
    let layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(3), Constraint::Min(6)])
        .split(area);

    let summary = if state.loading_updates {
        format!(" {} Checking Official, AUR, Flatpak & AppImages...", state.spinner_glyph())
    } else if state.updates.is_empty() {
        " ✓ Everything is up to date! Press [r] to re-check.".to_string()
    } else {
        format!(
            " {} pending updates • Press [U] Update All • [u] Update Selected • [r] Refresh",
            state.updates.len()
        )
    };
    let bar = Paragraph::new(Span::styled(
        summary,
        Style::default().fg(if state.updates.is_empty() {
            ACCENT_EMERALD
        } else {
            ACCENT_AMBER
        }),
    ))
    .block(rounded_block(" System Updates ", BORDER_DIM));
    frame.render_widget(bar, layout[0]);

    let header = Row::new(vec![
        Cell::from("Source").style(Style::default().fg(TEXT_MUTED).add_modifier(Modifier::BOLD)),
        Cell::from("Package").style(Style::default().fg(TEXT_MUTED).add_modifier(Modifier::BOLD)),
        Cell::from("Current").style(Style::default().fg(TEXT_MUTED).add_modifier(Modifier::BOLD)),
        Cell::from("Available").style(Style::default().fg(TEXT_MUTED).add_modifier(Modifier::BOLD)),
    ]);

    let rows: Vec<Row> = state
        .updates
        .iter()
        .map(|u| {
            Row::new(vec![
                Cell::from(format!("[{}]", u.source.label()))
                    .style(Style::default().fg(source_color(&u.source))),
                Cell::from(u.name.clone())
                    .style(Style::default().fg(TEXT_MAIN).add_modifier(Modifier::BOLD)),
                Cell::from(u.old_version.clone()).style(Style::default().fg(TEXT_MUTED)),
                Cell::from(format!("→ {}", u.new_version))
                    .style(Style::default().fg(ACCENT_EMERALD).add_modifier(Modifier::BOLD)),
            ])
        })
        .collect();

    let table = Table::new(
        rows,
        [
            Constraint::Length(12),
            Constraint::Percentage(42),
            Constraint::Percentage(23),
            Constraint::Percentage(23),
        ],
    )
    .header(header)
    .block(rounded_block(" Available Updates ", BORDER_DIM))
    .row_highlight_style(
        Style::default()
            .bg(BG_SELECT)
            .add_modifier(Modifier::BOLD),
    )
    .highlight_symbol("▸ ");

    let mut tstate = TableState::default();
    if !state.updates.is_empty() {
        tstate.select(Some(state.updates_selected.min(state.updates.len() - 1)));
    }
    frame.render_stateful_widget(table, layout[1], &mut tstate);
}

fn draw_package_list(
    frame: &mut Frame,
    items: &[PackageSummary],
    selected: usize,
    title: &str,
    area: Rect,
) {
    let list_items: Vec<ListItem> = items
        .iter()
        .map(|pkg| {
            let mut line1 = vec![
                Span::styled(
                    format!("{:<8} ", pkg.source.label()),
                    Style::default()
                        .fg(source_color(&pkg.source))
                        .add_modifier(Modifier::BOLD),
                ),
                Span::styled(
                    pkg.name.clone(),
                    Style::default()
                        .fg(TEXT_MAIN)
                        .add_modifier(Modifier::BOLD),
                ),
            ];
            if pkg.installed {
                line1.push(Span::styled("  ✓", Style::default().fg(ACCENT_EMERALD)));
            }
            if !pkg.version.is_empty() {
                line1.push(Span::styled(
                    format!("  {}", pkg.version),
                    Style::default().fg(TEXT_MUTED),
                ));
            }
            let desc = if pkg.description.chars().count() > 64 {
                let s: String = pkg.description.chars().take(63).collect();
                format!("         {s}…")
            } else {
                format!("         {}", pkg.description)
            };
            ListItem::new(vec![
                Line::from(line1),
                Line::from(Span::styled(desc, Style::default().fg(TEXT_MUTED))),
            ])
        })
        .collect();

    let list = List::new(list_items)
        .block(rounded_block(title, BORDER_DIM))
        .highlight_style(
            Style::default()
                .bg(BG_SELECT)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▸ ");

    let mut lstate = ListState::default();
    if !items.is_empty() {
        lstate.select(Some(selected.min(items.len() - 1)));
    }
    frame.render_stateful_widget(list, area, &mut lstate);
}

fn draw_detail_panel(
    frame: &mut Frame,
    state: &TuiState,
    icons: &mut TuiIconCache,
    area: Rect,
) {
    let block = rounded_block(
        if state.show_pkgbuild {
            " PKGBUILD Inspector ([p/Esc] Back) "
        } else {
            " Package Inspector ([J/H] Scroll) "
        },
        BORDER_DIM,
    );
    let inner = block.inner(area);
    frame.render_widget(block, area);

    if state.show_pkgbuild {
        let text = if state.loading_pkgbuild {
            format!("{} Fetching PKGBUILD from AUR...", state.spinner_glyph())
        } else {
            state
                .pkgbuild_text
                .clone()
                .unwrap_or_else(|| "No PKGBUILD available.".to_string())
        };
        let p = Paragraph::new(text)
            .style(Style::default().fg(TEXT_MAIN))
            .wrap(Wrap { trim: false })
            .scroll((state.detail_scroll, 0));
        frame.render_widget(p, inner);
        return;
    }

    if state.loading_detail {
        let p = Paragraph::new(format!("{} Loading package details...", state.spinner_glyph()))
            .style(Style::default().fg(TEXT_MUTED));
        frame.render_widget(p, inner);
        return;
    }

    let Some(ref detail) = state.detail else {
        let splash = vec![
            Line::from(""),
            Line::from(Span::styled(
                "     ◢▲◣      ██╗███╗   ███╗   ██████╗ ██████╗ ██████╗ ███████╗ ",
                Style::default().fg(ACCENT_CYAN),
            )),
            Line::from(Span::styled(
                "    ◢◤█◥◣     ██║████╗ ████║  ██╔════╝██╔═══██╗██╔══██╗██╔════╝ ",
                Style::default().fg(ACCENT_CYAN),
            )),
            Line::from(Span::styled(
                "   ◢◤ █ ◥◣    ██║██╔████╔██║  ██║     ██║   ██║██████╔╝█████╗   ",
                Style::default().fg(ACCENT_CYAN),
            )),
            Line::from(Span::styled(
                "  ◢◤  ◈  ◥◣   ██║██║╚██╔╝██║  ██║     ██║   ██║██╔══██╗██╔══╝   ",
                Style::default().fg(ACCENT_CYAN),
            )),
            Line::from(Span::styled(
                " ◢◤━━━┻━━━◥◣  ██║██║ ╚═╝ ██║██╗╚██████╗╚██████╔╝██║  ██║███████╗",
                Style::default().fg(ACCENT_CYAN),
            )),
            Line::from(Span::styled(
                "◢◤         ◥◣ ╚═╝╚═╝     ╚═╝╚═╝ ╚═════╝ ╚═════╝ ╚═╝  ╚═╝╚══════╝",
                Style::default().fg(ACCENT_CYAN),
            )),
            Line::from(Span::styled(
                "I M P E R I U M   A R C O R E",
                Style::default()
                    .fg(ACCENT_VIOLET)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from(Span::styled(
                "Select a package to inspect details, dependencies, and actions.",
                Style::default().fg(TEXT_MUTED),
            )),
        ];
        let p = Paragraph::new(splash).alignment(Alignment::Center);
        frame.render_widget(p, inner);
        return;
    };

    let header_and_body = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Length(6), Constraint::Min(4)])
        .split(inner);

    let icon_enabled = state.config.tui_icons;
    let icon_proto = if icon_enabled {
        let hint = detail
            .appimage
            .as_ref()
            .and_then(|a| a.icon_path.as_deref())
            .or(detail.summary.icon_hint.as_deref());
        icons.get_detail_protocol(&detail.summary.id, hint)
    } else {
        None
    };

    let title_area = if icon_proto.is_some() && header_and_body[0].width >= 28 {
        let hcols = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([Constraint::Length(12), Constraint::Min(14)])
            .split(header_and_body[0]);
        if let Some(proto) = icon_proto {
            frame.render_stateful_widget(StatefulImage::default(), hcols[0], proto);
        }
        hcols[1]
    } else {
        header_and_body[0]
    };

    let s = &detail.summary;
    let status_span = if s.installed {
        Span::styled(
            " INSTALLED ",
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT_EMERALD)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            " AVAILABLE ",
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT_CYAN)
                .add_modifier(Modifier::BOLD),
        )
    };

    let mut actions: Vec<Span<'static>> = Vec::new();
    if s.installed {
        if detail.can_launch {
            actions.push(Span::styled(" [l] Launch ", Style::default().fg(ACCENT_CYAN)));
        }
        actions.push(Span::styled(" [d] Remove ", Style::default().fg(ACCENT_CORAL)));
        if s.source == PackageSource::AppImage {
            actions.push(Span::styled(" [u] Update ", Style::default().fg(ACCENT_AMBER)));
        }
        if state.tab == ActiveTab::Installed && (s.source.is_pacman_repo() || s.source.is_aur()) {
            let reason = if state.explicit_packages.contains(&s.id) {
                "Explicit"
            } else {
                "Dep"
            };
            actions.push(Span::styled(
                format!(" [m] {reason} "),
                Style::default().fg(ACCENT_VIOLET),
            ));
        }
    } else {
        actions.push(Span::styled(
            " [i] Install ",
            Style::default()
                .fg(ACCENT_EMERALD)
                .add_modifier(Modifier::BOLD),
        ));
    }
    if s.source.is_aur() {
        actions.push(Span::styled(" [p] PKGBUILD ", Style::default().fg(ACCENT_VIOLET)));
    }

    let head_lines = vec![
        Line::from(vec![
            Span::styled(
                s.name.clone(),
                Style::default()
                    .fg(TEXT_MAIN)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("  "),
            Span::styled(
                format!(" {} ", s.source.label()),
                Style::default()
                    .fg(Color::Black)
                    .bg(source_color(&s.source))
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(" "),
            status_span,
        ]),
        Line::from(Span::styled(
            format!("Version: {}   ID: {}", s.version, s.id),
            Style::default().fg(TEXT_MUTED),
        )),
        Line::from(""),
        Line::from(actions),
    ];
    frame.render_widget(Paragraph::new(head_lines), title_area);

    let mut body: Vec<Line> = Vec::new();
    if !s.description.is_empty() {
        body.push(Line::from(Span::styled(
            s.description.clone(),
            Style::default().fg(TEXT_MAIN),
        )));
        body.push(Line::from(""));
    }

    let mut kv = |k: &str, v: String| {
        body.push(Line::from(vec![
            Span::styled(format!("{k:<14}"), Style::default().fg(TEXT_MUTED)),
            Span::styled(v, Style::default().fg(TEXT_MAIN)),
        ]));
    };

    if let Some(ref url) = detail.url {
        kv("Website", url.clone());
    }
    if let Some(ref m) = detail.maintainer {
        kv("Maintainer", m.clone());
    }
    if !detail.licenses.is_empty() {
        kv("License", detail.licenses.join(", "));
    }
    if let Some(ref sz) = detail.installed_size {
        kv("Installed", sz.clone());
    }
    if let Some(ref dl) = detail.download_size {
        kv("Download", dl.clone());
    }
    if let Some(votes) = s.votes {
        let pop = s.popularity.unwrap_or(0.0);
        kv("AUR Stats", format!("{votes} votes • popularity {pop:.2}"));
    }
    if let Some(ref ai) = detail.appimage {
        kv("AppImage", ai.file_path.clone());
        if let Some(ref repo) = ai.github_repo {
            kv("GitHub", repo.clone());
        }
    }
    if !detail.depends.is_empty() {
        body.push(Line::from(""));
        body.push(Line::from(Span::styled(
            format!("Dependencies ({})", detail.depends.len()),
            Style::default()
                .fg(ACCENT_CYAN)
                .add_modifier(Modifier::BOLD),
        )));
        body.push(Line::from(Span::styled(
            detail.depends.join(", "),
            Style::default().fg(TEXT_MUTED),
        )));
    }
    if !detail.opt_depends.is_empty() {
        body.push(Line::from(""));
        body.push(Line::from(Span::styled(
            format!("Optional Dependencies ({})", detail.opt_depends.len()),
            Style::default()
                .fg(ACCENT_VIOLET)
                .add_modifier(Modifier::BOLD),
        )));
        for dep in detail.opt_depends.iter().take(10) {
            body.push(Line::from(Span::styled(
                format!(" • {dep}"),
                Style::default().fg(TEXT_MUTED),
            )));
        }
    }

    let body_p = Paragraph::new(body)
        .wrap(Wrap { trim: false })
        .scroll((state.detail_scroll, 0));
    frame.render_widget(body_p, header_and_body[1]);
}

fn draw_logs(frame: &mut Frame, state: &TuiState, area: Rect) {
    let title = if state.task_running {
        format!(
            " {} {} (queued: {}) — [x] Cancel • [g] Hide ",
            state.spinner_glyph(),
            state.task_status,
            state.task_pending
        )
    } else {
        format!(" Task Console: {} — [g] Hide ", state.task_status)
    };

    let visible_rows = area.height.saturating_sub(2) as usize;
    let start = state.logs.len().saturating_sub(visible_rows);
    let lines: Vec<Line> = state.logs[start..]
        .iter()
        .map(|l| {
            let color = if l.starts_with("$ ") {
                ACCENT_CYAN
            } else if l.starts_with("==>") {
                ACCENT_AMBER
            } else if l.to_lowercase().contains("error") || l.to_lowercase().contains("failed") {
                ACCENT_CORAL
            } else {
                TEXT_MAIN
            };
            Line::from(Span::styled(l.clone(), Style::default().fg(color)))
        })
        .collect();

    let p = Paragraph::new(lines).block(rounded_block(
        title,
        if state.task_running {
            ACCENT_AMBER
        } else {
            BORDER_DIM
        },
    ));
    frame.render_widget(p, area);
}

fn draw_footer(frame: &mut Frame, state: &TuiState, area: Rect) {
    let text = if let Some(ref notice) = state.status_notice {
        Line::from(vec![
            Span::styled(" ● ", Style::default().fg(ACCENT_AMBER)),
            Span::styled(notice.clone(), Style::default().fg(TEXT_MAIN)),
            Span::styled("   [?] Help  [g] Logs  [q] Quit", Style::default().fg(TEXT_MUTED)),
        ])
    } else {
        Line::from(vec![
            Span::styled(" [1-5]", Style::default().fg(ACCENT_CYAN)),
            Span::styled(" Tabs  ", Style::default().fg(TEXT_MUTED)),
            Span::styled("[/]", Style::default().fg(ACCENT_CYAN)),
            Span::styled(" Search  ", Style::default().fg(TEXT_MUTED)),
            Span::styled("[f]", Style::default().fg(ACCENT_CYAN)),
            Span::styled(" Filter  ", Style::default().fg(TEXT_MUTED)),
            Span::styled("[i/d/l]", Style::default().fg(ACCENT_CYAN)),
            Span::styled(" Install/Remove/Launch  ", Style::default().fg(TEXT_MUTED)),
            Span::styled("[o]", Style::default().fg(ACCENT_CYAN)),
            Span::styled(" Settings  ", Style::default().fg(TEXT_MUTED)),
            Span::styled("[g]", Style::default().fg(ACCENT_CYAN)),
            Span::styled(" Logs  ", Style::default().fg(TEXT_MUTED)),
            Span::styled("[?]", Style::default().fg(ACCENT_AMBER)),
            Span::styled(" Help  ", Style::default().fg(TEXT_MUTED)),
            Span::styled("[q]", Style::default().fg(ACCENT_CORAL)),
            Span::styled(" Quit", Style::default().fg(TEXT_MUTED)),
        ])
    };
    frame.render_widget(Paragraph::new(text), area);
}

fn draw_settings_modal(frame: &mut Frame, state: &TuiState) {
    let popup = centered_rect(64, 15, frame.area());
    frame.render_widget(Clear, popup);

    let auth_status = if state.config.remember_password && auth::has_saved_password() {
        "Active (Enter to Clear)"
    } else {
        "Off (Enable in GUI)"
    };

    let rows = [
        ("Navigation Layout", state.config.layout.label()),
        ("AUR Helper", state.config.aur_helper.label()),
        ("Default Source", state.config.default_source.label()),
        (
            "TUI Graphical Icons",
            if state.config.tui_icons { "On" } else { "Off" },
        ),
        ("Saved Sudo Auth", auth_status),
    ];

    let mut lines = vec![Line::from("")];
    for (idx, (label, val)) in rows.iter().enumerate() {
        let selected = idx == state.settings_selected;
        let prefix = if selected { " ▸ " } else { "   " };
        let style = if selected {
            Style::default()
                .fg(ACCENT_CYAN)
                .bg(BG_SELECT)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(TEXT_MAIN)
        };
        lines.push(Line::from(Span::styled(
            format!("{prefix}{label:<22}  < {val} >"),
            style,
        )));
    }
    lines.push(Line::from(""));
    lines.push(Line::from(Span::styled(
        "  Saved automatically to ~/.config/imperium-arcore/config.json",
        Style::default().fg(TEXT_MUTED),
    )));
    lines.push(Line::from(vec![
        Span::styled("  Partners: ", Style::default().fg(ACCENT_AMBER)),
        Span::styled(
            "github.com/TheFarNickel/AUR-store",
            Style::default().fg(ACCENT_VIOLET),
        ),
    ]));
    lines.push(Line::from(vec![
        Span::styled("            ", Style::default().fg(TEXT_MUTED)),
        Span::styled(
            "github.com/whilnew/FlatStore",
            Style::default().fg(ACCENT_EMERALD),
        ),
    ]));

    let p = Paragraph::new(lines)
        .style(Style::default().bg(BG_MODAL))
        .block(rounded_block(
            " Settings ([Enter/Space] Toggle • [Esc/o] Close) ",
            ACCENT_CYAN,
        ));
    frame.render_widget(p, popup);
}

fn draw_add_appimage_modal(frame: &mut Frame, state: &TuiState) {
    let popup = centered_rect(66, 7, frame.area());
    frame.render_widget(Clear, popup);

    let lines = vec![
        Line::from(Span::styled(
            " Local .AppImage path OR GitHub repository (owner/repo):",
            Style::default().fg(TEXT_MUTED),
        )),
        Line::from(""),
        Line::from(Span::styled(
            format!(" ▸ {}▌", state.add_appimage_input),
            Style::default()
                .fg(TEXT_MAIN)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(Span::styled(
            " [Enter] Import / Download   [Esc] Cancel",
            Style::default().fg(TEXT_MUTED),
        )),
    ];

    let p = Paragraph::new(lines)
        .style(Style::default().bg(BG_MODAL))
        .block(rounded_block(" Add AppImage ", ACCENT_ORANGE));
    frame.render_widget(p, popup);
}

fn draw_confirm_modal(frame: &mut Frame, action: &ConfirmAction) {
    let (title, body, border) = match action {
        ConfirmAction::Uninstall { name, step, .. } => match step {
            1 => (
                " Confirm Uninstall (1/3) ".to_string(),
                format!("Are you sure you want to remove '{name}'?"),
                ACCENT_AMBER,
            ),
            2 => (
                " ARE YOU SURE? (2/3) ".to_string(),
                format!("ARE YOU SURE you want to uninstall '{name}'?"),
                ACCENT_ORANGE,
            ),
            _ => (
                " FINAL WARNING (3/3) ".to_string(),
                format!("THERE'S NO WAY BACK IF YOU UNINSTALL '{name}', ARE YOU SURE?"),
                ACCENT_CORAL,
            ),
        },
        ConfirmAction::EnableChaoticAur => (
            " Enable Chaotic-AUR ".to_string(),
            "Import Chaotic-AUR key, install keyring/mirrorlist, add [chaotic-aur] to /etc/pacman.conf, and sync?".to_string(),
            ACCENT_CYAN,
        ),
        ConfirmAction::CleanOrphans { packages } => (
            " Clean Orphaned Packages ".to_string(),
            format!(
                "Remove {} unused orphan packages ({})?",
                packages.len(),
                packages.iter().take(5).cloned().collect::<Vec<_>>().join(", ")
            ),
            ACCENT_AMBER,
        ),
        ConfirmAction::ClearCache => (
            " Clear Pacman Cache ".to_string(),
            "Run 'pacman -Sc' to remove uninstalled cached packages?".to_string(),
            ACCENT_AMBER,
        ),
        ConfirmAction::ForceKillProcess { pid, name } => (
            " Force Kill Process (SIGKILL) ".to_string(),
            format!("Immediately terminate '{name}' (PID {pid})? Unsaved work will be lost."),
            ACCENT_CORAL,
        ),
        ConfirmAction::SelfUpdate(info) => (
            format!(" Update Imperium Arcore to {} ", info.tag),
            format!(
                "Current: v{} → New: {}. Download, verify SHA-256 checksum, and install now?",
                crate::backend::self_update::CURRENT_VERSION,
                info.tag
            ),
            ACCENT_EMERALD,
        ),
    };

    let popup = centered_rect(64, 8, frame.area());
    frame.render_widget(Clear, popup);

    let lines = vec![
        Line::from(""),
        Line::from(Span::styled(
            body,
            Style::default()
                .fg(TEXT_MAIN)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from(vec![
            Span::styled(
                " [Enter / y] Confirm ",
                Style::default()
                    .fg(Color::Black)
                    .bg(border)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw("    "),
            Span::styled(" [Esc / n] Cancel ", Style::default().fg(TEXT_MUTED)),
        ]),
    ];

    let p = Paragraph::new(lines)
        .alignment(Alignment::Center)
        .wrap(Wrap { trim: true })
        .style(Style::default().bg(BG_MODAL))
        .block(rounded_block(title, border));
    frame.render_widget(p, popup);
}

fn draw_help_modal(frame: &mut Frame) {
    let popup = centered_rect(66, 18, frame.area());
    frame.render_widget(Clear, popup);

    let lines = vec![
        Line::from(Span::styled(
            " Navigation & Views",
            Style::default()
                .fg(ACCENT_CYAN)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from("  1..5        Switch tabs (Explore, Installed, AppImages, Procs, Updates)"),
        Line::from("  j/k / ↑↓    Move selection • PgUp/PgDn jump 10 • J/H scroll detail"),
        Line::from("  /           Search or filter active tab • Esc clears filter"),
        Line::from("  f / Tab     Cycle source filter / Cycle discovery category"),
        Line::from(""),
        Line::from(Span::styled(
            " Package, AppImage & Process Actions",
            Style::default()
                .fg(ACCENT_EMERALD)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from("  i / d / l   Install / Remove (3-step confirm) / Launch app"),
        Line::from("  p           Inspect AUR PKGBUILD"),
        Line::from("  e           Enable Chaotic-AUR (when on Chaotic-AUR filter)"),
        Line::from("  a / u / U   Add AppImage / Update selected / Update All"),
        Line::from("  m / c / C   Toggle Explicit-Dep / Clean Orphans / Clear Cache"),
        Line::from("  k / K       Stop (SIGTERM) / Force Kill (SIGKILL) in Processes tab"),
        Line::from(""),
        Line::from(Span::styled(
            " System & UI",
            Style::default()
                .fg(ACCENT_AMBER)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from("  o / b / g   Settings / Toggle Sidebar / Toggle Task Console • x Cancel"),
    ];

    let p = Paragraph::new(lines)
        .style(Style::default().fg(TEXT_MAIN).bg(BG_MODAL))
        .block(rounded_block(" Keybindings ([Esc/?] Close) ", ACCENT_CYAN));
    frame.render_widget(p, popup);
}
